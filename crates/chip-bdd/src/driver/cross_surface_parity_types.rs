//! Driver-neutral request, observation, metrology, and scenario-state DTOs for Phase 50 (`p50-m6`).

use chip_cam::{Operation, PocketStrategyKind, StrategyParams};
use chip_gui::SimToolMesh;
use chip_math::{Aabb3, DVec3};
use chip_post::PostProfile;
use chip_tools::{ProfileStation, ProfileZone, Tool, ToolAssemblyEnvelope};

use crate::{
    builders::gui_harness::ModalStabilityReport,
    driver::BackplotRunObservation,
    steps::params::{
        DefaultCutterKind, InvalidCamParamKind, SpecialtyCutterKind, StepoverStrategyKind,
    },
};

/// Result of importing a second part model into a multi-model project whose active setup has
/// explicit part placements.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct P50SecondPartImportObs {
    pub second_model_id: String,
    pub effective_included: Option<bool>,
    pub placement_list_included: Option<bool>,
}

/// Result of submitting an invalid single-fault parameter value through a [`crate::driver::BddDriver`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct P50ParamRejectOutcome {
    pub kind: InvalidCamParamKind,
    pub rejected: bool,
    pub error_message: String,
}

/// Observation of querying all built-in sample catalog slugs and legacy aliases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct P50SampleCatalogObs {
    pub gallery_count: usize,
    pub canonical_slug_count: usize,
    pub unique_canonical_slugs: usize,
    pub aliases_checked: usize,
    pub all_aliases_resolved: bool,
    pub drift_errors: Vec<String>,
}

/// Observation of duplicating a 1-2-3 setup block fixture in a setup.
#[derive(Debug, Clone, PartialEq)]
pub struct P50Block123DupObs {
    pub block123_count: usize,
    pub original_offset_x_mm: f64,
    pub duplicate_offset_x_mm: f64,
    pub delta_x_mm: f64,
}

/// Unified cross-driver request dispatched through [`crate::driver::BddDriver::cross_surface_parity_execute`].
#[derive(Debug, Clone)]
pub enum CrossSurfaceParityRequest {
    ImportSecondPartModel {
        file_name: String,
        step_bytes: Vec<u8>,
    },
    AddDefaultCutter {
        cutter: DefaultCutterKind,
        diameter_mm: f64,
    },
    SetOperationStepover {
        setup_idx: usize,
        op_idx: usize,
        strategy: StepoverStrategyKind,
        stepover_mm: f64,
    },
    SubmitInvalidParam {
        kind: InvalidCamParamKind,
    },
    QuerySampleCatalogSlugs,
    DuplicateBlock123Fixture {
        setup_idx: usize,
        fixture_idx: usize,
    },
    AddOutOfRangePlateClamp {
        setup_idx: usize,
        fixture_idx: usize,
        strap_length_mm: f64,
        nose_overhang_mm: f64,
    },
}

/// Unified cross-driver outcome returned by [`crate::driver::BddDriver::cross_surface_parity_execute`].
#[derive(Debug, Clone)]
pub enum CrossSurfaceParityOutcome {
    SecondPartImported(P50SecondPartImportObs),
    DefaultCutterAdded(Tool),
    OperationStepoverUpdated { effective_stepover_mm: f64 },
    InvalidParamRejected(P50ParamRejectOutcome),
    SampleCatalogQueried(P50SampleCatalogObs),
    Block123Duplicated(P50Block123DupObs),
    OutOfRangePlateClampAdded { clamp_count: usize },
}

/// `@gui`-only request dispatched through [`crate::driver::BddDriver::cross_surface_parity_gui_execute`].
#[derive(Debug, Clone)]
pub enum CrossSurfaceParityGuiRequest {
    EditToolStickoutInToolLibrary { stickout_mm: f64 },
    SetupMirroredMultiPartWorkspace { offset_x_mm: f64 },
    MirrorPatternedPartInSetupInspector,
    SetupRotarySquareBarWorkspace { bar_width_mm: f64 },
    InspectRotaryHeightsTab,
}

/// Observation of editing tool stickout in the Tool Library dialog and inspecting both the 3D
/// cutter assembly mesh and 2D cutter+holder schematic.
#[derive(Debug, Clone)]
pub struct P50ToolHolderVisualObs {
    pub stability: ModalStabilityReport,
    pub selected_tool: Option<Tool>,
    pub mesh_vertex_count: usize,
    pub mesh_triangle_count: usize,
    pub max_3d_holder_mesh_dev_mm: f64,
    pub schematic_station_count: usize,
    pub schematic_holder_station_count: usize,
    pub max_2d_holder_schematic_dev_mm: f64,
    pub observed_schematic_stickout_z_mm: Option<f64>,
}

/// Observation of mirroring a patterned part instance across X in the Setup Inspector and comparing
/// the 3D transform gizmo pivot and viewport picker bounds against canonical `posed_aabb_for_own_body`.
#[derive(Debug, Clone)]
pub struct P50MirroredPartObs {
    pub mirror_x_active: bool,
    pub gizmo_pivot_world: Option<DVec3>,
    pub canonical_posed_aabb: Aabb3,
    pub picker_bounds_aabb: Aabb3,
}

/// Observation of inspecting the Heights tab on a 4th-axis rotary operation over square box stock.
#[derive(Debug, Clone)]
pub struct P50RotaryHeightsObs {
    pub frames_checked: usize,
    pub max_width_drift_px: f32,
    pub max_height_drift_px: f32,
    pub exotic_glyph_violations: Vec<String>,
    pub displayed_r_max_mm: Option<f64>,
    pub rendered_texts: Vec<String>,
}

/// `@gui`-only outcome returned by [`crate::driver::BddDriver::cross_surface_parity_gui_execute`].
#[derive(Debug, Clone)]
pub enum CrossSurfaceParityGuiOutcome {
    ToolStickoutParity(Box<P50ToolHolderVisualObs>),
    WorkspacePrepared,
    MirroredPartBounds(P50MirroredPartObs),
    RotaryHeightsReadout(P50RotaryHeightsObs),
}

/// Pure-data scenario-scoped Phase 50 state stored on [`crate::world::BddWorld`].
#[derive(Debug, Clone, Default)]
pub struct CrossSurfaceParityState {
    pub holder_wall_height_above_stickout_mm: Option<f64>,
    pub holder_stickout_mm: Option<f64>,
    pub indexed_extra_height_mm: Option<f64>,
    pub specialty_cutter: Option<SpecialtyCutterKind>,
    pub inch_post_profile: Option<PostProfile>,
    pub expected_safe_clearance_z_mm: Option<f64>,
    pub expected_safe_retract_z_mm: Option<f64>,
    pub expected_datum_pin_name: Option<String>,
    pub posted_backplot_obs: Option<BackplotRunObservation>,
    pub second_part_import: Option<P50SecondPartImportObs>,
    pub added_default_tool: Option<Tool>,
    pub stepover_strategy: Option<StepoverStrategyKind>,
    pub observed_stepover_mm: Option<f64>,
    pub invalid_param_reject: Option<P50ParamRejectOutcome>,
    pub sample_catalog_obs: Option<P50SampleCatalogObs>,
    pub block123_dup_obs: Option<P50Block123DupObs>,
    pub gui_tool_holder_parity: Option<P50ToolHolderVisualObs>,
    pub gui_mirrored_part: Option<P50MirroredPartObs>,
    pub gui_rotary_heights: Option<P50RotaryHeightsObs>,
    pub gui_rotary_bar_width_mm: Option<f64>,
}

/// Extracts the effective primary stepover (`mm`) from any of the 7 Phase 50 stepover strategies.
#[must_use]
pub fn extract_effective_stepover_mm(op: &Operation) -> Option<f64> {
    let strat = op.strategy.as_ref()?;
    match strat {
        StrategyParams::Pocket2D(p) => match &p.strategy {
            PocketStrategyKind::Adaptive(adp) => Some(adp.optimal_load.value_mm),
            _ => Some(p.stepover.value_mm),
        },
        StrategyParams::Contour2D(p) => Some(p.roughing_stepover.value_mm),
        StrategyParams::Pencil3D(p) => Some(p.offset_stepover.value_mm),
        StrategyParams::Rotary2Linear(p) => Some(p.stepover.value_mm),
        StrategyParams::Rotary4AxisSim(p) => Some(p.stepover.value_mm),
        StrategyParams::SlotUndercut(p) => Some(p.radial_stepover.value_mm),
        StrategyParams::Dovetail(p) => Some(p.radial_stepover.value_mm),
        _ => None,
    }
}

/// Evaluates the maximum radial deviation (`mm`) across the FULL revolved 3D cutter+holder mesh
/// (cutting flutes, neck, exposed shank, collet nut step at `stickout_length_mm`, tapered cone,
/// and upper holder body) against [`ToolAssemblyEnvelope::from_tool`].
#[must_use]
pub fn measure_3d_holder_mesh_max_deviation_mm(tool: &Tool, mesh: &SimToolMesh) -> f64 {
    if mesh.vertices.is_empty() || mesh.indices.is_empty() {
        return f64::INFINITY;
    }
    let asm = ToolAssemblyEnvelope::from_tool(tool);
    let stations = asm.revolved_assembly_profile(24);
    if stations.len() < 4 {
        return f64::INFINITY;
    }

    let mut max_err = 0.0_f64;
    let mut checked_holder_verts = 0usize;
    let stickout = asm.holder.stickout_length_mm;

    for v in &mesh.vertices {
        let [x, y, z] = [
            f64::from(v.pos_mm[0]),
            f64::from(v.pos_mm[1]),
            f64::from(v.pos_mm[2]),
        ];
        if !x.is_finite() || !y.is_finite() || !z.is_finite() {
            return f64::INFINITY;
        }
        let r = x.hypot(y);
        if r <= 1e-4 {
            continue;
        }
        // Compute minimum distance from `(r, z)` to any canonical station segment `(r0, z0)-(r1, z1)`.
        let mut best_dist = f64::INFINITY;
        for win in stations.windows(2) {
            let (a, b) = (win[0], win[1]);
            let dr = b.r_mm - a.r_mm;
            let dz = b.z_mm - a.z_mm;
            let len2 = dr * dr + dz * dz;
            let t = if len2 > 1e-12 {
                (((r - a.r_mm) * dr + (z - a.z_mm) * dz) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let pr = a.r_mm + t * dr;
            let pz = a.z_mm + t * dz;
            best_dist = best_dist.min((r - pr).hypot(z - pz));
        }
        max_err = max_err.max(best_dist);
        if z >= stickout - 1e-3 && r >= asm.holder.nut_radius_mm - 0.1 {
            checked_holder_verts += 1;
        }
    }

    if checked_holder_verts == 0 {
        f64::INFINITY
    } else {
        max_err
    }
}

/// Evaluates 2D schematic holder silhouette parity against [`ToolAssemblyEnvelope::from_tool`],
/// returning `(max_radial_deviation_mm, observed_holder_start_z_mm, holder_station_count)`.
#[must_use]
pub fn measure_2d_holder_schematic_parity_mm(
    tool: &Tool,
    stations: &[ProfileStation],
) -> (f64, Option<f64>, usize) {
    if stations.len() < 4 {
        return (f64::INFINITY, None, 0);
    }
    let holder_stations: Vec<&ProfileStation> = stations
        .iter()
        .filter(|s| s.zone == ProfileZone::Holder)
        .collect();
    if holder_stations.is_empty() {
        return (f64::INFINITY, None, 0);
    }
    let min_holder_z = holder_stations
        .iter()
        .map(|s| s.z_mm)
        .fold(f64::INFINITY, f64::min);
    let dev =
        crate::driver::tapered_cutters_types::measure_2d_schematic_max_deviation_mm(tool, stations);
    (dev, Some(min_holder_z), holder_stations.len())
}
