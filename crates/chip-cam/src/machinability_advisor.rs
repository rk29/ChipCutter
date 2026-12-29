//! UI-agnostic, physics-backed **Machinability & Tool-Breakage Advisor** (`chip-cam`).
//!
//! Evaluates every non-suppressed [`Operation`] against the project's [`WorkpieceMaterialProfile`],
//! the active [`MachineDefinition`]'s spindle power/torque curve, and the cutter's true
//! flute-count-aware stepped cantilever stiffness—surfacing spindle stall risks, carbide snap
//! hazards, thin-chip rubbing / dry aluminum chip-welding, helical bore inner-arc wall overload,
//! deep full-depth bore finish passes, deep-hole chip packing, and slow open-air plunges,
//! together with deterministic 1-click [`MachinabilityFix`] mutations.

use chip_cad::CadDocument;
use chip_machines::MachineDefinition;
use chip_math::{DisplayUnit, EvalContext, ParamLength};
use chip_sketch::SketchLayer;
use chip_tools::{
    AUTO_MATERIAL_PRESET_ID, CoolantMode, CutterGeometry, PresetMatchQuality, Tool,
    WorkpieceMaterialProfile, compute_adaptive_thinning_feed, evaluate_preset_match,
    is_auto_material_preset_id, match_best_preset_with_quality,
};
use serde::{Deserialize, Serialize};

use crate::{
    heights::{HeightReference, ResolvedHeights},
    machinability_physics::{
        CutPhysicsInput, CutPhysicsMetrics, ToolSubstrate, available_spindle_power_watts,
        cantilever_deflection_and_stress, compute_engagement_physics,
    },
    operation::{Operation, OperationKind, ToolOperationClass, cutter_supports_operation},
    params::{
        ChamferSourceMode, DrillBoreParams, EntryStrategy, HoleMachiningMode, PocketBoundaryMode,
        PocketStrategyKind, RotaryAxialBoundaryConfig, RotaryAxialBoundaryMode, StrategyParams,
    },
    rotary::project_selections_onto_rotary_axis,
    selection::{
        ExtractedFeature25D, GeometrySelectionItem, extract_selection_features_with_sketches,
        part_outer_silhouettes_z_bounds_wcs,
    },
    setup::{ResolvedSetup, Setup},
    strategies::compute_z_levels,
};

/// Ordered severity level for a machinability check or operation summary.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum MachinabilitySeverity {
    #[default]
    Ok,
    Info,
    Warning,
    Critical,
}

impl MachinabilitySeverity {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::Info => "INFO",
            Self::Warning => "WARN",
            Self::Critical => "CRITICAL",
        }
    }
}

/// Classification of a structured physics-backed machinability finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MachinabilityCheckKind {
    SpindlePowerStall,
    ToolDeflectionSnap,
    ThinChipRubbingWeld,
    ChiploadOverload,
    HelicalInnerArcOverload,
    DeepBoreFullDepthFinish,
    DeepHoleChipEvacuation,
    SlowOpenAirPlunge,
    PresetMaterialMismatch,
}

/// Deterministic, typed 1-click fix applicable to an [`Operation`] via [`apply_machinability_fix`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MachinabilityFix {
    SetMaxStepdown { stepdown_mm: f64 },
    SetStepover { stepover_mm: f64 },
    SetCuttingFeed { feed_mm_min: f64 },
    SetRampFeed { feed_mm_min: f64 },
    SetPlungeFeed { feed_mm_min: f64 },
    EnableHelicalInnerArcComp,
    DisableDeepBoreFinishPass,
    EnableBorePeckRetract { clear_depth_mm: f64 },
    SetPresetId { preset_id: String, label: String },
}

impl MachinabilityFix {
    /// Concise operator-facing label for GUI buttons and CLI reports.
    pub fn label(&self) -> String {
        match self {
            Self::SetMaxStepdown { stepdown_mm } => {
                format!("Set max stepdown to {stepdown_mm:.2} mm")
            }
            Self::SetStepover { stepover_mm } => {
                format!("Set stepover to {stepover_mm:.2} mm")
            }
            Self::SetCuttingFeed { feed_mm_min } => {
                format!("Set cutting feed to {feed_mm_min:.0} mm/min")
            }
            Self::SetRampFeed { feed_mm_min } => {
                format!("Set ramp feed to {feed_mm_min:.0} mm/min")
            }
            Self::SetPlungeFeed { feed_mm_min } => {
                format!("Set plunge feed to {feed_mm_min:.0} mm/min")
            }
            Self::EnableHelicalInnerArcComp => {
                "Enable helical inner-arc feed compensation".to_string()
            }
            Self::DisableDeepBoreFinishPass => {
                "Disable deep full-depth bore finish pass".to_string()
            }
            Self::EnableBorePeckRetract { clear_depth_mm } => {
                format!("Enable {clear_depth_mm:.1} mm bore chip-clear retract")
            }
            Self::SetPresetId { preset_id, label } => {
                let display = label.trim();
                if display.is_empty() {
                    format!("Switch preset to {preset_id}")
                } else {
                    format!("Switch preset to {display}")
                }
            }
        }
    }
}

/// Single structured machinability diagnostic attached to an operation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MachinabilityFinding {
    pub severity: MachinabilitySeverity,
    pub kind: MachinabilityCheckKind,
    pub title: String,
    pub detail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_fix: Option<MachinabilityFix>,
}

/// Full cutting-physics telemetry and advisory findings for one [`Operation`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OperationMachinabilityReport {
    pub setup_id: String,
    pub setup_name: String,
    pub op_id: String,
    pub op_name: String,
    pub op_kind: OperationKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    pub suppressed: bool,
    pub severity: MachinabilitySeverity,
    pub axial_depth_mm: f64,
    pub radial_engagement_mm: f64,
    pub total_cut_depth_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metrics: Option<CutPhysicsMetrics>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<MachinabilityFinding>,
}

impl OperationMachinabilityReport {
    /// Returns the highest-severity finding that carries a deterministic 1-click safe fix.
    pub fn primary_fixable_finding(&self) -> Option<&MachinabilityFinding> {
        self.findings
            .iter()
            .filter(|f| f.suggested_fix.is_some())
            .max_by_key(|f| f.severity)
    }

    /// Returns the count of [`MachinabilitySeverity::Warning`] and
    /// [`MachinabilitySeverity::Critical`] findings on this operation.
    #[must_use]
    pub fn warning_or_critical_count(&self) -> usize {
        self.findings
            .iter()
            .filter(|f| f.severity >= MachinabilitySeverity::Warning)
            .count()
    }

    /// Returns the highest-severity [`MachinabilitySeverity::Warning`] or
    /// [`MachinabilitySeverity::Critical`] finding on this operation, if any.
    #[must_use]
    pub fn highest_warning_or_critical(&self) -> Option<&MachinabilityFinding> {
        self.findings
            .iter()
            .filter(|f| f.severity >= MachinabilitySeverity::Warning)
            .max_by_key(|f| f.severity)
    }
}

/// Aggregated machinability analysis across all operations in a [`Setup`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetupMachinabilityReport {
    pub setup_id: String,
    pub setup_name: String,
    pub severity: MachinabilitySeverity,
    pub critical_count: usize,
    pub warning_count: usize,
    pub info_count: usize,
    pub operations: Vec<OperationMachinabilityReport>,
}

/// Residual scallop/cusp radial allowance (`mm`) added on top of a preceding rotary roughing
/// operation's stock-to-leave when estimating a subsequent single-depth rotary finishing pass.
const ROTARY_RESIDUAL_CUSP_ALLOWANCE_MM: f64 = 0.15;

/// Context passed into [`analyze_operation_machinability`].
#[derive(Debug, Clone, Copy)]
pub struct OperationMachinabilityContext<'a> {
    pub setup_id: &'a str,
    pub setup_name: &'a str,
    pub resolved_setup: Option<&'a ResolvedSetup>,
    pub cad_doc: Option<&'a CadDocument>,
    pub sketches: &'a [SketchLayer],
    pub material: &'a WorkpieceMaterialProfile,
    pub machine: &'a MachineDefinition,
    pub display_unit: DisplayUnit,
    /// Optional remaining radial stock allowance (`mm`) left over this operation's rotary window
    /// by preceding unsuppressed rotary roughing operations in the same setup.
    pub preceding_rotary_allowance_mm: Option<f64>,
}

impl OperationMachinabilityContext<'_> {
    /// Computes the remaining radial stock allowance (`mm`) left over `op`'s rotary axial/angular
    /// window by preceding unsuppressed rotary-native operations (`Rotary2Linear` /
    /// `Rotary4AxisSim`) in `preceding_ops`.
    pub fn infer_preceding_rotary_allowance<'t>(
        preceding_ops: &[Operation],
        op: &Operation,
        resolved_setup: Option<&ResolvedSetup>,
        cad_doc: Option<&CadDocument>,
        sketches: &[SketchLayer],
        display_unit: DisplayUnit,
        mut tool_lookup: impl FnMut(&chip_tools::ToolId) -> Option<&'t Tool>,
    ) -> Option<f64> {
        if !op.kind.is_rotary_native() {
            return None;
        }
        let rs = resolved_setup?;
        let cur_tool = op.tool_id.as_ref().and_then(&mut tool_lookup);
        let cur_cov =
            resolve_rotary_op_coverage(op, cur_tool, rs, cad_doc, sketches, display_unit)?;
        let mut best_remaining: Option<f64> = None;
        for prev in preceding_ops {
            if prev.suppressed || !prev.kind.is_rotary_native() {
                continue;
            }
            let Some(prev_tool) = prev.tool_id.as_ref().and_then(&mut tool_lookup) else {
                continue;
            };
            let Some(prev_cov) = resolve_rotary_op_coverage(
                prev,
                Some(prev_tool),
                rs,
                cad_doc,
                sketches,
                display_unit,
            ) else {
                continue;
            };
            if prev_cov.covers_window(&cur_cov) {
                let remaining =
                    (prev_cov.r_floor - cur_cov.r_floor).max(0.0) + prev_cov.stock_to_leave_mm;
                best_remaining = Some(best_remaining.map_or(remaining, |b| b.min(remaining)));
            }
        }
        best_remaining
    }
}

#[derive(Debug, Clone, Copy)]
struct RotaryOpCoverage {
    u_start: f64,
    u_end: f64,
    start_angle_deg: f64,
    end_angle_deg: f64,
    r_floor: f64,
    stock_to_leave_mm: f64,
}

impl RotaryOpCoverage {
    fn covers_window(&self, target: &Self) -> bool {
        self.u_start <= target.u_start + 0.5
            && self.u_end >= target.u_end - 0.5
            && self.start_angle_deg <= target.start_angle_deg + 1.0
            && self.end_angle_deg >= target.end_angle_deg - 1.0
    }
}

fn rotary_axial_boundary(strategy: &StrategyParams) -> Option<&RotaryAxialBoundaryConfig> {
    match strategy {
        StrategyParams::Rotary2Linear(p) => Some(&p.axial_boundary),
        StrategyParams::Rotary4AxisSim(p) => Some(&p.axial_boundary),
        _ => None,
    }
}

fn resolve_rotary_op_coverage(
    op: &Operation,
    tool: Option<&Tool>,
    rs: &ResolvedSetup,
    cad_doc: Option<&CadDocument>,
    sketches: &[SketchLayer],
    display_unit: DisplayUnit,
) -> Option<RotaryOpCoverage> {
    if !op.kind.is_rotary_native() {
        return None;
    }
    let rot = rs.rotary?;

    let mut op_eval = op.clone();
    let mut eval_ctx = rs.eval_context(display_unit);
    if let Some(t) = tool {
        t.populate_eval_context(&mut eval_ctx);
    }
    op_eval.reevaluate_all(&eval_ctx);

    let strategy = op_eval.resolved_strategy();
    let boundary = rotary_axial_boundary(&strategy)?;

    let (_, _, u_vec) = rot.axis.basis();
    let model_nominal = if rs.model_aabb_wcs.is_valid() {
        let mut m_min = f64::INFINITY;
        let mut m_max = f64::NEG_INFINITY;
        for x in [rs.model_aabb_wcs.min.x, rs.model_aabb_wcs.max.x] {
            for y in [rs.model_aabb_wcs.min.y, rs.model_aabb_wcs.max.y] {
                for z in [rs.model_aabb_wcs.min.z, rs.model_aabb_wcs.max.z] {
                    let u = chip_math::DVec3::new(x, y, z).dot(u_vec);
                    m_min = m_min.min(u);
                    m_max = m_max.max(u);
                }
            }
        }
        let lo = m_min.max(rot.stock_u_min);
        let hi = m_max.min(rot.stock_u_max);
        if hi > lo + 1e-6 {
            (lo, hi)
        } else {
            (rot.stock_u_min, rot.stock_u_max)
        }
    } else {
        (rot.stock_u_min, rot.stock_u_max)
    };

    let empty_cad = CadDocument::empty();
    let doc = cad_doc.unwrap_or(&empty_cad);
    let extracted = if !op_eval.selections.is_empty() {
        extract_selection_features_with_sketches(doc, sketches, rs, &op_eval.selections).ok()
    } else {
        None
    };

    let (nominal_u_min, nominal_u_max) = match boundary.axial_boundary_mode {
        RotaryAxialBoundaryMode::StockBounds => (rot.stock_u_min, rot.stock_u_max),
        RotaryAxialBoundaryMode::ModelBounds => model_nominal,
        RotaryAxialBoundaryMode::SelectedGeometry => project_selections_onto_rotary_axis(
            cad_doc,
            &rs.frame,
            &op_eval.selections,
            extracted.as_ref(),
            &rot,
        )
        .unwrap_or(model_nominal),
        RotaryAxialBoundaryMode::ExplicitRange => {
            let s = boundary.explicit_u_start.value_mm;
            let e = boundary.explicit_u_end.value_mm;
            if !s.is_finite() || !e.is_finite() {
                return None;
            }
            (s.min(e), s.max(e))
        }
    };

    let u_start = nominal_u_min + boundary.axial_margin_start.value_mm;
    let u_end = nominal_u_max - boundary.axial_margin_end.value_mm;
    if !u_start.is_finite() || !u_end.is_finite() || u_end <= u_start + 1e-3 {
        return None;
    }

    let stock_aabb = rs.stock.aabb_wcs();
    let sel_top = extracted
        .as_ref()
        .map_or(stock_aabb.max.z, |e| e.inferred_top_z_wcs);
    let sel_bot = extracted
        .as_ref()
        .map_or(rs.model_aabb_wcs.min.z, |e| e.inferred_bottom_z_wcs);
    let resolved_heights = ResolvedHeights::resolve(
        &op_eval.heights,
        &rs.model_aabb_wcs,
        &stock_aabb,
        rs.clearance_z_wcs,
        rs.retract_z_wcs,
        sel_top,
        sel_bot,
    )
    .ok();
    let r_floor = resolved_heights.map_or(0.0, |h| (h.bottom_z_wcs - rot.center_wcs.z).max(0.0));
    let stock_to_leave_mm = op_eval
        .passes
        .stock_to_leave_radial
        .value_mm
        .max(op_eval.passes.stock_to_leave_axial.value_mm)
        .max(0.0);

    Some(RotaryOpCoverage {
        u_start,
        u_end,
        start_angle_deg: boundary.start_angle_deg,
        end_angle_deg: boundary.end_angle_deg,
        r_floor,
        stock_to_leave_mm,
    })
}

#[derive(Debug, Clone, Copy)]
struct ResolvedHoleMetrics {
    smallest_diameter_mm: f64,
    max_depth_mm: f64,
}

#[derive(Debug, Clone, Copy)]
struct BoreAnalysisGeometry {
    hole_d: f64,
    hole_depth: f64,
    r_final: f64,
    r_core: f64,
    fin_allowance: f64,
    pitch_mm: f64,
    has_finish_pass: bool,
    inner_arc_comp: bool,
    has_chip_clear: bool,
}

fn round_clean_mm(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn round_clean_feed(v: f64) -> f64 {
    (v / 5.0).round().max(1.0) * 5.0
}

fn resolve_cut_depth_and_holes(
    op: &Operation,
    ctx: &OperationMachinabilityContext<'_>,
) -> (Option<f64>, Option<ResolvedHoleMetrics>) {
    let Some(rs) = ctx.resolved_setup else {
        return (None, None);
    };

    let empty_cad = CadDocument::empty();
    let doc = ctx.cad_doc.unwrap_or(&empty_cad);
    let stock_aabb = rs.stock.aabb_wcs();

    // Fast O(bodies) path when selections consist solely of `PartOuterSilhouettes`: machinability
    // only needs inferred top/bottom Z bounds (never full 2D silhouette polylines or rasterization),
    // and `PartOuterSilhouettes` never yields `CylindricalHole` features.
    let only_part_silhouettes = !op.selections.is_empty()
        && op
            .selections
            .iter()
            .all(|s| matches!(s, GeometrySelectionItem::PartOuterSilhouettes { .. }));
    let (extracted, fast_sel_z) = if only_part_silhouettes {
        let stock_top_z = stock_aabb.max.z;
        let model_top_z = rs.model_aabb_wcs.max.z;
        let mut top_z: Option<f64> = None;
        let mut bot_z: Option<f64> = None;
        for sel in &op.selections {
            if let GeometrySelectionItem::PartOuterSilhouettes { part_keys } = sel
                && let Some((min_z, _max_z)) =
                    part_outer_silhouettes_z_bounds_wcs(doc, rs, part_keys)
            {
                let cand_top = if min_z < model_top_z - 1e-4 {
                    model_top_z
                } else {
                    stock_top_z
                };
                top_z = Some(top_z.map_or(cand_top, |c| c.max(cand_top)));
                bot_z = Some(bot_z.map_or(min_z, |c| c.min(min_z)));
            }
        }
        (
            None,
            Some((top_z.unwrap_or(stock_top_z), bot_z.unwrap_or(model_top_z))),
        )
    } else if !op.selections.is_empty() {
        (
            extract_selection_features_with_sketches(doc, ctx.sketches, rs, &op.selections).ok(),
            None,
        )
    } else {
        (None, None)
    };

    let (sel_top, sel_bot) = if let Some(z_pair) = fast_sel_z {
        z_pair
    } else if op.kind == OperationKind::Facing && extracted.is_none() {
        (stock_aabb.max.z, rs.model_aabb_wcs.max.z)
    } else {
        (
            extracted
                .as_ref()
                .map_or(stock_aabb.max.z, |e| e.inferred_top_z_wcs),
            extracted
                .as_ref()
                .map_or(rs.model_aabb_wcs.min.z, |e| e.inferred_bottom_z_wcs),
        )
    };

    let resolved_heights = ResolvedHeights::resolve(
        &op.heights,
        &rs.model_aabb_wcs,
        &stock_aabb,
        rs.clearance_z_wcs,
        rs.retract_z_wcs,
        sel_top,
        sel_bot,
    )
    .ok();

    let total_depth = resolved_heights.map(|h| {
        if op.kind.is_rotary_native()
            && let Some(rot) = rs.rotary
        {
            let r_floor = (h.bottom_z_wcs - rot.center_wcs.z).max(0.0);
            let r_top = if op.heights.top.reference == HeightReference::StockTop {
                (rot.stock_outer_radius_mm + op.heights.top.offset.value_mm).max(r_floor)
            } else {
                (h.top_z_wcs - rot.center_wcs.z).max(r_floor)
            };
            (r_top - r_floor).max(0.0)
        } else {
            (h.top_z_wcs - h.bottom_z_wcs).max(0.0)
        }
    });

    let holes = extracted.as_ref().and_then(|e| {
        let z_top_shift = resolved_heights.map_or(0.0, |h| h.top_z_wcs - e.inferred_top_z_wcs);
        let z_bot_shift =
            resolved_heights.map_or(0.0, |h| h.bottom_z_wcs - e.inferred_bottom_z_wcs);

        let mut min_d = f64::INFINITY;
        let mut max_depth = 0.0_f64;
        let mut found = false;
        for feat in &e.features {
            if let ExtractedFeature25D::CylindricalHole {
                diameter_mm,
                top_z_wcs,
                bottom_z_wcs,
                ..
            } = *feat
            {
                found = true;
                min_d = min_d.min(diameter_mm);
                let h_top = top_z_wcs + z_top_shift;
                let h_bot = bottom_z_wcs + z_bot_shift + op.passes.stock_to_leave_axial.value_mm;
                max_depth = max_depth.max((h_top - h_bot).max(0.0));
            }
        }
        found.then_some(ResolvedHoleMetrics {
            smallest_diameter_mm: min_d,
            max_depth_mm: max_depth,
        })
    });

    (total_depth, holes)
}

fn effective_pass_stepdown(op: &Operation, total_depth_opt: Option<f64>, fallback_ap: f64) -> f64 {
    let max_sd = op.passes.max_stepdown.value_mm;
    let max_sd_valid = if max_sd.is_finite() && max_sd > 1e-4 {
        max_sd
    } else {
        fallback_ap.max(0.1)
    };
    let Some(total_depth) = total_depth_opt.filter(|&d| d.is_finite() && d > 1e-4) else {
        return max_sd_valid;
    };
    if !op.passes.multiple_depths {
        return total_depth;
    }
    if let Ok(levels) = compute_z_levels(
        total_depth,
        0.0,
        op.passes.multiple_depths,
        max_sd_valid,
        op.passes.even_stepdowns,
    ) && !levels.is_empty()
    {
        let mut prev = total_depth;
        let mut max_dz = 0.0_f64;
        for z in levels {
            max_dz = max_dz.max((prev - z).max(0.0));
            prev = z;
        }
        if max_dz > 1e-4 {
            return max_dz;
        }
    }
    total_depth.min(max_sd_valid)
}

fn effective_rotary_pass_stepdown(
    op: &Operation,
    total_depth_opt: Option<f64>,
    fallback_ap: f64,
    preceding_rotary_allowance_mm: Option<f64>,
) -> f64 {
    if !op.passes.multiple_depths
        && let Some(prev_allow) = preceding_rotary_allowance_mm
        && prev_allow.is_finite()
        && prev_allow >= 0.0
    {
        let cur_leave = op
            .passes
            .stock_to_leave_radial
            .value_mm
            .max(op.passes.stock_to_leave_axial.value_mm)
            .max(0.0);
        let est_ap = ((prev_allow - cur_leave).max(0.0) + ROTARY_RESIDUAL_CUSP_ALLOWANCE_MM)
            .max(ROTARY_RESIDUAL_CUSP_ALLOWANCE_MM);
        return total_depth_opt
            .filter(|&d| d.is_finite() && d > 1e-4)
            .map_or(est_ap, |td| est_ap.min(td));
    }
    effective_pass_stepdown(op, total_depth_opt, fallback_ap)
}

fn is_helical_bore_op(tool: &Tool, params: &DrillBoreParams, hole_d: Option<f64>) -> bool {
    match params.mode {
        HoleMachiningMode::Drill => false,
        HoleMachiningMode::HelicalBore => true,
        HoleMachiningMode::AutoByTool => {
            let can_bore =
                cutter_supports_operation(&tool.geometry, ToolOperationClass::HelicalBore);
            let is_drill_geom = matches!(
                tool.geometry,
                CutterGeometry::TwistDrill { .. } | CutterGeometry::ChamferMill { .. }
            );
            let td = tool.geometry.cutting_diameter_mm();
            can_bore && !is_drill_geom && hole_d.is_none_or(|hd| td < hd - 0.05)
        }
    }
}

fn resolve_bore_geometry(
    op: &Operation,
    tool: &Tool,
    params: &DrillBoreParams,
    holes: Option<ResolvedHoleMetrics>,
    total_depth_opt: Option<f64>,
) -> Option<BoreAnalysisGeometry> {
    let tool_d = tool.geometry.cutting_diameter_mm().max(1e-4);
    let tool_r = 0.5 * tool_d;
    let hole_d = holes.map(|h| h.smallest_diameter_mm)?;
    if !hole_d.is_finite() || hole_d <= tool_d + 0.04 {
        return None;
    }
    let hole_depth = holes
        .map(|h| h.max_depth_mm)
        .filter(|&d| d > 1e-4)
        .or(total_depth_opt)
        .unwrap_or_else(|| op.passes.max_stepdown.value_mm.max(tool_d));

    let radial_leave = op.passes.stock_to_leave_radial.value_mm.max(0.0);
    let r_final = (0.5 * hole_d - tool_r - radial_leave).max(0.02);
    let fin_allowance =
        if params.bore_finish_pass && r_final > params.bore_finish_stepover.value_mm + 0.05 {
            params.bore_finish_stepover.value_mm.max(0.02)
        } else {
            0.0
        };
    let r_rough = (r_final - fin_allowance).max(0.02);
    let r_core = r_rough.min(0.42 * tool_d);
    let angle_rad = params.bore_ramp_angle_deg.clamp(0.5, 20.0).to_radians();
    let circumference = std::f64::consts::TAU * r_core;
    let pitch_mm = match &params.bore_pitch_per_rev {
        Some(p) if p.value_mm > 0.05 => p.value_mm,
        _ => {
            (circumference * angle_rad.tan()).clamp(0.15, op.passes.max_stepdown.value_mm.max(0.5))
        }
    };

    Some(BoreAnalysisGeometry {
        hole_d,
        hole_depth,
        r_final,
        r_core,
        fin_allowance,
        pitch_mm,
        has_finish_pass: params.bore_finish_pass && fin_allowance > 1e-5,
        inner_arc_comp: params.bore_inner_arc_feed_comp,
        has_chip_clear: params
            .bore_chip_clear_depth
            .as_ref()
            .is_some_and(|d| d.value_mm.is_finite() && d.value_mm > 0.5),
    })
}

fn should_report_slow_open_air_plunge(
    op: &Operation,
    strategy: &StrategyParams,
    tool_d: f64,
    cutting_feed: f64,
    plunge_feed: f64,
) -> bool {
    if !cutting_feed.is_finite()
        || !plunge_feed.is_finite()
        || cutting_feed <= 100.0
        || plunge_feed <= 0.0
    {
        return false;
    }

    match strategy {
        StrategyParams::Contour2D(p) => {
            p.open_chain_extension.value_mm.is_finite()
                && p.open_chain_extension.value_mm > 0.1
                && plunge_feed < 0.40 * cutting_feed
        }
        StrategyParams::Pocket2D(p) => {
            matches!(
                p.boundary_mode,
                PocketBoundaryMode::ClearOutsideSelectedToStock
            ) && matches!(op.linking.entry_mode, EntryStrategy::Plunge)
                && plunge_feed < 0.40 * cutting_feed
        }
        StrategyParams::Facing(p) => {
            matches!(op.linking.entry_mode, EntryStrategy::Plunge)
                && p.pass_extension.value_mm.is_finite()
                && p.pass_extension.value_mm > 0.5 * tool_d
                && plunge_feed < 0.30 * cutting_feed
        }
        _ => false,
    }
}

/// Evaluates cutting physics and all 7 machinability & tool-breakage safety checks for a single
/// [`Operation`].
#[allow(clippy::too_many_lines)]
pub fn analyze_operation_machinability(
    op: &Operation,
    tool: Option<&Tool>,
    ctx: &OperationMachinabilityContext<'_>,
) -> OperationMachinabilityReport {
    let base_report = OperationMachinabilityReport {
        setup_id: ctx.setup_id.to_string(),
        setup_name: ctx.setup_name.to_string(),
        op_id: op.id.clone(),
        op_name: op.name.clone(),
        op_kind: op.kind,
        tool_id: op.tool_id.as_ref().map(|id| id.0.clone()),
        tool_name: tool.map(|t| t.name.clone()),
        suppressed: op.suppressed,
        severity: MachinabilitySeverity::Ok,
        axial_depth_mm: 0.0,
        radial_engagement_mm: 0.0,
        total_cut_depth_mm: 0.0,
        metrics: None,
        findings: Vec::new(),
    };

    if op.suppressed {
        return base_report;
    }
    let Some(tool) = tool else {
        return base_report;
    };

    // Re-evaluate inline parameter formulas against the active tool & stock (on a local clone)
    let mut op_eval = op.clone();
    let mut eval_ctx = ctx.resolved_setup.map_or_else(
        || EvalContext::new(ctx.display_unit),
        |rs| rs.eval_context(ctx.display_unit),
    );
    tool.populate_eval_context(&mut eval_ctx);
    op_eval.reevaluate_all(&eval_ctx);

    let cutting = op_eval.effective_cutting_params_with_material(
        tool,
        ctx.material,
        Some(ctx.machine.spindle.max_rpm),
    );
    let strategy = op_eval.resolved_strategy();
    let tool_d = tool.geometry.cutting_diameter_mm().max(1e-4);
    let tool_r = 0.5 * tool_d;
    let flutes = tool.geometry.flutes().max(1);

    let (total_depth_opt, holes_opt) = resolve_cut_depth_and_holes(&op_eval, ctx);
    let total_cut_depth_mm = holes_opt
        .map(|h| h.max_depth_mm)
        .filter(|&d| d > 1e-4)
        .or(total_depth_opt)
        .unwrap_or_else(|| {
            op_eval
                .passes
                .max_stepdown
                .value_mm
                .max(cutting.stepdown_mm)
        });

    // Determine effective ap, ae, feedrate, and bore parameters per strategy kind
    let mut is_pure_drill = false;
    let mut bore_geom: Option<BoreAnalysisGeometry> = None;
    let mut effective_feed = cutting.cutting_feed_mm_min;
    let (ap, ae) = match &strategy {
        StrategyParams::Facing(p) => {
            let ap = effective_pass_stepdown(&op_eval, total_depth_opt, cutting.stepdown_mm);
            let ae = p.stepover.value_mm.clamp(0.02, tool_d);
            (ap, ae)
        }
        StrategyParams::Contour2D(p) => {
            let ap = effective_pass_stepdown(&op_eval, total_depth_opt, cutting.stepdown_mm);
            let ae = if let Some(ov_ae) = op_eval.feed_overrides.stepover_mm {
                ov_ae.clamp(0.02, tool_d)
            } else if p.roughing_passes > 1 {
                p.roughing_stepover.value_mm.clamp(0.02, tool_d)
            } else if p.finish_passes > 0 && p.roughing_passes == 0 {
                p.finish_stepover.value_mm.clamp(0.02, tool_d)
            } else if p.open_chain_extension.value_mm > 0.1 {
                p.roughing_stepover.value_mm.clamp(0.02, tool_d)
            } else {
                tool_d
            };
            (ap, ae)
        }
        StrategyParams::Pocket2D(p) => {
            let ap = effective_pass_stepdown(&op_eval, total_depth_opt, cutting.stepdown_mm);
            let ae = match &p.strategy {
                PocketStrategyKind::Adaptive(a) => {
                    let opt_load = a.optimal_load.value_mm.clamp(0.02, tool_d);
                    if a.auto_chip_thinning {
                        effective_feed = compute_adaptive_thinning_feed(
                            tool_d,
                            opt_load,
                            cutting.cutting_feed_mm_min,
                            a.max_thinning_feed_multiplier,
                        );
                    }
                    opt_load
                }
                PocketStrategyKind::ContourParallel | PocketStrategyKind::ZigZag { .. } => {
                    p.stepover.value_mm.clamp(0.02, tool_d)
                }
            };
            (ap, ae)
        }
        StrategyParams::DrillBore(p) => {
            let hole_d = holes_opt.map(|h| h.smallest_diameter_mm);
            if is_helical_bore_op(tool, p, hole_d) {
                bore_geom = resolve_bore_geometry(&op_eval, tool, p, holes_opt, total_depth_opt);
                if let Some(bg) = bore_geom {
                    (bg.pitch_mm, (bg.r_core + tool_r).min(tool_d))
                } else {
                    (
                        op_eval
                            .passes
                            .max_stepdown
                            .value_mm
                            .min(tool_d * 0.5)
                            .max(0.15),
                        tool_d * 0.5,
                    )
                }
            } else {
                is_pure_drill = true;
                (
                    p.peck_depth
                        .value_mm
                        .clamp(0.2, total_cut_depth_mm.max(0.5)),
                    0.5 * tool_d,
                )
            }
        }
        StrategyParams::ChamferTrace(p) => {
            let w = match &p.chamfer_source {
                ChamferSourceMode::SharpEdge { width } => width.value_mm.clamp(0.05, 0.5 * tool_d),
                ChamferSourceMode::ModeledFace => (0.15 * tool_d).clamp(0.1, 1.5),
            };
            (w, w)
        }
        StrategyParams::VCarve(p) => {
            let depth = p
                .flat_depth
                .as_ref()
                .map_or(total_cut_depth_mm, |fd| fd.value_mm)
                .clamp(0.1, op_eval.passes.max_stepdown.value_mm.max(0.5));
            (depth, (0.5 * tool_d).max(0.1))
        }
        StrategyParams::Adaptive3D(p) => {
            let ap = effective_pass_stepdown(&op_eval, total_depth_opt, cutting.stepdown_mm);
            let ae = p.adaptive.optimal_load.value_mm.clamp(0.02, tool_d);
            (ap, ae)
        }
        StrategyParams::Waterline3D(_) => {
            let ap = effective_pass_stepdown(&op_eval, total_depth_opt, cutting.stepdown_mm);
            let ae = cutting.stepover_mm.clamp(0.02, tool_d);
            (ap, ae)
        }
        StrategyParams::Parallel3D(p) => (
            cutting.stepdown_mm.clamp(0.05, 0.35 * tool_d),
            p.stepover.value_mm.clamp(0.02, tool_d),
        ),
        StrategyParams::Scallop3D(p) => (
            cutting.stepdown_mm.clamp(0.05, 0.35 * tool_d),
            p.max_stepover.value_mm.clamp(0.02, tool_d),
        ),
        StrategyParams::Pencil3D(p) => (
            cutting.stepdown_mm.clamp(0.05, 0.25 * tool_d),
            p.offset_stepover.value_mm.clamp(0.02, tool_d),
        ),
        StrategyParams::Deburr3D(p) => {
            let w = p.chamfer_width.value_mm.clamp(0.05, 0.4 * tool_d);
            (w, w)
        }
        StrategyParams::Undercut3D(p) => (
            p.z_stepdown.value_mm.clamp(0.05, tool_d),
            cutting.stepover_mm.clamp(0.02, 0.5 * tool_d),
        ),
        StrategyParams::ThreadMill(p) => {
            let pitch = p.pitch.value_mm.clamp(0.2, 5.0);
            (
                pitch,
                (0.6134 * pitch / f64::from(p.radial_passes.max(1))).clamp(0.02, 0.5 * tool_d),
            )
        }
        StrategyParams::SlotUndercut(p) => (
            tool.geometry.flute_length_mm().clamp(0.1, tool_d),
            p.radial_stepover.value_mm.clamp(0.02, tool_d),
        ),
        StrategyParams::Dovetail(p) => (
            tool.geometry.flute_length_mm().clamp(0.1, tool_d),
            p.radial_stepover.value_mm.clamp(0.02, tool_d),
        ),
        StrategyParams::Rotary2Linear(p) => (
            effective_rotary_pass_stepdown(
                &op_eval,
                total_depth_opt,
                cutting.stepdown_mm,
                ctx.preceding_rotary_allowance_mm,
            ),
            p.stepover.value_mm.clamp(0.02, tool_d),
        ),
        StrategyParams::Rotary4AxisSim(p) => (
            effective_rotary_pass_stepdown(
                &op_eval,
                total_depth_opt,
                cutting.stepdown_mm,
                ctx.preceding_rotary_allowance_mm,
            ),
            p.stepover.value_mm.clamp(0.02, tool_d),
        ),
    };

    // Compute primary physics metrics
    let metrics = if is_pure_drill {
        // Axial twist-drill cutting mechanics: MRR = pi * r_tool^2 * plunge_feed
        let mrr_mm3_min =
            std::f64::consts::PI * tool_r * tool_r * cutting.plunge_feed_mm_min.max(0.0);
        let u_s = ctx.material.specific_cutting_energy_w_s_mm3.max(0.0);
        let cutting_power_watts = u_s * (mrr_mm3_min / 60.0);
        let avail_w = available_spindle_power_watts(&ctx.machine.spindle, cutting.spindle_rpm);
        let spindle_load_pct = avail_w
            .filter(|&w| w > 1e-6)
            .map(|w| (cutting_power_watts / w) * 100.0);
        let vc = chip_tools::surface_speed_from_rpm(cutting.spindle_rpm, tool_d).unwrap_or(0.0);
        let f_t = if vc > 1e-6 {
            cutting_power_watts / (vc / 60.0)
        } else {
            0.0
        };
        // Balanced symmetric flutes on twist drills produce minimal net radial bending (~10% F_t)
        let f_r = 0.10 * f_t;
        let fz =
            chip_tools::chipload_from_feed(cutting.spindle_rpm, flutes, cutting.plunge_feed_mm_min)
                .unwrap_or(0.0);
        let deflection = cantilever_deflection_and_stress(tool, f_r, 0.5 * ap, false);
        CutPhysicsMetrics {
            surface_speed_m_min: vc,
            programmed_center_feed_mm_min: cutting.plunge_feed_mm_min,
            effective_wall_feed_mm_min: cutting.plunge_feed_mm_min,
            inner_arc_feed_multiplier: 1.0,
            nominal_chipload_mm: fz,
            wall_chipload_mm: fz,
            engagement_arc_deg: 180.0,
            chip_thinning_ratio: 1.0,
            effective_chip_thickness_mm: fz,
            avg_teeth_in_cut: f64::from(flutes),
            interrupted_cut: false,
            mrr_cm3_min: mrr_mm3_min / 1_000.0,
            cutting_power_watts,
            available_spindle_power_watts: avail_w,
            spindle_load_pct,
            tangential_force_n: f_t,
            radial_force_n: f_r,
            peak_radial_force_n: f_r,
            deflection,
        }
    } else if let Some(bg) = bore_geom {
        // Helical bore roughing ramp metrics
        let rough_wall_r = bg.r_core + tool_r;
        let ramp_scale = if bg.inner_arc_comp {
            (bg.r_core / rough_wall_r.max(1e-4)).clamp(0.20, 1.0)
        } else {
            1.0
        };
        let ramp_metrics = compute_engagement_physics(&CutPhysicsInput {
            tool,
            material: ctx.material,
            spindle: Some(&ctx.machine.spindle),
            substrate: ToolSubstrate::Carbide,
            spindle_rpm: cutting.spindle_rpm,
            feed_mm_min: cutting.ramp_feed_mm_min * ramp_scale,
            axial_depth_mm: bg.pitch_mm,
            radial_engagement_mm: rough_wall_r.min(tool_d),
            bore_diameter_mm: Some(2.0 * rough_wall_r),
            is_helical_bore: true,
        });

        // If full-depth bore finish pass is enabled, also evaluate the concave full-depth wall pass
        // and retain the higher-risk metrics so deflection/stress/load hazards are never hidden!
        if bg.has_finish_pass {
            let finish_scale = if bg.inner_arc_comp {
                (bg.r_final / (0.5 * bg.hole_d).max(1e-4)).clamp(0.20, 1.0)
            } else {
                1.0
            };
            let finish_metrics = compute_engagement_physics(&CutPhysicsInput {
                tool,
                material: ctx.material,
                spindle: Some(&ctx.machine.spindle),
                substrate: ToolSubstrate::Carbide,
                spindle_rpm: cutting.spindle_rpm,
                feed_mm_min: cutting.cutting_feed_mm_min * finish_scale,
                axial_depth_mm: bg.hole_depth,
                radial_engagement_mm: bg.fin_allowance,
                bore_diameter_mm: Some(bg.hole_d),
                is_helical_bore: false,
            });
            if finish_metrics.deflection.bending_safety_factor
                < ramp_metrics.deflection.bending_safety_factor
                || finish_metrics.deflection.tip_deflection_mm
                    > ramp_metrics.deflection.tip_deflection_mm
                || finish_metrics.cutting_power_watts > ramp_metrics.cutting_power_watts
            {
                finish_metrics
            } else {
                ramp_metrics
            }
        } else {
            ramp_metrics
        }
    } else {
        compute_engagement_physics(&CutPhysicsInput {
            tool,
            material: ctx.material,
            spindle: Some(&ctx.machine.spindle),
            substrate: ToolSubstrate::Carbide,
            spindle_rpm: cutting.spindle_rpm,
            feed_mm_min: effective_feed,
            axial_depth_mm: ap,
            radial_engagement_mm: ae,
            bore_diameter_mm: None,
            is_helical_bore: false,
        })
    };

    let mut findings: Vec<MachinabilityFinding> = Vec::new();

    // 1. Spindle Power / Stall Risk (>70% Warning, >95% Critical)
    if let (Some(load_pct), Some(avail_w)) = (
        metrics.spindle_load_pct,
        metrics.available_spindle_power_watts,
    ) {
        if load_pct > 95.0 {
            let safe_scale = (60.0 / load_pct).clamp(0.15, 0.85);
            let suggested_fix = if bore_geom.is_none() && !is_pure_drill && ap > 0.2 {
                Some(MachinabilityFix::SetMaxStepdown {
                    stepdown_mm: round_clean_mm((ap * safe_scale).max(0.15)),
                })
            } else {
                Some(MachinabilityFix::SetCuttingFeed {
                    feed_mm_min: round_clean_feed(
                        (cutting.cutting_feed_mm_min * safe_scale).max(20.0),
                    ),
                })
            };
            findings.push(MachinabilityFinding {
                severity: MachinabilitySeverity::Critical,
                kind: MachinabilityCheckKind::SpindlePowerStall,
                title: format!("Spindle stall risk ({load_pct:.0}% load)"),
                detail: format!(
                    "Estimated cutting power {:.1} W exceeds available spindle power {:.1} W at {:.0} RPM (MRR {:.2} cm³/min on {}).",
                    metrics.cutting_power_watts,
                    avail_w,
                    cutting.spindle_rpm,
                    metrics.mrr_cm3_min,
                    ctx.machine.name
                ),
                suggested_fix,
            });
        } else if load_pct > 70.0 {
            let safe_scale = (60.0 / load_pct).clamp(0.35, 0.90);
            let suggested_fix = if bore_geom.is_none() && !is_pure_drill && ap > 0.2 {
                Some(MachinabilityFix::SetMaxStepdown {
                    stepdown_mm: round_clean_mm((ap * safe_scale).max(0.15)),
                })
            } else {
                Some(MachinabilityFix::SetCuttingFeed {
                    feed_mm_min: round_clean_feed(
                        (cutting.cutting_feed_mm_min * safe_scale).max(20.0),
                    ),
                })
            };
            findings.push(MachinabilityFinding {
                severity: MachinabilitySeverity::Warning,
                kind: MachinabilityCheckKind::SpindlePowerStall,
                title: format!("High spindle load ({load_pct:.0}%)"),
                detail: format!(
                    "Estimated cutting power {:.1} W is {:.0}% of available {:.1} W at {:.0} RPM on {}.",
                    metrics.cutting_power_watts,
                    load_pct,
                    avail_w,
                    cutting.spindle_rpm,
                    ctx.machine.name
                ),
                suggested_fix,
            });
        }
    }

    // 2. Tool Deflection & Carbide Bending-Stress Snap Hazard
    let defl = metrics.deflection;
    let is_critical_defl = defl.tip_deflection_mm > 0.060
        || defl.deflection_pct_diameter > 2.0
        || defl.bending_safety_factor < 1.5;
    let is_warn_defl = defl.tip_deflection_mm > 0.025
        || defl.deflection_pct_diameter > 0.8
        || defl.bending_safety_factor < 2.5;
    if !is_pure_drill && (is_critical_defl || is_warn_defl) {
        let severity = if is_critical_defl {
            MachinabilitySeverity::Critical
        } else {
            MachinabilitySeverity::Warning
        };
        let high_ld_note = if defl.stickout_ld_ratio > 6.0 {
            format!(
                " High stickout L/D = {:.1}x amplifies bending compliance cubically.",
                defl.stickout_ld_ratio
            )
        } else {
            String::new()
        };
        let shock_note = if metrics.interrupted_cut {
            " Interrupted tooth impact knockdown active."
        } else {
            ""
        };
        let suggested_fix = if let Some(bg) = bore_geom {
            if bg.has_finish_pass {
                Some(MachinabilityFix::DisableDeepBoreFinishPass)
            } else {
                Some(MachinabilityFix::SetRampFeed {
                    feed_mm_min: round_clean_feed((cutting.ramp_feed_mm_min * 0.60).max(20.0)),
                })
            }
        } else {
            let sf_ratio =
                if defl.bending_safety_factor.is_finite() && defl.bending_safety_factor > 0.0 {
                    (defl.bending_safety_factor / 2.8).min(1.0)
                } else {
                    1.0
                };
            let defl_ratio = if defl.tip_deflection_mm > 1e-6 {
                (0.020_f64.min(0.007 * tool_d) / defl.tip_deflection_mm).min(1.0)
            } else {
                1.0
            };
            let mut safe_ap = (ap * sf_ratio.min(defl_ratio)).clamp(0.10, ap);
            // Refine against stepped cantilever physics so large single-depth reductions
            // (whose effective lever arm lengthens as `ap` shrinks) clear the hazard in 1 click.
            for _ in 0..4 {
                let check = compute_engagement_physics(&CutPhysicsInput {
                    tool,
                    material: ctx.material,
                    spindle: Some(&ctx.machine.spindle),
                    substrate: ToolSubstrate::Carbide,
                    spindle_rpm: cutting.spindle_rpm,
                    feed_mm_min: effective_feed,
                    axial_depth_mm: safe_ap,
                    radial_engagement_mm: ae,
                    bore_diameter_mm: None,
                    is_helical_bore: false,
                });
                let d_chk = check.deflection;
                let still_warn = d_chk.tip_deflection_mm > 0.024
                    || d_chk.deflection_pct_diameter > 0.78
                    || d_chk.bending_safety_factor < 2.55;
                if !still_warn || safe_ap <= 0.10 {
                    break;
                }
                let next_sf = if d_chk.bending_safety_factor.is_finite()
                    && d_chk.bending_safety_factor > 0.0
                {
                    (d_chk.bending_safety_factor / 2.8).min(0.95)
                } else {
                    0.70
                };
                let next_defl = if d_chk.tip_deflection_mm > 1e-6 {
                    (0.020_f64.min(0.007 * tool_d) / d_chk.tip_deflection_mm).min(0.95)
                } else {
                    0.70
                };
                safe_ap = (safe_ap * next_sf.min(next_defl)).clamp(0.10, safe_ap);
            }
            let safe_ap = round_clean_mm(safe_ap).max(0.10);
            Some(MachinabilityFix::SetMaxStepdown {
                stepdown_mm: safe_ap,
            })
        };
        findings.push(MachinabilityFinding {
            severity,
            kind: MachinabilityCheckKind::ToolDeflectionSnap,
            title: if is_critical_defl {
                format!(
                    "Tool snap / severe deflection risk ({:.0} µm, SF {:.2})",
                    defl.tip_deflection_um, defl.bending_safety_factor
                )
            } else {
                format!(
                    "Elevated tool deflection ({:.0} µm, SF {:.2})",
                    defl.tip_deflection_um, defl.bending_safety_factor
                )
            },
            detail: format!(
                "Tip deflection {:.1} µm ({:.2}% D), peak bending stress {:.0} MPa vs {:.0} MPa allowable (SF {:.2}, core Ø{:.2} mm).{}{}",
                defl.tip_deflection_um,
                defl.deflection_pct_diameter,
                defl.max_bending_stress_mpa,
                defl.allowable_stress_mpa,
                defl.bending_safety_factor,
                defl.effective_core_diameter_mm,
                high_ld_note,
                shock_note
            ),
            suggested_fix,
        });
    }

    // 3. Thin-Chip Rubbing & Dry Aluminum/6063 Chip-Welding + Chipload Overload
    let skip_thin_chip = is_pure_drill
        || matches!(
            op_eval.kind,
            OperationKind::ChamferTrace | OperationKind::Deburr3D | OperationKind::VCarve
        );
    if !skip_thin_chip && metrics.effective_chip_thickness_mm > 0.0 {
        let h_min = ctx.material.min_chip_thickness_mm;
        if metrics.effective_chip_thickness_mm < h_min * 0.99 {
            let weld_note = if ctx.material.gummy_chip_weld_risk {
                let dry_note = if matches!(
                    cutting.coolant,
                    CoolantMode::Disabled | CoolantMode::AirBlast
                ) {
                    " (dry/air-blast cut increases flute welding risk)"
                } else {
                    ""
                };
                format!(" {} is prone to chip-welding{dry_note}.", ctx.material.name)
            } else {
                String::new()
            };
            let ratio = metrics.chip_thinning_ratio.max(0.15);
            let target_fz = (1.20 * h_min) / ratio;
            let max_safe_fz = ctx.material.max_recommended_chipload_factor * tool_d;
            let target_feed =
                (target_fz.min(max_safe_fz) * cutting.spindle_rpm * f64::from(flutes))
                    .min(ctx.machine.kinematics.max_cut_feed_xy_mm_min);
            findings.push(MachinabilityFinding {
                severity: MachinabilitySeverity::Warning,
                kind: MachinabilityCheckKind::ThinChipRubbingWeld,
                title: format!(
                    "Thin-chip rubbing (h_max {:.4} < h_min {:.4} mm)",
                    metrics.effective_chip_thickness_mm, h_min
                ),
                detail: format!(
                    "Effective chip thickness {:.4} mm (thinning {:.0}% at ae={:.2} mm) is below {} minimum {:.4} mm; edge will rub and generate heat.{}",
                    metrics.effective_chip_thickness_mm,
                    metrics.chip_thinning_ratio * 100.0,
                    ae,
                    ctx.material.name,
                    h_min,
                    weld_note
                ),
                suggested_fix: (target_feed > cutting.cutting_feed_mm_min + 5.0).then_some(
                    MachinabilityFix::SetCuttingFeed {
                        feed_mm_min: round_clean_feed(target_feed),
                    },
                ),
            });
        }

        // Nominal/wall chipload overload (for straight cuts or already-compensated bores)
        let max_fz = ctx.material.max_recommended_chipload_factor * tool_d;
        let is_uncomp_bore = bore_geom.is_some_and(|bg| !bg.inner_arc_comp);
        if !is_uncomp_bore && max_fz > 1e-6 && metrics.wall_chipload_mm > max_fz * 1.15 {
            let sev = if metrics.wall_chipload_mm > max_fz * 1.50 {
                MachinabilitySeverity::Critical
            } else {
                MachinabilitySeverity::Warning
            };
            let safe_feed = round_clean_feed(
                (max_fz * 0.90 * cutting.spindle_rpm * f64::from(flutes)).max(20.0),
            );
            findings.push(MachinabilityFinding {
                severity: sev,
                kind: MachinabilityCheckKind::ChiploadOverload,
                title: format!(
                    "Chipload overload ({:.4} > {:.4} mm/tooth)",
                    metrics.wall_chipload_mm, max_fz
                ),
                detail: format!(
                    "Effective chipload {:.4} mm/tooth exceeds recommended maximum {:.4} mm/tooth for {} with Ø{:.2} mm cutter.",
                    metrics.wall_chipload_mm, max_fz, ctx.material.name, tool_d
                ),
                suggested_fix: Some(MachinabilityFix::SetCuttingFeed {
                    feed_mm_min: safe_feed,
                }),
            });
        }
    }

    // 4, 5, 6. Helical Bore Specific Safety Checks
    if let Some(bg) = bore_geom {
        // Check 4: Helical bore inner-arc wall overload (`R_hole / r_orbit > 1.35x` when uncompensated)
        let r_hole = 0.5 * bg.hole_d;
        let worst_mult =
            (r_hole / bg.r_final.max(1e-4)).max((bg.r_core + tool_r) / bg.r_core.max(1e-4));
        if !bg.inner_arc_comp && worst_mult > 1.35 {
            let wall_feed = cutting.cutting_feed_mm_min * worst_mult;
            let wall_fz = chip_tools::chipload_from_feed(cutting.spindle_rpm, flutes, wall_feed)
                .unwrap_or(0.0);
            let max_fz = ctx.material.max_recommended_chipload_factor * tool_d;
            let sev = if wall_fz > max_fz * 1.15 || worst_mult > 2.0 {
                MachinabilitySeverity::Critical
            } else {
                MachinabilitySeverity::Warning
            };
            findings.push(MachinabilityFinding {
                severity: sev,
                kind: MachinabilityCheckKind::HelicalInnerArcOverload,
                title: format!(
                    "Helical bore inner-arc wall overload ({worst_mult:.2}x feed amplification)"
                ),
                detail: format!(
                    "Uncompensated Ø{:.2} mm bore with Ø{:.3} mm cutter drives cutting edge at {:.0} mm/min ({:.4} mm/tooth vs {:.4} mm/tooth limit) because R_hole/r_orbit = {:.2}x.",
                    bg.hole_d, tool_d, wall_feed, wall_fz, max_fz, worst_mult
                ),
                suggested_fix: Some(MachinabilityFix::EnableHelicalInnerArcComp),
            });
        }

        // Check 5: Helical bore full-depth radial finish hazard (`bore_finish_pass = true` when depth > 2.5 * tool_d)
        if bg.has_finish_pass && bg.hole_depth > 2.5 * tool_d {
            let sev = if defl.stickout_ld_ratio > 6.0 || flutes <= 1 || bg.hole_depth > 4.0 * tool_d
            {
                MachinabilitySeverity::Critical
            } else {
                MachinabilitySeverity::Warning
            };
            findings.push(MachinabilityFinding {
                severity: sev,
                kind: MachinabilityCheckKind::DeepBoreFullDepthFinish,
                title: format!(
                    "Full-depth bore finish pass hazard ({:.1} mm > 2.5x D)",
                    bg.hole_depth
                ),
                detail: format!(
                    "bore_finish_pass takes the full {:.1} mm depth ({:.1}x tool diameter) in one concave 360° wall lap (L/D = {:.1}x, {}FL); high chatter & cutter-snap hazard.",
                    bg.hole_depth,
                    bg.hole_depth / tool_d,
                    defl.stickout_ld_ratio,
                    flutes
                ),
                suggested_fix: Some(MachinabilityFix::DisableDeepBoreFinishPass),
            });
        }

        // Check 6: Deep-hole chip-evacuation warning (`depth > 2.5 * hole_d` & annulus < 1.5 mm/side without chip-clear depth)
        let annulus_mm = 0.5 * (bg.hole_d - tool_d);
        if bg.hole_depth > 2.5 * bg.hole_d && annulus_mm < 1.5 && !bg.has_chip_clear {
            let clear_depth_mm = (2.0 * bg.hole_d).clamp(3.0, 10.0);
            findings.push(MachinabilityFinding {
                severity: MachinabilitySeverity::Warning,
                kind: MachinabilityCheckKind::DeepHoleChipEvacuation,
                title: format!(
                    "Deep-hole chip packing risk ({:.1} mm depth, {:.2} mm annulus)",
                    bg.hole_depth, annulus_mm
                ),
                detail: format!(
                    "Helical bore depth {:.1} mm exceeds 2.5x hole diameter (Ø{:.2} mm) with only {:.2} mm/side radial chip clearance and no intermediate chip-clearing retract.",
                    bg.hole_depth, bg.hole_d, annulus_mm
                ),
                suggested_fix: Some(MachinabilityFix::EnableBorePeckRetract { clear_depth_mm }),
            });
        }
    }

    // 7. Slow Open-Air Plunge Advisory (`Info`)
    if should_report_slow_open_air_plunge(
        &op_eval,
        &strategy,
        tool_d,
        cutting.cutting_feed_mm_min,
        cutting.plunge_feed_mm_min,
    ) {
        let faster_plunge = round_clean_feed(
            (0.80 * cutting.cutting_feed_mm_min)
                .min(ctx.machine.kinematics.max_cut_feed_z_mm_min)
                .max(cutting.plunge_feed_mm_min + 20.0),
        );
        findings.push(MachinabilityFinding {
            severity: MachinabilitySeverity::Info,
            kind: MachinabilityCheckKind::SlowOpenAirPlunge,
            title: format!(
                "Slow open-air plunge ({:.0} mm/min)",
                cutting.plunge_feed_mm_min
            ),
            detail: format!(
                "Entry plunge occurs outside stock bounds at {:.0} mm/min ({:.0}% of cutting feed {:.0} mm/min); safe to speed up open-air plunge to {:.0} mm/min.",
                cutting.plunge_feed_mm_min,
                (cutting.plunge_feed_mm_min / cutting.cutting_feed_mm_min.max(1e-6)) * 100.0,
                cutting.cutting_feed_mm_min,
                faster_plunge
            ),
            suggested_fix: Some(MachinabilityFix::SetPlungeFeed {
                feed_mm_min: faster_plunge,
            }),
        });
    }

    // 8. Preset Material Mismatch Advisory (`Warning`)
    let has_full_manual_feed_override = op_eval.feed_overrides.spindle_rpm.is_some()
        && op_eval.feed_overrides.cutting_feed_mm_min.is_some();
    if !has_full_manual_feed_override && !is_auto_material_preset_id(op_eval.preset_id.as_deref()) {
        let active_preset = op_eval
            .preset_id
            .as_deref()
            .and_then(|pid| tool.presets.iter().find(|p| p.id == pid))
            .or_else(|| tool.presets.first());
        if let Some(preset) = active_preset
            && evaluate_preset_match(preset, ctx.material) == PresetMatchQuality::Mismatch
        {
            let (fix_preset_id, fix_label) =
                match match_best_preset_with_quality(tool, ctx.material) {
                    Some(best) if best.quality != PresetMatchQuality::Mismatch => (
                        best.preset.id.clone(),
                        format!("{} ({})", best.preset.name, best.preset.material),
                    ),
                    _ => (
                        AUTO_MATERIAL_PRESET_ID.to_string(),
                        format!("Auto (Derived from {})", ctx.material.name),
                    ),
                };
            findings.push(MachinabilityFinding {
                severity: MachinabilitySeverity::Warning,
                kind: MachinabilityCheckKind::PresetMaterialMismatch,
                title: format!(
                    "Preset material mismatch ({} vs {})",
                    preset.material, ctx.material.name
                ),
                detail: format!(
                    "Operation uses preset '{}' ({}) on tool '{}', which does not match project workpiece material '{}'.",
                    preset.name, preset.material, tool.name, ctx.material.name
                ),
                suggested_fix: Some(MachinabilityFix::SetPresetId {
                    preset_id: fix_preset_id,
                    label: fix_label,
                }),
            });
        }
    }

    let severity = findings
        .iter()
        .map(|f| f.severity)
        .max()
        .unwrap_or(MachinabilitySeverity::Ok);

    OperationMachinabilityReport {
        setup_id: ctx.setup_id.to_string(),
        setup_name: ctx.setup_name.to_string(),
        op_id: op.id.clone(),
        op_name: op.name.clone(),
        op_kind: op.kind,
        tool_id: op.tool_id.as_ref().map(|id| id.0.clone()),
        tool_name: Some(tool.name.clone()),
        suppressed: false,
        severity,
        axial_depth_mm: ap,
        radial_engagement_mm: ae,
        total_cut_depth_mm,
        metrics: Some(metrics),
        findings,
    }
}

/// Evaluates machinability across every operation in a [`Setup`].
pub fn analyze_setup_machinability(
    setup: &Setup,
    tools: &[Tool],
    material: &WorkpieceMaterialProfile,
    machine: &MachineDefinition,
    cad_doc: Option<&CadDocument>,
    sketches: &[SketchLayer],
    display_unit: DisplayUnit,
) -> SetupMachinabilityReport {
    let empty_cad = CadDocument::empty();
    let doc = cad_doc.unwrap_or(&empty_cad);
    let resolved_setup = setup
        .resolve_with_sketches(doc, sketches, display_unit)
        .ok();

    let mut operations = Vec::with_capacity(setup.operations.len());
    let mut severity = MachinabilitySeverity::Ok;
    let mut critical_count = 0usize;
    let mut warning_count = 0usize;
    let mut info_count = 0usize;
    let mut preceding_rotary: Vec<RotaryOpCoverage> = Vec::new();

    for op in &setup.operations {
        let tool = op
            .tool_id
            .as_ref()
            .and_then(|tid| tools.iter().find(|t| &t.id == tid));
        let cur_rotary_cov = if !op.suppressed
            && op.kind.is_rotary_native()
            && let Some(rs) = resolved_setup.as_ref()
        {
            resolve_rotary_op_coverage(op, tool, rs, cad_doc, sketches, display_unit)
        } else {
            None
        };
        let preceding_rotary_allowance_mm = cur_rotary_cov.and_then(|cur_cov| {
            preceding_rotary
                .iter()
                .filter(|prev| prev.covers_window(&cur_cov))
                .map(|prev| (prev.r_floor - cur_cov.r_floor).max(0.0) + prev.stock_to_leave_mm)
                .reduce(f64::min)
        });
        let ctx = OperationMachinabilityContext {
            setup_id: &setup.id,
            setup_name: &setup.name,
            resolved_setup: resolved_setup.as_ref(),
            cad_doc,
            sketches,
            material,
            machine,
            display_unit,
            preceding_rotary_allowance_mm,
        };
        let rep = analyze_operation_machinability(op, tool, &ctx);
        severity = severity.max(rep.severity);
        for f in &rep.findings {
            match f.severity {
                MachinabilitySeverity::Critical => critical_count += 1,
                MachinabilitySeverity::Warning => warning_count += 1,
                MachinabilitySeverity::Info => info_count += 1,
                MachinabilitySeverity::Ok => {}
            }
        }
        operations.push(rep);
        if tool.is_some()
            && let Some(cov) = cur_rotary_cov
        {
            preceding_rotary.push(cov);
        }
    }

    SetupMachinabilityReport {
        setup_id: setup.id.clone(),
        setup_name: setup.name.clone(),
        severity,
        critical_count,
        warning_count,
        info_count,
        operations,
    }
}

/// Applies a deterministic [`MachinabilityFix`] to `op` and marks it `Dirty`.
///
/// Returns `true` when the operation was mutated, or `false` if the fix is invalid or does not
/// apply to `op.kind`.
pub fn apply_machinability_fix(op: &mut Operation, fix: &MachinabilityFix) -> bool {
    match fix {
        &MachinabilityFix::SetMaxStepdown { stepdown_mm } => {
            if !stepdown_mm.is_finite() || stepdown_mm <= 0.0 {
                return false;
            }
            op.passes.multiple_depths = true;
            op.passes.max_stepdown = ParamLength::from_mm(stepdown_mm);
            if op.feed_overrides.stepdown_mm.is_some() {
                op.feed_overrides.stepdown_mm = Some(stepdown_mm);
            }
            op.mark_dirty();
            true
        }
        &MachinabilityFix::SetStepover { stepover_mm } => {
            if !stepover_mm.is_finite() || stepover_mm <= 0.0 {
                return false;
            }
            match op.strategy_mut() {
                StrategyParams::Facing(p) => p.stepover = ParamLength::from_mm(stepover_mm),
                StrategyParams::Contour2D(p) => {
                    p.roughing_stepover = ParamLength::from_mm(stepover_mm);
                    if p.roughing_passes <= 1 || op.feed_overrides.stepover_mm.is_some() {
                        op.feed_overrides.stepover_mm = Some(stepover_mm);
                    }
                }
                StrategyParams::Pocket2D(p) => match &mut p.strategy {
                    PocketStrategyKind::Adaptive(a) => {
                        a.optimal_load = ParamLength::from_mm(stepover_mm);
                    }
                    PocketStrategyKind::ContourParallel | PocketStrategyKind::ZigZag { .. } => {
                        p.stepover = ParamLength::from_mm(stepover_mm);
                    }
                },
                StrategyParams::Adaptive3D(p) => {
                    p.adaptive.optimal_load = ParamLength::from_mm(stepover_mm);
                }
                StrategyParams::Parallel3D(p) => p.stepover = ParamLength::from_mm(stepover_mm),
                StrategyParams::Scallop3D(p) => {
                    p.max_stepover = ParamLength::from_mm(stepover_mm);
                }
                StrategyParams::Pencil3D(p) => {
                    p.offset_stepover = ParamLength::from_mm(stepover_mm);
                }
                StrategyParams::SlotUndercut(p) => {
                    p.radial_stepover = ParamLength::from_mm(stepover_mm);
                }
                StrategyParams::Dovetail(p) => {
                    p.radial_stepover = ParamLength::from_mm(stepover_mm);
                }
                StrategyParams::Rotary2Linear(p) => p.stepover = ParamLength::from_mm(stepover_mm),
                StrategyParams::Rotary4AxisSim(p) => {
                    p.stepover = ParamLength::from_mm(stepover_mm);
                }
                _ => {
                    op.feed_overrides.stepover_mm = Some(stepover_mm);
                }
            }
            op.mark_dirty();
            true
        }
        &MachinabilityFix::SetCuttingFeed { feed_mm_min } => {
            if !feed_mm_min.is_finite() || feed_mm_min <= 0.0 {
                return false;
            }
            op.feed_overrides.cutting_feed_mm_min = Some(feed_mm_min);
            op.mark_dirty();
            true
        }
        &MachinabilityFix::SetRampFeed { feed_mm_min } => {
            if !feed_mm_min.is_finite() || feed_mm_min <= 0.0 {
                return false;
            }
            op.feed_overrides.ramp_feed_mm_min = Some(feed_mm_min);
            op.mark_dirty();
            true
        }
        &MachinabilityFix::SetPlungeFeed { feed_mm_min } => {
            if !feed_mm_min.is_finite() || feed_mm_min <= 0.0 {
                return false;
            }
            op.feed_overrides.plunge_feed_mm_min = Some(feed_mm_min);
            op.mark_dirty();
            true
        }
        MachinabilityFix::EnableHelicalInnerArcComp => {
            if op.kind != OperationKind::DrillBore {
                return false;
            }
            if let StrategyParams::DrillBore(p) = op.strategy_mut() {
                p.bore_inner_arc_feed_comp = true;
                op.mark_dirty();
                true
            } else {
                false
            }
        }
        MachinabilityFix::DisableDeepBoreFinishPass => {
            if op.kind != OperationKind::DrillBore {
                return false;
            }
            if let StrategyParams::DrillBore(p) = op.strategy_mut() {
                p.bore_finish_pass = false;
                op.mark_dirty();
                true
            } else {
                false
            }
        }
        &MachinabilityFix::EnableBorePeckRetract { clear_depth_mm } => {
            if op.kind != OperationKind::DrillBore
                || !clear_depth_mm.is_finite()
                || clear_depth_mm <= 0.5
            {
                return false;
            }
            if let StrategyParams::DrillBore(p) = op.strategy_mut() {
                p.bore_chip_clear_depth = Some(ParamLength::from_mm(clear_depth_mm));
                op.mark_dirty();
                true
            } else {
                false
            }
        }
        MachinabilityFix::SetPresetId { preset_id, .. } => {
            let trimmed = preset_id.trim();
            if trimmed.is_empty() {
                return false;
            }
            op.preset_id = Some(trimmed.to_string());
            op.mark_dirty();
            true
        }
    }
}

#[cfg(test)]
#[path = "machinability_advisor_tests.rs"]
mod tests;
