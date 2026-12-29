//! Standalone external G-code backplot & 6-rule volumetric crash verification orchestrator
//! (`chip-project::backplot`).
//!
//! Parses external `.nc`/`.ngc`/`.tap`/`.gcode`/`.cnc` files via [`chip_gcode`], deterministically
//! resolves tools and raw stock without creating or mutating any [`crate::ProjectDocument`],
//! validates optional machine travel/spindle/feed limits, and runs [`chip_sim::run_setup_simulation`]
//! (defaulting to [`SimEngineKind::TriDexel`]) across all 6 crash rules with exact 1-based G-code
//! line provenance.

use std::{
    collections::BTreeMap,
    sync::{Arc, atomic::AtomicBool},
};

use chip_cad::{BodyId, CadDocument};
use chip_cam::{
    ResolvedFixtureSolid, ResolvedRotaryConfig, ResolvedSetup, ResolvedStockGeometry,
    RotaryAxisKind, RotaryDirection, RotaryDriveMode, RotaryUnwindMode, SegmentMotion3D, StockAxis,
};
use chip_gcode::{
    GCodeError, HeaderCutterKind, HeaderStockHint, HeaderToolHint, ParseDiagnostic, ParseOptions,
    ParsedGCodeProgram, parse_gcode,
};
use chip_machines::MachineDefinition;
use chip_math::{Aabb3, DVec2, DVec3, DisplayUnit, RigidFrame3};
use chip_sim::{
    MachineKinematicsConfig, SetupSimulationInput, SetupSimulationResult, SimComputeBackendChoice,
    SimEngineKind, SimOperationInput, SimResolution, SimSourceProvenance, SimVerificationConfig,
    run_setup_simulation,
};
use chip_tools::{
    AnalyticCutterEnvelope, CoolantMode, CutterGeometry, CutterKind, SpindleDirection,
    TAPER_ANGLE_DEG_RANGE, Tool, ToolId, ToolLibrary,
};
use serde::{Deserialize, Serialize};

/// Explicit per-`T#` tool binding supplied by CLI, MCP, or GUI callers for standalone backplot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "binding", rename_all = "snake_case")]
pub enum BackplotToolBinding {
    /// Complete explicit [`Tool`] definition (preserving custom flute length, stickout, shank, etc.).
    Tool(Tool),
    /// Compact parametric cutter specification (converted deterministically into a valid [`Tool`]).
    Spec {
        diameter_mm: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        flute_length_mm: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stickout_length_mm: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shank_diameter_mm: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        corner_radius_mm: Option<f64>,
        #[serde(default)]
        is_ball: bool,
        #[serde(default)]
        is_tapered_ball: bool,
        #[serde(default)]
        is_drill: bool,
        #[serde(default)]
        is_chamfer: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tip_diameter_mm: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        included_angle_deg: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        taper_angle_deg: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
}

impl BackplotToolBinding {
    /// Converts this binding into a concrete [`Tool`] assigned to `tool_number`.
    #[must_use]
    pub fn into_tool(&self, tool_number: u32) -> Tool {
        match self {
            Self::Tool(t) => {
                let mut out = t.clone();
                out.tool_number = tool_number;
                out
            }
            Self::Spec {
                diameter_mm,
                flute_length_mm,
                stickout_length_mm,
                shank_diameter_mm,
                corner_radius_mm,
                is_ball,
                is_tapered_ball,
                is_drill,
                is_chamfer,
                tip_diameter_mm,
                included_angle_deg,
                taper_angle_deg,
                name,
            } => {
                let d = diameter_mm.max(0.1);
                let kind = if *is_tapered_ball {
                    CutterKind::TaperedBallEndmill
                } else if *is_ball {
                    CutterKind::BallEndmill
                } else if *is_drill {
                    CutterKind::TwistDrill
                } else if *is_chamfer {
                    CutterKind::ChamferMill
                } else if let Some(cr) = corner_radius_mm
                    && *cr > 1e-4
                    && *cr < 0.5 * d - 1e-4
                {
                    CutterKind::BullNoseEndmill
                } else {
                    CutterKind::FlatEndmill
                };
                let base_d = if *is_tapered_ball {
                    tip_diameter_mm.unwrap_or(d).max(0.05)
                } else {
                    d
                };
                let mut geometry = CutterGeometry::default_for_kind(kind, base_d);
                let flute = flute_length_mm.unwrap_or_else(|| (d * 3.0).clamp(8.0, 40.0));
                let mut stickout = stickout_length_mm
                    .unwrap_or_else(|| (flute + 8.0).max(20.0))
                    .max(flute);
                let overall = (stickout + 20.0).max(flute + 20.0);
                let shank = shank_diameter_mm.unwrap_or(d).max(0.1);
                match &mut geometry {
                    CutterGeometry::TaperedBallEndmill {
                        tip_diameter_mm: tip_out,
                        taper_angle_deg: taper_out,
                        flute_length_mm: fl_out,
                        overall_length_mm: oal_out,
                        shank_diameter_mm: shank_out,
                        ..
                    } => {
                        let taper = taper_angle_deg
                            .unwrap_or(*taper_out)
                            .clamp(*TAPER_ANGLE_DEG_RANGE.start(), *TAPER_ANGLE_DEG_RANGE.end());
                        let (_, z_tan) =
                            CutterGeometry::tapered_ball_tangent_point_mm(*tip_out, taper);
                        let tb_flute = flute.max(z_tan + 0.1);
                        stickout = stickout.max(tb_flute);
                        *taper_out = taper;
                        *fl_out = tb_flute;
                        *oal_out = overall.max(stickout + 20.0);
                        *shank_out = shank_diameter_mm
                            .unwrap_or_else(|| d.max(*tip_out).max(3.175))
                            .max(*tip_out);
                    }
                    CutterGeometry::ChamferMill {
                        tip_diameter_mm: tip_out,
                        included_angle_deg: ang_out,
                        flute_length_mm: fl_out,
                        overall_length_mm: oal_out,
                        shank_diameter_mm: shank_out,
                        ..
                    } => {
                        *tip_out = tip_diameter_mm
                            .unwrap_or(0.0)
                            .clamp(0.0, (d - 0.01).max(0.0));
                        *ang_out = included_angle_deg
                            .or_else(|| taper_angle_deg.map(|t| t * 2.0))
                            .unwrap_or(*ang_out)
                            .clamp(5.0, 175.0);
                        *fl_out = flute;
                        *oal_out = overall;
                        *shank_out = shank;
                    }
                    CutterGeometry::BullNoseEndmill {
                        corner_radius_mm: cr_out,
                        flute_length_mm: fl_out,
                        overall_length_mm: oal_out,
                        shank_diameter_mm: shank_out,
                        ..
                    } => {
                        if let Some(cr) = corner_radius_mm {
                            *cr_out = *cr;
                        }
                        *fl_out = flute;
                        *oal_out = overall;
                        *shank_out = shank;
                    }
                    CutterGeometry::FlatEndmill {
                        flute_length_mm: fl_out,
                        overall_length_mm: oal_out,
                        shank_diameter_mm: shank_out,
                        ..
                    }
                    | CutterGeometry::BallEndmill {
                        flute_length_mm: fl_out,
                        overall_length_mm: oal_out,
                        shank_diameter_mm: shank_out,
                        ..
                    }
                    | CutterGeometry::TwistDrill {
                        flute_length_mm: fl_out,
                        overall_length_mm: oal_out,
                        shank_diameter_mm: shank_out,
                        ..
                    } => {
                        *fl_out = flute;
                        *oal_out = overall;
                        *shank_out = shank;
                    }
                    _ => {}
                }
                let label = name.clone().unwrap_or_else(|| {
                    format!("T{tool_number} {d:.3}mm {}", geometry.kind_label())
                });
                Tool {
                    id: ToolId(format!("backplot_t{tool_number}")),
                    tool_number,
                    length_offset_number: tool_number,
                    diameter_offset_number: tool_number,
                    name: label,
                    vendor: None,
                    product_id: None,
                    native_unit: DisplayUnit::Millimeter,
                    spindle_direction: SpindleDirection::Cw,
                    default_coolant: CoolantMode::Disabled,
                    stickout_length_mm: stickout,
                    geometry,
                    presets: Vec::new(),
                }
            }
        }
    }
}

/// Precedence tier from which a standalone backplot tool was resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackplotToolSource {
    ExplicitOverride,
    HeaderComment,
    ToolLibrary,
    FallbackDefault,
}

/// Resolved cutter geometry for a single tool slot `T#`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackplotToolResolution {
    pub tool_number: u32,
    pub tool: Tool,
    pub source: BackplotToolSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

/// Raw stock specification for standalone G-code backplot (canonical `f64` WCS millimeters).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum BackplotStockSpec {
    /// Use valid header stock comment if present, else auto-fit a tight bounding box around cutting moves.
    AutoFit {
        margin_xy_mm: f64,
        margin_z_top_mm: f64,
        margin_z_bottom_mm: f64,
    },
    /// Explicit axis-aligned WCS bounding box `[min_wcs, max_wcs]`.
    Box { min_wcs: DVec3, max_wcs: DVec3 },
    /// Explicit XY-centered rectangular box (`[-sx/2, sx/2] x [-sy/2, sy/2] x [z_top - sz, z_top]`).
    BoxCentered { size_mm: DVec3, z_top_mm: f64 },
    /// Explicit cylindrical bar stock (ideal for 4th-axis rotary backplot).
    Cylinder {
        axis: StockAxis,
        diameter_mm: f64,
        length_mm: f64,
        center_wcs: DVec3,
    },
}

impl Default for BackplotStockSpec {
    fn default() -> Self {
        Self::AutoFit {
            margin_xy_mm: 5.0,
            margin_z_top_mm: 0.0,
            margin_z_bottom_mm: 2.0,
        }
    }
}

/// Precedence tier from which standalone backplot stock was resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackplotStockSource {
    ExplicitSpec,
    HeaderComment,
    AutoFitFromToolpath,
}

/// Resolved stock solid and optional 4th-axis rotary configuration synthesized for backplot.
#[derive(Debug, Clone, PartialEq)]
pub struct BackplotResolvedStock {
    pub geometry: ResolvedStockGeometry,
    pub source: BackplotStockSource,
    pub rotary: Option<ResolvedRotaryConfig>,
    pub warning: Option<String>,
}

/// Complete request passed to [`run_gcode_backplot`].
#[derive(Clone)]
pub struct BackplotRequest {
    pub gcode_text: String,
    pub source_name: Option<String>,
    pub parse_options: ParseOptions,
    pub tool_overrides: BTreeMap<u32, BackplotToolBinding>,
    pub tool_library: Option<ToolLibrary>,
    pub stock: BackplotStockSpec,
    pub target_cad: Option<Arc<CadDocument>>,
    pub target_bodies: Vec<BodyId>,
    pub fixtures: Vec<ResolvedFixtureSolid>,
    pub machine: Option<MachineDefinition>,
    /// Volumetric simulation engine (defaults to [`SimEngineKind::TriDexel`]).
    pub engine: SimEngineKind,
    pub backend_choice: SimComputeBackendChoice,
    pub resolution: SimResolution,
    pub verify_config: SimVerificationConfig,
    pub cancel: Option<Arc<AtomicBool>>,
}

impl BackplotRequest {
    /// Creates a [`BackplotRequest`] with ChipCutter's canonical defaults
    /// (`SimEngineKind::TriDexel`, `SimComputeBackendChoice::Auto`, `SimResolution::Standard`,
    /// `BackplotStockSpec::default()`).
    pub fn new(gcode_text: impl Into<String>) -> Self {
        Self {
            gcode_text: gcode_text.into(),
            source_name: None,
            parse_options: ParseOptions::default(),
            tool_overrides: BTreeMap::new(),
            tool_library: None,
            stock: BackplotStockSpec::default(),
            target_cad: None,
            target_bodies: Vec::new(),
            fixtures: Vec::new(),
            machine: None,
            engine: SimEngineKind::TriDexel,
            backend_choice: SimComputeBackendChoice::Auto,
            resolution: SimResolution::Standard,
            verify_config: SimVerificationConfig::default(),
            cancel: None,
        }
    }
}

/// Unified output of [`run_gcode_backplot`] consumed identically by CLI, MCP, and GUI.
#[derive(Debug, Clone)]
pub struct BackplotReport {
    /// `true` iff there are zero parse errors, no simulation failure, and zero critical sim errors.
    pub passed: bool,
    pub source_name: Option<String>,
    pub parsed: ParsedGCodeProgram,
    pub parse_diagnostics: Vec<ParseDiagnostic>,
    pub resolved_tools: BTreeMap<u32, BackplotToolResolution>,
    pub resolved_stock: BackplotResolvedStock,
    pub machine_warnings: Vec<String>,
    pub sim_result: Option<SetupSimulationResult>,
    pub sim_error: Option<String>,
}

impl BackplotReport {
    /// Number of resolved tools that fell back to default geometry with an explicit warning.
    #[must_use]
    pub fn fallback_warning_count(&self) -> usize {
        self.resolved_tools
            .values()
            .filter(|r| r.warning.is_some())
            .count()
    }

    /// Total non-critical warnings across parsing, machine limits, fallback tools, and simulation.
    #[must_use]
    pub fn warning_count(&self) -> usize {
        let sim_warnings = self
            .sim_result
            .as_ref()
            .map_or(0, |sim| sim.diagnostic_counts().warnings);
        self.parsed.warning_count()
            + self.machine_warnings.len()
            + self.fallback_warning_count()
            + sim_warnings
    }

    /// Total critical errors across parsing, simulation crash/gouge checks, and simulation
    /// execution failures (`self.sim_error.is_some()` contributes `+1`).
    #[must_use]
    pub fn critical_error_count(&self) -> usize {
        let sim_critical = self
            .sim_result
            .as_ref()
            .map_or(0, |sim| sim.diagnostic_counts().critical_errors);
        self.parsed.error_count() + sim_critical + usize::from(self.sim_error.is_some())
    }

    /// Material volume removed (`mm^3`) during simulation (`0.0` when simulation did not run or
    /// removed no stock).
    #[must_use]
    pub fn removed_volume_mm3(&self) -> f64 {
        self.sim_result.as_ref().map_or(0.0, |sim| {
            (sim.initial_stock_volume_mm3 - sim.remaining_stock_volume_mm3).max(0.0)
        })
    }

    /// Returns `true` when this backplot report passes under `strict` mode (`strict == true`
    /// requires zero warnings in addition to `self.passed`).
    #[must_use]
    pub fn passed_strict(&self, strict: bool) -> bool {
        self.passed && (!strict || self.warning_count() == 0)
    }
}

/// Deterministically resolves every tool number referenced in `parsed` using precedence:
/// 1. Explicit `overrides`
/// 2. Header comment tool hint (`parsed.header.tool_hints`)
/// 3. Optional `library` match by `tool_number`
/// 4. Explicit `6.0 mm` flat endmill fallback (`flute = 22 mm`, `stickout = 30 mm`) with mandatory warning.
#[must_use]
pub fn resolve_backplot_tools(
    parsed: &ParsedGCodeProgram,
    overrides: &BTreeMap<u32, BackplotToolBinding>,
    library: Option<&ToolLibrary>,
) -> BTreeMap<u32, BackplotToolResolution> {
    let mut out = BTreeMap::new();
    let mut tool_nums: Vec<u32> = parsed.tool_numbers_used.clone();
    if tool_nums.is_empty() && !parsed.sections.is_empty() {
        tool_nums.push(parsed.sections[0].tool_number);
    }

    for tnum in tool_nums {
        if out.contains_key(&tnum) {
            continue;
        }
        if let Some(binding) = overrides.get(&tnum) {
            out.insert(
                tnum,
                BackplotToolResolution {
                    tool_number: tnum,
                    tool: binding.into_tool(tnum),
                    source: BackplotToolSource::ExplicitOverride,
                    warning: None,
                },
            );
            continue;
        }
        if let Some(hint) = parsed.header.tool_hints.get(&tnum) {
            out.insert(
                tnum,
                BackplotToolResolution {
                    tool_number: tnum,
                    tool: tool_from_header_hint(hint),
                    source: BackplotToolSource::HeaderComment,
                    warning: None,
                },
            );
            continue;
        }
        if let Some(lib) = library
            && let Some(found) = lib.tools.iter().find(|t| t.tool_number == tnum)
        {
            out.insert(
                tnum,
                BackplotToolResolution {
                    tool_number: tnum,
                    tool: found.clone(),
                    source: BackplotToolSource::ToolLibrary,
                    warning: None,
                },
            );
            continue;
        }
        let fallback = fallback_default_tool(tnum);
        out.insert(
            tnum,
            BackplotToolResolution {
                tool_number: tnum,
                tool: fallback,
                source: BackplotToolSource::FallbackDefault,
                warning: Some(format!(
                    "T{tnum} not specified via override, header comment, or tool library; assumed fallback 6.0 mm flat endmill (flute 22.0 mm, stickout 30.0 mm)."
                )),
            },
        );
    }

    out
}

fn tool_from_header_hint(hint: &HeaderToolHint) -> Tool {
    let d = hint.diameter_mm.max(0.1);
    let flute = hint
        .flute_length_mm
        .unwrap_or_else(|| (d * 3.0).clamp(12.0, 40.0));
    let mut stickout = hint
        .stickout_mm
        .unwrap_or_else(|| (flute + 8.0).max(25.0))
        .max(flute);
    let overall = (stickout + 20.0).max(flute + 20.0);
    let shank = hint.shank_diameter_mm.unwrap_or(d).max(0.1);

    let effective_kind = match hint.cutter_kind {
        Some(HeaderCutterKind::BallEndmill) if hint.taper_angle_deg.is_some_and(|t| t > 0.0) => {
            Some(HeaderCutterKind::TaperedBallEndmill)
        }
        other => other,
    };

    let geometry = match effective_kind {
        Some(HeaderCutterKind::TaperedBallEndmill) => {
            let tip = hint.tip_diameter_mm.unwrap_or(d).max(0.05);
            let taper = hint
                .taper_angle_deg
                .or_else(|| hint.included_angle_deg.map(|a| 0.5 * a))
                .unwrap_or(5.0)
                .clamp(0.5, 44.0);
            let (_, z_tan) = CutterGeometry::tapered_ball_tangent_point_mm(tip, taper);
            let tb_flute = flute.max(z_tan + 0.1);
            stickout = stickout.max(tb_flute);
            let tb_overall = overall.max(stickout + 20.0);
            let tb_shank = hint
                .shank_diameter_mm
                .unwrap_or_else(|| {
                    (tip + 2.0 * tb_flute * taper.to_radians().tan())
                        .max(d)
                        .max(3.175)
                })
                .max(tip);
            CutterGeometry::TaperedBallEndmill {
                tip_diameter_mm: tip,
                taper_angle_deg: taper,
                flute_length_mm: tb_flute,
                overall_length_mm: tb_overall,
                shank_diameter_mm: tb_shank,
                flutes: 2,
            }
        }
        Some(HeaderCutterKind::BallEndmill) => CutterGeometry::BallEndmill {
            diameter_mm: d,
            flute_length_mm: flute,
            overall_length_mm: overall,
            shank_diameter_mm: shank,
            flutes: 2,
        },
        Some(HeaderCutterKind::BullNoseEndmill) => {
            let cr = hint
                .corner_radius_mm
                .unwrap_or(0.15 * d)
                .clamp(0.05, (0.5 * d - 0.05).max(0.05));
            if cr < 0.5 * d - 1e-4 {
                CutterGeometry::BullNoseEndmill {
                    diameter_mm: d,
                    corner_radius_mm: cr,
                    flute_length_mm: flute,
                    overall_length_mm: overall,
                    shank_diameter_mm: shank,
                    flutes: 3,
                }
            } else {
                CutterGeometry::BallEndmill {
                    diameter_mm: d,
                    flute_length_mm: flute,
                    overall_length_mm: overall,
                    shank_diameter_mm: shank,
                    flutes: 2,
                }
            }
        }
        Some(HeaderCutterKind::ChamferMill) => {
            let ang = hint
                .included_angle_deg
                .or_else(|| hint.taper_angle_deg.map(|t| t * 2.0))
                .unwrap_or(90.0)
                .clamp(5.0, 175.0);
            let tip = hint
                .tip_diameter_mm
                .unwrap_or(0.0)
                .clamp(0.0, (d - 0.01).max(0.0));
            CutterGeometry::ChamferMill {
                diameter_mm: d,
                tip_diameter_mm: tip,
                included_angle_deg: ang,
                flute_length_mm: flute,
                overall_length_mm: overall,
                shank_diameter_mm: shank,
                flutes: 2,
            }
        }
        Some(HeaderCutterKind::TwistDrill) => {
            let point_ang = hint
                .point_angle_deg
                .or(hint.taper_angle_deg)
                .unwrap_or(118.0)
                .clamp(60.0, 170.0);
            CutterGeometry::TwistDrill {
                diameter_mm: d,
                point_angle_deg: point_ang,
                flute_length_mm: flute,
                overall_length_mm: overall,
                shank_diameter_mm: shank,
                flutes: 2,
            }
        }
        Some(HeaderCutterKind::FaceMill) => {
            let fm_flute = hint
                .flute_length_mm
                .unwrap_or_else(|| flute.min(12.0))
                .max(0.1);
            stickout = stickout.max(fm_flute);
            let fm_overall = overall.max(stickout + 20.0);
            CutterGeometry::FaceMill {
                cutting_diameter_mm: d,
                outside_diameter_mm: d,
                corner_radius_mm: hint.corner_radius_mm.unwrap_or(0.4).clamp(0.0, 0.25 * d),
                flute_length_mm: fm_flute,
                overall_length_mm: fm_overall,
                shank_diameter_mm: hint
                    .shank_diameter_mm
                    .unwrap_or_else(|| (d * 0.5).clamp(6.0, 20.0))
                    .max(0.1),
                flutes: 4,
            }
        }
        Some(HeaderCutterKind::ThreadMill) => {
            let max_neck = (d - 0.01).max(0.05 * d);
            let neck_d = hint
                .neck_diameter_mm
                .unwrap_or(0.6 * d)
                .clamp(0.05_f64.min(0.5 * max_neck), max_neck);
            let pitch = hint.pitch_mm.unwrap_or(1.25).max(0.1);
            let teeth = hint.teeth_count.unwrap_or(1).max(1);
            let thread_ang = hint.thread_angle_deg.unwrap_or(60.0).clamp(29.0, 90.0);
            let tm_flute = hint
                .flute_length_mm
                .unwrap_or(pitch * f64::from(teeth))
                .max(0.1);
            let neck_len = hint
                .neck_length_mm
                .unwrap_or_else(|| (tm_flute + 10.0).max(d * 2.5))
                .max(tm_flute);
            stickout = stickout.max(neck_len).max(tm_flute);
            let tm_overall = overall.max(stickout + 20.0).max(neck_len + 10.0);
            let tm_shank = hint.shank_diameter_mm.unwrap_or(d.max(6.0)).max(0.1);
            CutterGeometry::ThreadMill {
                diameter_mm: d,
                neck_diameter_mm: neck_d,
                neck_length_mm: neck_len,
                pitch_mm: pitch,
                teeth_count: teeth,
                thread_angle_deg: thread_ang,
                flute_length_mm: tm_flute,
                overall_length_mm: tm_overall,
                shank_diameter_mm: tm_shank,
                flutes: 3,
            }
        }
        Some(HeaderCutterKind::LollipopEndmill) => {
            let max_neck = (d - 0.01).max(0.05 * d);
            let neck_d = hint
                .neck_diameter_mm
                .unwrap_or(0.5 * d)
                .clamp(0.05_f64.min(0.5 * max_neck), max_neck);
            let sphere_h = CutterGeometry::lollipop_sphere_height_mm(d, neck_d).min(d);
            let lol_flute = hint
                .flute_length_mm
                .unwrap_or(sphere_h)
                .clamp(0.05_f64.min(0.5 * d), d);
            let neck_len = hint
                .neck_length_mm
                .unwrap_or_else(|| (d * 2.5).max(lol_flute + 6.0))
                .max(lol_flute);
            stickout = stickout.max(neck_len).max(lol_flute);
            let lol_overall = overall.max(stickout + 20.0).max(neck_len + 10.0);
            CutterGeometry::LollipopEndmill {
                diameter_mm: d,
                neck_diameter_mm: neck_d,
                neck_length_mm: neck_len,
                flute_length_mm: lol_flute,
                overall_length_mm: lol_overall,
                shank_diameter_mm: shank,
                flutes: 2,
            }
        }
        Some(HeaderCutterKind::SlotMill) => {
            let thickness = hint
                .flute_length_mm
                .unwrap_or_else(|| (0.35 * d).max(1.0))
                .max(0.1);
            let max_neck = (d - 0.01).max(0.05 * d);
            let neck_d = hint
                .neck_diameter_mm
                .unwrap_or(0.45 * d)
                .clamp(0.05_f64.min(0.5 * max_neck), max_neck);
            let max_rc = (0.5 * thickness).min(0.5 * d - 1e-3).max(0.0);
            let cr = hint.corner_radius_mm.unwrap_or(0.0).clamp(0.0, max_rc);
            let neck_len = hint
                .neck_length_mm
                .unwrap_or_else(|| (thickness + 12.0).max(d * 1.5))
                .max(thickness);
            stickout = stickout.max(neck_len).max(thickness);
            let slot_overall = overall.max(stickout + 20.0).max(neck_len + 10.0);
            CutterGeometry::SlotMill {
                diameter_mm: d,
                cutting_thickness_mm: thickness,
                corner_radius_mm: cr,
                neck_diameter_mm: neck_d,
                neck_length_mm: neck_len,
                overall_length_mm: slot_overall,
                shank_diameter_mm: shank,
                flutes: 4,
            }
        }
        Some(HeaderCutterKind::DovetailCutter) => {
            let side_ang = hint.side_angle_deg.unwrap_or(60.0).clamp(16.0, 84.0);
            let max_h = (0.45 * d * side_ang.to_radians().tan()).max(0.1);
            let cut_h = hint
                .flute_length_mm
                .unwrap_or_else(|| (0.5 * d).min(max_h))
                .clamp(0.1, max_h);
            let max_rc = (0.5 * cut_h).min(0.5 * d - 1e-3).max(0.0);
            let cr = hint.corner_radius_mm.unwrap_or(0.0).clamp(0.0, max_rc);
            let top_d = CutterGeometry::dovetail_top_diameter_mm(d, side_ang, cut_h, cr);
            let max_neck = top_d.min(d - 0.01).max(0.05 * d);
            let neck_d = hint
                .neck_diameter_mm
                .unwrap_or(0.8 * max_neck)
                .clamp(0.05_f64.min(0.5 * max_neck), max_neck);
            let neck_len = hint
                .neck_length_mm
                .unwrap_or_else(|| (cut_h + 10.0).max(d * 1.5))
                .max(cut_h);
            stickout = stickout.max(neck_len).max(cut_h);
            let dove_overall = overall.max(stickout + 20.0).max(neck_len + 10.0);
            CutterGeometry::DovetailCutter {
                diameter_mm: d,
                side_angle_deg: side_ang,
                cutting_height_mm: cut_h,
                corner_radius_mm: cr,
                neck_diameter_mm: neck_d,
                neck_length_mm: neck_len,
                overall_length_mm: dove_overall,
                shank_diameter_mm: shank,
                flutes: 4,
            }
        }
        Some(HeaderCutterKind::FlatEndmill) | None => {
            if let Some(cr) = hint.corner_radius_mm
                && cr > 1e-4
                && cr < 0.5 * d - 1e-4
            {
                CutterGeometry::BullNoseEndmill {
                    diameter_mm: d,
                    corner_radius_mm: cr,
                    flute_length_mm: flute,
                    overall_length_mm: overall,
                    shank_diameter_mm: shank,
                    flutes: 3,
                }
            } else {
                CutterGeometry::FlatEndmill {
                    diameter_mm: d,
                    flute_length_mm: flute,
                    overall_length_mm: overall,
                    shank_diameter_mm: shank,
                    flutes: 3,
                }
            }
        }
    };

    Tool {
        id: ToolId(format!("backplot_header_t{}", hint.tool_number)),
        tool_number: hint.tool_number,
        length_offset_number: hint.tool_number,
        diameter_offset_number: hint.tool_number,
        name: if hint.description.is_empty() {
            format!("T{} {d:.3}mm {}", hint.tool_number, geometry.kind_label())
        } else {
            hint.description.clone()
        },
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Disabled,
        stickout_length_mm: stickout,
        geometry,
        presets: Vec::new(),
    }
}

fn fallback_default_tool(tool_number: u32) -> Tool {
    Tool {
        id: ToolId(format!("backplot_fallback_t{tool_number}")),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("T{tool_number} Fallback 6.0mm Flat Endmill"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Disabled,
        stickout_length_mm: 30.0,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm: 6.0,
            flute_length_mm: 22.0,
            overall_length_mm: 55.0,
            shank_diameter_mm: 6.0,
            flutes: 3,
        },
        presets: Vec::new(),
    }
}

/// Deterministically resolves standalone backplot stock (and optional 4th-axis rotary config)
/// using precedence:
/// 1. Explicit `BackplotStockSpec` (`Box` / `BoxCentered` / `Cylinder`)
/// 2. Header comment stock hint (when `AutoFit` is selected and header hint is valid)
/// 3. Auto-fit bounding box/cylinder over cutting moves expanded by max tool radius + margin.
#[must_use]
pub fn resolve_backplot_stock(
    parsed: &ParsedGCodeProgram,
    spec: &BackplotStockSpec,
    resolved_tools: &BTreeMap<u32, BackplotToolResolution>,
    target_cad: Option<&CadDocument>,
) -> BackplotResolvedStock {
    let max_tool_radius = resolved_tools
        .values()
        .map(|r| AnalyticCutterEnvelope::from_geometry(&r.tool.geometry).cutting_radius_mm())
        .fold(3.0_f64, f64::max);

    let (cut_bounds, cut_body_max_z, all_bounds) = collect_toolpath_bounds(parsed);
    let cad_bounds = target_cad
        .filter(|d| d.has_3d_geometry() && d.aabb_mm.is_valid())
        .map(|d| d.aabb_mm);

    let (geometry, source, warning) = match *spec {
        BackplotStockSpec::Box { min_wcs, max_wcs } => {
            let min = min_wcs.min(max_wcs);
            let mut max = min_wcs.max(max_wcs);
            if max.x - min.x < 1.0 {
                max.x = min.x + 1.0;
            }
            if max.y - min.y < 1.0 {
                max.y = min.y + 1.0;
            }
            if max.z - min.z < 1.0 {
                max.z = min.z + 1.0;
            }
            (
                ResolvedStockGeometry::axis_aligned_box(Aabb3 { min, max }),
                BackplotStockSource::ExplicitSpec,
                None,
            )
        }
        BackplotStockSpec::BoxCentered { size_mm, z_top_mm } => {
            let sx = size_mm.x.max(1.0);
            let sy = size_mm.y.max(1.0);
            let sz = size_mm.z.max(1.0);
            let aabb = Aabb3 {
                min: DVec3::new(-0.5 * sx, -0.5 * sy, z_top_mm - sz),
                max: DVec3::new(0.5 * sx, 0.5 * sy, z_top_mm),
            };
            (
                ResolvedStockGeometry::axis_aligned_box(aabb),
                BackplotStockSource::ExplicitSpec,
                None,
            )
        }
        BackplotStockSpec::Cylinder {
            axis,
            diameter_mm,
            length_mm,
            center_wcs,
        } => {
            let r = (0.5 * diameter_mm).max(0.5);
            let l = length_mm.max(1.0);
            let geom = build_axis_aligned_cylinder(axis, center_wcs, r, -0.5 * l, 0.5 * l);
            (geom, BackplotStockSource::ExplicitSpec, None)
        }
        BackplotStockSpec::AutoFit {
            margin_xy_mm,
            margin_z_top_mm,
            margin_z_bottom_mm,
        } => {
            if let Some(hint) = &parsed.header.stock_hint {
                let geom = resolve_header_stock_hint(
                    hint,
                    parsed.header.wcs_origin_hint.as_deref(),
                    &cut_bounds,
                    max_tool_radius,
                    cad_bounds,
                );
                (geom, BackplotStockSource::HeaderComment, None)
            } else if let Some(rot_letter) = parsed.detected_rotary_axis {
                let axis = stock_axis_for_rotary_letter(rot_letter);
                let geom = autofit_rotary_cylinder(
                    axis,
                    &cut_bounds,
                    &all_bounds,
                    cad_bounds,
                    max_tool_radius,
                    margin_xy_mm.max(0.0),
                );
                (geom, BackplotStockSource::AutoFitFromToolpath, None)
            } else {
                let geom = autofit_box_stock(
                    &cut_bounds,
                    cut_body_max_z,
                    &all_bounds,
                    cad_bounds,
                    max_tool_radius,
                    margin_xy_mm.max(0.0),
                    margin_z_top_mm.max(0.0),
                    margin_z_bottom_mm.max(0.0),
                );
                (geom, BackplotStockSource::AutoFitFromToolpath, None)
            }
        }
    };

    let rotary = synthesize_rotary_config(parsed, &geometry);
    BackplotResolvedStock {
        geometry,
        source,
        rotary,
        warning,
    }
}

/// Validates axis travel envelope, rotary capacity, max spindle RPM, and XY/Z cutting feedrates
/// of a parsed G-code program against `machine` using [`MachineDefinition`] limit checks shared
/// with [`crate::validation::validate_project`] and [`crate::validation::validate_setup_machine_limits`].
#[must_use]
pub fn validate_backplot_machine_limits(
    parsed: &ParsedGCodeProgram,
    resolved_stock: &BackplotResolvedStock,
    machine: &MachineDefinition,
) -> Vec<String> {
    let mut warnings = Vec::new();
    for v in machine.check_travel_bounds_mm(&resolved_stock.geometry.aabb_wcs()) {
        warnings.push(format!("Stock {}", v.message));
    }

    // Check total programmed toolpath travel span as well
    let mut tp_bounds = Aabb3::EMPTY;
    for sec in &parsed.sections {
        if sec.toolpath.stats.bounds_wcs.is_valid() {
            extend_aabb(&mut tp_bounds, &sec.toolpath.stats.bounds_wcs);
        }
    }
    for v in machine.check_travel_bounds_mm(&tp_bounds) {
        warnings.push(format!("Programmed toolpath {}", v.message));
    }

    if let Some(rot) = resolved_stock.rotary {
        let dia = rot.stock_outer_radius_mm * 2.0;
        let len = (rot.stock_u_max - rot.stock_u_min).abs();
        if let Some(v) = machine.check_rotary_stock_capacity_mm(rot.axis_letter, dia, len) {
            warnings.push(v.message);
        }
    }

    for sec in &parsed.sections {
        let sec_label = format!("Section {} (T{})", sec.section_index + 1, sec.tool_number);
        let mut max_rpm = 0.0_f64;
        let mut min_nonzero_rpm = f64::INFINITY;
        for ev in &sec.toolpath.events {
            if let chip_cam::ClEvent::SpindleStart { rpm, .. } = *ev
                && rpm > 0.0
            {
                max_rpm = max_rpm.max(rpm);
                min_nonzero_rpm = min_nonzero_rpm.min(rpm);
            }
        }
        if let Some(v) = machine.check_spindle_rpm(max_rpm) {
            warnings.push(format!("{sec_label}: {}", v.message));
        }
        if min_nonzero_rpm.is_finite()
            && (min_nonzero_rpm - max_rpm).abs() > 1e-6
            && let Some(v) = machine.check_spindle_rpm(min_nonzero_rpm)
        {
            warnings.push(format!("{sec_label}: {}", v.message));
        }

        let mut max_xy_feed = 0.0_f64;
        let mut max_plunge_feed = 0.0_f64;
        for seg in &sec.toolpath.segments_wcs {
            if let SegmentMotion3D::Linear { feed_mm_min, .. }
            | SegmentMotion3D::Arc { feed_mm_min, .. } = seg.motion
            {
                let dxy = (seg.end_wcs.x - seg.start_wcs.x).hypot(seg.end_wcs.y - seg.start_wcs.y);
                let dz = seg.end_wcs.z - seg.start_wcs.z;
                if dxy <= 1e-4 && dz < -1e-4 {
                    max_plunge_feed = max_plunge_feed.max(feed_mm_min);
                } else {
                    max_xy_feed = max_xy_feed.max(feed_mm_min);
                }
            }
        }
        if let Some(v) = machine.check_feed_rate_mm_min(max_xy_feed) {
            warnings.push(format!("{sec_label}: {}", v.message));
        }
        if let Some(v) = machine.check_plunge_feed_rate_mm_min(max_plunge_feed) {
            warnings.push(format!("{sec_label}: {}", v.message));
        }
    }

    warnings
}

/// Executes the complete standalone G-code backplot & 6-rule crash verification pipeline.
pub fn run_gcode_backplot(req: &BackplotRequest) -> Result<BackplotReport, GCodeError> {
    let parsed = parse_gcode(&req.gcode_text, &req.parse_options)?;
    let parse_diagnostics = parsed.diagnostics.clone();
    let has_parse_errors = parsed.has_errors();

    let resolved_tools =
        resolve_backplot_tools(&parsed, &req.tool_overrides, req.tool_library.as_ref());
    let resolved_stock = resolve_backplot_stock(
        &parsed,
        &req.stock,
        &resolved_tools,
        req.target_cad.as_deref(),
    );
    let machine_warnings = req
        .machine
        .as_ref()
        .map(|m| validate_backplot_machine_limits(&parsed, &resolved_stock, m))
        .unwrap_or_default();

    // If there are no motion segments at all, return the parsed report without invoking stock sim.
    if parsed.sections.is_empty() || parsed.total_segments == 0 {
        return Ok(BackplotReport {
            passed: !has_parse_errors,
            source_name: req.source_name.clone(),
            parsed,
            parse_diagnostics,
            resolved_tools,
            resolved_stock,
            machine_warnings,
            sim_result: None,
            sim_error: None,
        });
    }

    let empty_cad = CadDocument::empty();
    let cad_doc: &CadDocument = req.target_cad.as_deref().unwrap_or(&empty_cad);
    let model_aabb_wcs = if cad_doc.has_3d_geometry() && cad_doc.aabb_mm.is_valid() {
        cad_doc.aabb_mm
    } else {
        resolved_stock.geometry.aabb_wcs()
    };

    let stock_top_z = resolved_stock.geometry.aabb_wcs().max.z;
    let clearance_z = parsed
        .header
        .safe_clearance_z_mm
        .unwrap_or(stock_top_z + 15.0);
    let retract_z = parsed.header.safe_retract_z_mm.unwrap_or(stock_top_z + 5.0);

    let resolved_setup = ResolvedSetup {
        frame: RigidFrame3::IDENTITY,
        model_pose: RigidFrame3::IDENTITY,
        model_aabb_wcs,
        stock: resolved_stock.geometry,
        rotary: resolved_stock.rotary,
        clearance_z_wcs: clearance_z,
        retract_z_wcs: retract_z,
        fixture_plate_wcs_shift_xy_mm: DVec2::ZERO,
        probed_pin_datum: None,
    };

    let op_names: Vec<String> = parsed
        .sections
        .iter()
        .map(|sec| {
            let tname = resolved_tools
                .get(&sec.tool_number)
                .map_or("Tool", |r| r.tool.name.as_str());
            format!(
                "Section {} - T{} ({tname})",
                sec.section_index + 1,
                sec.tool_number
            )
        })
        .collect();

    let section_tools: Vec<Tool> = parsed
        .sections
        .iter()
        .map(|sec| {
            resolved_tools.get(&sec.tool_number).map_or_else(
                || fallback_default_tool(sec.tool_number),
                |r| r.tool.clone(),
            )
        })
        .collect();
    let mut sim_ops: Vec<SimOperationInput<'_>> = Vec::with_capacity(parsed.sections.len());
    for (idx, sec) in parsed.sections.iter().enumerate() {
        let tool_ref = &section_tools[idx];
        let fallback_rpm = sec
            .toolpath
            .events
            .iter()
            .find_map(|ev| match *ev {
                chip_cam::ClEvent::SpindleStart { rpm, .. } if rpm > 0.0 => Some(rpm),
                _ => None,
            })
            .unwrap_or(12_000.0);

        sim_ops.push(SimOperationInput {
            op_id: &sec.toolpath.op_id,
            op_name: &op_names[idx],
            tool: tool_ref,
            fallback_spindle_rpm: fallback_rpm,
            intentional_edge_break_mm: 0.0,
            toolpath: &sec.toolpath,
            source_provenance: Some(SimSourceProvenance {
                segment_source_lines: &sec.segment_source_lines,
                raw_source_lines: &parsed.raw_lines,
            }),
        });
    }

    let kinematics = req
        .machine
        .as_ref()
        .map_or_else(MachineKinematicsConfig::default, |m| m.kinematics);

    let mut sim_input = SetupSimulationInput::new(cad_doc, &resolved_setup, &sim_ops)
        .with_engine(req.engine)
        .with_backend_choice(req.backend_choice)
        .with_resolution(req.resolution);
    sim_input.target_bodies = &req.target_bodies;
    sim_input.fixtures = &req.fixtures;
    sim_input.kinematics = kinematics;
    sim_input.verify_config = req.verify_config;
    sim_input.cancel = req.cancel.as_deref();

    match run_setup_simulation(&sim_input) {
        Ok(sim) => {
            let passed = !has_parse_errors && sim.passed();
            Ok(BackplotReport {
                passed,
                source_name: req.source_name.clone(),
                parsed,
                parse_diagnostics,
                resolved_tools,
                resolved_stock,
                machine_warnings,
                sim_result: Some(sim),
                sim_error: None,
            })
        }
        Err(err) => Ok(BackplotReport {
            passed: false,
            source_name: req.source_name.clone(),
            parsed,
            parse_diagnostics,
            resolved_tools,
            resolved_stock,
            machine_warnings,
            sim_result: None,
            sim_error: Some(err.to_string()),
        }),
    }
}

fn collect_toolpath_bounds(parsed: &ParsedGCodeProgram) -> (Aabb3, Option<f64>, Aabb3) {
    let mut cut_bounds = Aabb3::EMPTY;
    let mut all_bounds = Aabb3::EMPTY;
    let mut cut_body_max_z: Option<f64> = None;

    for sec in &parsed.sections {
        for seg in &sec.toolpath.segments_wcs {
            all_bounds.extend_point(seg.start_wcs);
            all_bounds.extend_point(seg.end_wcs);
            if matches!(
                seg.motion,
                SegmentMotion3D::Linear { .. } | SegmentMotion3D::Arc { .. }
            ) {
                cut_bounds.extend_point(seg.start_wcs);
                cut_bounds.extend_point(seg.end_wcs);
                if matches!(seg.motion, SegmentMotion3D::Arc { .. }) {
                    for i in 1..8 {
                        let p = seg.sample_point(f64::from(i) / 8.0);
                        cut_bounds.extend_point(p);
                        all_bounds.extend_point(p);
                    }
                }
                // For top-of-stock clamping, inspect the lower Z of plunge/ramp moves and horizontal cut Zs
                let body_z = if (seg.end_wcs.z - seg.start_wcs.z).abs() <= 1e-4 {
                    seg.end_wcs.z
                } else {
                    seg.start_wcs.z.min(seg.end_wcs.z)
                };
                cut_body_max_z = Some(cut_body_max_z.map_or(body_z, |prev| prev.max(body_z)));
            }
        }
    }
    (cut_bounds, cut_body_max_z, all_bounds)
}

#[allow(clippy::too_many_arguments)]
fn autofit_box_stock(
    cut_bounds: &Aabb3,
    cut_body_max_z: Option<f64>,
    all_bounds: &Aabb3,
    cad_bounds: Option<Aabb3>,
    max_tool_radius: f64,
    margin_xy_mm: f64,
    margin_z_top_mm: f64,
    margin_z_bottom_mm: f64,
) -> ResolvedStockGeometry {
    let pad_xy = max_tool_radius + margin_xy_mm;

    let mut base = Aabb3::EMPTY;
    if cut_bounds.is_valid() {
        extend_aabb(&mut base, cut_bounds);
    } else if all_bounds.is_valid() {
        extend_aabb(&mut base, all_bounds);
    }
    if let Some(cb) = cad_bounds {
        extend_aabb(&mut base, &cb);
    }
    if !base.is_valid() {
        return ResolvedStockGeometry::axis_aligned_box(Aabb3 {
            min: DVec3::new(-50.0, -50.0, -20.0),
            max: DVec3::new(50.0, 50.0, 0.0),
        });
    }

    let min_x = base.min.x - pad_xy;
    let max_x = base.max.x + pad_xy;
    let min_y = base.min.y - pad_xy;
    let max_y = base.max.y + pad_xy;

    let body_max_z = cut_body_max_z.unwrap_or(base.min.z);
    let mut z_top = if let Some(cb) = cad_bounds {
        cb.max.z.max(if base.min.z < -1e-4 && body_max_z <= 1e-4 {
            0.0
        } else {
            body_max_z
        }) + margin_z_top_mm
    } else if base.min.z < -1e-4 && body_max_z <= 1e-4 {
        // Standard top-of-stock WCS Z=0: clamp Z_top to 0 + margin so G0 plunges at Z<0 are caught!
        margin_z_top_mm
    } else {
        body_max_z.max(base.min.z + 2.0) + margin_z_top_mm
    };

    let z_bottom = (base.min.z - margin_z_bottom_mm).min(z_top - 2.0);
    if z_top - z_bottom < 2.0 {
        z_top = z_bottom + 2.0;
    }

    ResolvedStockGeometry::axis_aligned_box(Aabb3 {
        min: DVec3::new(min_x, min_y, z_bottom),
        max: DVec3::new(max_x, max_y, z_top),
    })
}

fn resolve_header_stock_hint(
    hint: &HeaderStockHint,
    wcs_hint: Option<&str>,
    cut_bounds: &Aabb3,
    max_tool_radius: f64,
    cad_bounds: Option<Aabb3>,
) -> ResolvedStockGeometry {
    match *hint {
        HeaderStockHint::Box {
            size_mm,
            origin_offset_mm,
        } => {
            let sx = size_mm.x.max(1.0);
            let sy = size_mm.y.max(1.0);
            let sz = size_mm.z.max(1.0);
            if let Some(off) = origin_offset_mm {
                // Fusion `STOCK/BLOCK,dx,dy,dz,ox,oy,oz`: positive offsets represent `-box.lower`
                let min_corner = if off.x >= 0.0 && off.y >= 0.0 && off.z >= 0.0 {
                    -off
                } else {
                    off
                };
                return ResolvedStockGeometry::axis_aligned_box(Aabb3 {
                    min: min_corner,
                    max: min_corner + DVec3::new(sx, sy, sz),
                });
            }

            let wcs_lc = wcs_hint.unwrap_or("").to_ascii_lowercase();
            let ref_bounds = cad_bounds.or_else(|| cut_bounds.is_valid().then_some(*cut_bounds));

            let (min_x, max_x) = if wcs_lc.contains("left") {
                (0.0, sx)
            } else if wcs_lc.contains("right") {
                (-sx, 0.0)
            } else if wcs_lc.contains("center") {
                (-0.5 * sx, 0.5 * sx)
            } else if let Some(b) = ref_bounds
                && b.min.x >= -max_tool_radius - 1.0
                && b.max.x <= sx + max_tool_radius + 1.0
            {
                (0.0, sx)
            } else if let Some(b) = ref_bounds {
                let cx = 0.5 * (b.min.x + b.max.x);
                (cx - 0.5 * sx, cx + 0.5 * sx)
            } else {
                (-0.5 * sx, 0.5 * sx)
            };

            let (min_y, max_y) = if wcs_lc.contains("front") {
                (0.0, sy)
            } else if wcs_lc.contains("back") || wcs_lc.contains("rear") {
                (-sy, 0.0)
            } else if wcs_lc.contains("center") {
                (-0.5 * sy, 0.5 * sy)
            } else if let Some(b) = ref_bounds
                && b.min.y >= -max_tool_radius - 1.0
                && b.max.y <= sy + max_tool_radius + 1.0
            {
                (0.0, sy)
            } else if let Some(b) = ref_bounds {
                let cy = 0.5 * (b.min.y + b.max.y);
                (cy - 0.5 * sy, cy + 0.5 * sy)
            } else {
                (-0.5 * sy, 0.5 * sy)
            };

            let (min_z, max_z) = if wcs_lc.contains("top") {
                (-sz, 0.0)
            } else if wcs_lc.contains("bottom") {
                (0.0, sz)
            } else if wcs_lc.contains("center") {
                (-0.5 * sz, 0.5 * sz)
            } else if let Some(b) = ref_bounds
                && b.min.z < -1e-4
            {
                (-sz, 0.0)
            } else {
                (0.0, sz)
            };

            ResolvedStockGeometry::axis_aligned_box(Aabb3 {
                min: DVec3::new(min_x, min_y, min_z),
                max: DVec3::new(max_x, max_y, max_z),
            })
        }
        HeaderStockHint::Cylinder {
            axis_label,
            diameter_mm,
            length_mm,
        } => {
            let axis = match axis_label {
                'Y' => StockAxis::Y,
                'Z' => StockAxis::Z,
                _ => StockAxis::X,
            };
            let r = (0.5 * diameter_mm).max(0.5);
            let l = length_mm.max(1.0);
            let ref_bounds = cad_bounds.or_else(|| cut_bounds.is_valid().then_some(*cut_bounds));
            let (u_min, u_max) = if let Some(b) = ref_bounds {
                let (b_min, b_max) = match axis {
                    StockAxis::X => (b.min.x, b.max.x),
                    StockAxis::Y => (b.min.y, b.max.y),
                    StockAxis::Z => (b.min.z, b.max.z),
                };
                if b_min >= -max_tool_radius - 1.0 && b_max <= l + max_tool_radius + 1.0 {
                    (0.0, l)
                } else {
                    (-0.5 * l, 0.5 * l)
                }
            } else {
                (-0.5 * l, 0.5 * l)
            };
            build_axis_aligned_cylinder(axis, DVec3::ZERO, r, u_min, u_max)
        }
    }
}

fn autofit_rotary_cylinder(
    axis: StockAxis,
    cut_bounds: &Aabb3,
    all_bounds: &Aabb3,
    cad_bounds: Option<Aabb3>,
    max_tool_radius: f64,
    margin_mm: f64,
) -> ResolvedStockGeometry {
    let base = if cut_bounds.is_valid() {
        *cut_bounds
    } else if let Some(cb) = cad_bounds {
        cb
    } else if all_bounds.is_valid() {
        *all_bounds
    } else {
        Aabb3 {
            min: DVec3::new(-40.0, -20.0, -20.0),
            max: DVec3::new(40.0, 20.0, 20.0),
        }
    };

    let (u_min, u_max, r_max) = match axis {
        StockAxis::X => {
            let r = base
                .min
                .y
                .abs()
                .max(base.max.y.abs())
                .max(base.min.z.abs())
                .max(base.max.z.abs());
            (base.min.x, base.max.x, r)
        }
        StockAxis::Y => {
            let r = base
                .min
                .x
                .abs()
                .max(base.max.x.abs())
                .max(base.min.z.abs())
                .max(base.max.z.abs());
            (base.min.y, base.max.y, r)
        }
        StockAxis::Z => {
            let r = base
                .min
                .x
                .abs()
                .max(base.max.x.abs())
                .max(base.min.y.abs())
                .max(base.max.y.abs());
            (base.min.z, base.max.z, r)
        }
    };

    let pad = max_tool_radius + margin_mm;
    let radius = (r_max + 1.0).max(5.0);
    build_axis_aligned_cylinder(axis, DVec3::ZERO, radius, u_min - pad, u_max + pad)
}

fn build_axis_aligned_cylinder(
    axis: StockAxis,
    center_wcs: DVec3,
    radius_mm: f64,
    min_axial_mm: f64,
    max_axial_mm: f64,
) -> ResolvedStockGeometry {
    let (axis_dir_wcs, aabb_wcs) = match axis {
        StockAxis::X => (
            DVec3::X,
            Aabb3 {
                min: DVec3::new(
                    center_wcs.x + min_axial_mm,
                    center_wcs.y - radius_mm,
                    center_wcs.z - radius_mm,
                ),
                max: DVec3::new(
                    center_wcs.x + max_axial_mm,
                    center_wcs.y + radius_mm,
                    center_wcs.z + radius_mm,
                ),
            },
        ),
        StockAxis::Y => (
            DVec3::Y,
            Aabb3 {
                min: DVec3::new(
                    center_wcs.x - radius_mm,
                    center_wcs.y + min_axial_mm,
                    center_wcs.z - radius_mm,
                ),
                max: DVec3::new(
                    center_wcs.x + radius_mm,
                    center_wcs.y + max_axial_mm,
                    center_wcs.z + radius_mm,
                ),
            },
        ),
        StockAxis::Z => (
            DVec3::Z,
            Aabb3 {
                min: DVec3::new(
                    center_wcs.x - radius_mm,
                    center_wcs.y - radius_mm,
                    center_wcs.z + min_axial_mm,
                ),
                max: DVec3::new(
                    center_wcs.x + radius_mm,
                    center_wcs.y + radius_mm,
                    center_wcs.z + max_axial_mm,
                ),
            },
        ),
    };
    ResolvedStockGeometry::Cylinder {
        axis,
        center_wcs,
        axis_dir_wcs,
        radius_mm,
        min_axial_mm,
        max_axial_mm,
        aabb_wcs,
    }
}

fn stock_axis_for_rotary_letter(letter: char) -> StockAxis {
    match letter.to_ascii_uppercase() {
        'B' => StockAxis::Y,
        'C' => StockAxis::Z,
        _ => StockAxis::X,
    }
}

fn synthesize_rotary_config(
    parsed: &ParsedGCodeProgram,
    stock: &ResolvedStockGeometry,
) -> Option<ResolvedRotaryConfig> {
    let axis_letter = parsed
        .detected_rotary_axis
        .or_else(|| parsed.header.rotary_hint.as_ref().map(|r| r.axis_letter))?;

    let axis_kind = match parsed
        .header
        .rotary_hint
        .as_ref()
        .map(|r| r.axis_label)
        .unwrap_or_else(|| match axis_letter {
            'B' => 'Y',
            'C' => 'Z',
            _ => 'X',
        }) {
        'Y' => RotaryAxisKind::YAxis,
        'Z' => RotaryAxisKind::ZAxis,
        _ => RotaryAxisKind::XAxis,
    };

    let center_wcs = match *stock {
        ResolvedStockGeometry::Cylinder { center_wcs, .. } => center_wcs,
        ResolvedStockGeometry::Box { aabb_wcs, .. } => {
            let c = aabb_wcs.center();
            match axis_kind {
                RotaryAxisKind::XAxis => DVec3::new(0.0, c.y, c.z),
                RotaryAxisKind::YAxis => DVec3::new(c.x, 0.0, c.z),
                RotaryAxisKind::ZAxis => DVec3::new(c.x, c.y, 0.0),
            }
        }
    };

    let (u_min, u_max, outer_r) = stock_rotary_envelope(stock, axis_kind, center_wcs);
    let clearance_r = parsed
        .header
        .rotary_hint
        .as_ref()
        .and_then(|r| r.clearance_radius_mm)
        .unwrap_or(outer_r + 10.0)
        .max(outer_r + 2.0);

    Some(ResolvedRotaryConfig {
        mode: RotaryDriveMode::Simultaneous4Axis,
        axis: axis_kind,
        direction: RotaryDirection::RightHandCcw,
        axis_letter,
        center_wcs,
        stock_u_min: u_min,
        stock_u_max: u_max,
        stock_outer_radius_mm: outer_r.max(1.0),
        clearance_radius_mm: clearance_r,
        chuck_end_positive: false,
        chuck_u_min: u_min - 25.0,
        chuck_u_max: u_min,
        chuck_radius_mm: outer_r + 10.0,
        tailstock_tip_u_mm: None,
        unwind_mode: RotaryUnwindMode::ContinuousMultiTurn,
    })
}

#[inline]
fn extend_aabb(dst: &mut Aabb3, src: &Aabb3) {
    if src.is_valid() {
        dst.extend_point(src.min);
        dst.extend_point(src.max);
    }
}

fn stock_rotary_envelope(
    stock: &ResolvedStockGeometry,
    axis: RotaryAxisKind,
    center_wcs: DVec3,
) -> (f64, f64, f64) {
    match *stock {
        ResolvedStockGeometry::Cylinder {
            radius_mm,
            min_axial_mm,
            max_axial_mm,
            ..
        } => (min_axial_mm, max_axial_mm, radius_mm),
        ResolvedStockGeometry::Box { aabb_wcs, .. } => {
            let (u_min, u_max, r1, r2) = match axis {
                RotaryAxisKind::XAxis => (
                    aabb_wcs.min.x - center_wcs.x,
                    aabb_wcs.max.x - center_wcs.x,
                    (aabb_wcs.min.y - center_wcs.y)
                        .abs()
                        .max((aabb_wcs.max.y - center_wcs.y).abs()),
                    (aabb_wcs.min.z - center_wcs.z)
                        .abs()
                        .max((aabb_wcs.max.z - center_wcs.z).abs()),
                ),
                RotaryAxisKind::YAxis => (
                    aabb_wcs.min.y - center_wcs.y,
                    aabb_wcs.max.y - center_wcs.y,
                    (aabb_wcs.min.x - center_wcs.x)
                        .abs()
                        .max((aabb_wcs.max.x - center_wcs.x).abs()),
                    (aabb_wcs.min.z - center_wcs.z)
                        .abs()
                        .max((aabb_wcs.max.z - center_wcs.z).abs()),
                ),
                RotaryAxisKind::ZAxis => (
                    aabb_wcs.min.z - center_wcs.z,
                    aabb_wcs.max.z - center_wcs.z,
                    (aabb_wcs.min.x - center_wcs.x)
                        .abs()
                        .max((aabb_wcs.max.x - center_wcs.x).abs()),
                    (aabb_wcs.min.y - center_wcs.y)
                        .abs()
                        .max((aabb_wcs.max.y - center_wcs.y).abs()),
                ),
            };
            (u_min, u_max, r1.hypot(r2))
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod machine_limit_parity_tests {
    use chip_cam::{
        FacingParams, FixedBoxXyAlign, FixedBoxZAlign, Operation, OperationKind, Setup,
        StockConfig, StrategyParams, WorkOffsetSlot,
    };
    use chip_machines::builtin_generic_machine;
    use chip_math::ParamLength;
    use chip_tools::default_starter_tool_library;

    use super::*;
    use crate::{
        ProjectDocument,
        validation::{
            DiagnosticSeverity, validate_project_with_machine, validate_setup_machine_limits,
        },
    };

    #[test]
    fn oversized_travel_and_overspeed_rpm_report_identical_core_diagnostics_across_validation_and_backplot()
     {
        let mut compact = builtin_generic_machine();
        compact.name = "Compact Travel Mill".to_string();
        compact.travel_mm.x_mm = 120.0;
        compact.travel_mm.y_mm = 120.0;
        compact.travel_mm.z_mm = 80.0;
        compact.spindle.min_rpm = 2_000.0;
        compact.spindle.max_rpm = 12_000.0;
        compact.kinematics.max_cut_feed_xy_mm_min = 2_000.0;
        compact.kinematics.max_cut_feed_z_mm_min = 500.0;

        let starter = default_starter_tool_library();
        let tool = starter.tools[0].clone();

        let mut proj = ProjectDocument::new("Limit Parity");
        proj.tools = vec![tool.clone()];
        let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(180.0),
            depth_y: ParamLength::from_mm(80.0),
            height_z: ParamLength::from_mm(20.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::default(),
        };
        let mut op = Operation::new("op1", "Face", OperationKind::Facing);
        op.tool_id = Some(tool.id.clone());
        op.strategy = Some(StrategyParams::Facing(FacingParams::default()));
        op.feed_overrides.spindle_rpm = Some(18_000.0);
        op.feed_overrides.cutting_feed_mm_min = Some(3_000.0);
        op.feed_overrides.plunge_feed_mm_min = Some(700.0);
        setup.operations.push(op);
        proj.setups = vec![setup];

        let val_report = validate_project_with_machine(&proj, None, None, Some(&compact));
        let val_warnings: Vec<&str> = val_report
            .diagnostics
            .iter()
            .filter(|d| d.severity == DiagnosticSeverity::Warning)
            .map(|d| d.message.as_str())
            .collect();
        let fast_warnings = validate_setup_machine_limits(&proj, &proj.setups[0], &compact, None);

        let gcode = "\
G90 G21 G17
T1 M6
S18000 M3
G0 X-90.0 Y-40.0 Z10.0
G1 Z-2.0 F700
G1 X90.0 Y40.0 F3000
G0 Z10.0
M5
M30
";
        let parsed = parse_gcode(gcode, &ParseOptions::default()).unwrap();
        let resolved_stock = BackplotResolvedStock {
            geometry: ResolvedStockGeometry::axis_aligned_box(Aabb3 {
                min: DVec3::new(-90.0, -40.0, -20.0),
                max: DVec3::new(90.0, 40.0, 0.0),
            }),
            source: BackplotStockSource::ExplicitSpec,
            rotary: None,
            warning: None,
        };
        let bp_warnings = validate_backplot_machine_limits(&parsed, &resolved_stock, &compact);

        let expected_travel = compact
            .check_travel_bounds_mm(&resolved_stock.geometry.aabb_wcs())
            .into_iter()
            .next()
            .unwrap()
            .message;
        let expected_rpm = compact.check_spindle_rpm(18_000.0).unwrap().message;
        let expected_xy = compact.check_feed_rate_mm_min(3_000.0).unwrap().message;
        let expected_z = compact
            .check_plunge_feed_rate_mm_min(700.0)
            .unwrap()
            .message;

        for expected in [&expected_travel, &expected_rpm, &expected_xy, &expected_z] {
            assert!(
                val_warnings.iter().any(|w| w.contains(expected.as_str())),
                "validate_project missing '{expected}' in {val_warnings:?}"
            );
            assert!(
                fast_warnings.iter().any(|w| w.contains(expected.as_str())),
                "validate_setup_machine_limits missing '{expected}' in {fast_warnings:?}"
            );
            assert!(
                bp_warnings.iter().any(|w| w.contains(expected.as_str())),
                "validate_backplot_machine_limits missing '{expected}' in {bp_warnings:?}"
            );
        }
    }

    #[test]
    fn backplot_report_tally_helpers_count_sim_error_fallback_warnings_and_strict_mode() {
        let gcode = "\
G90 G21 G17
T1 M6
S12000 M3
G0 X0 Y0 Z10
G1 Z-2 F300
G1 X20 F1000
G0 Z10
M5
M30
";
        let req = BackplotRequest::new(gcode);
        let mut report = run_gcode_backplot(&req).unwrap();
        // No tool override/header/library -> T1 falls back to 6.0mm flat with 1 fallback warning.
        assert_eq!(report.fallback_warning_count(), 1);
        assert!(report.warning_count() >= 1);
        assert!(report.removed_volume_mm3() > 0.0);
        assert!(report.passed_strict(false));
        assert!(!report.passed_strict(true));

        let baseline_crit = report.critical_error_count();
        assert_eq!(baseline_crit, 0);

        // Injecting `sim_error` MUST increment `critical_error_count()` by exactly +1.
        report.sim_error = Some("simulated engine failure".to_string());
        report.passed = false;
        assert_eq!(report.critical_error_count(), baseline_crit + 1);
        assert!(!report.passed_strict(false));
        assert!(!report.passed_strict(true));

        // Removing `sim_result` reports 0.0 removed volume while preserving `sim_error` tally.
        report.sim_result = None;
        assert!((report.removed_volume_mm3() - 0.0).abs() < 1e-12);
        assert_eq!(report.critical_error_count(), 1);
    }
}
