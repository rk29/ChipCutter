//! Typed observation DTOs and driver request payloads for Tier 3 high-ROI core and desktop GUI
//! behavioral suites (`chip-cam`, `chip-project`, `chip-tools`, `chip-sketch`, `chip-cad`,
//! `chip-gui`).

use chip_cam::{MachinabilityCheckKind, MachinabilityFix, MachinabilitySeverity};
use chip_project::MachineLibraryDriftReport;
use chip_tools::{CutterKind, Tool, ToolProfileReport};

/// Captured outcome of applying a single 1-click [`MachinabilityFix`] via [`BddDriver`].
#[derive(Debug, Clone)]
pub struct AdvisorFixObservation {
    pub fix_applied: bool,
    pub op_dirty_after: bool,
    pub initial_finding_kinds: Vec<MachinabilityCheckKind>,
    pub post_finding_kinds: Vec<MachinabilityCheckKind>,
    pub initial_severity: MachinabilitySeverity,
    pub post_severity: MachinabilitySeverity,
    pub before_param_value: f64,
    pub after_param_value: f64,
    pub before_flag: bool,
    pub after_flag: bool,
    pub applied_fix: MachinabilityFix,
}

/// Captured outcome of comparing Carbide vs HSS cutting physics on the same cantilevered endmill.
#[derive(Debug, Clone)]
pub struct SubstratePhysicsComparison {
    pub carbide_deflection_um: f64,
    pub hss_deflection_um: f64,
    pub carbide_safety_factor: f64,
    pub hss_safety_factor: f64,
}

/// Captured outcome of pure twist-drill machinability analysis.
#[derive(Debug, Clone)]
pub struct DrillMachinabilityObs {
    pub cutting_power_watts: f64,
    pub mrr_cm3_min: f64,
    pub has_deflection_finding: bool,
    pub has_thin_chip_finding: bool,
}

/// Captured outcome of an extended CAM strategy generation + stock verification run.
#[derive(Debug, Clone)]
pub struct ExtendedStrategyObs {
    pub segment_count: usize,
    pub cutting_segment_count: usize,
    pub arc_segment_count: usize,
    pub rapid_crash_count: usize,
    pub target_gouge_count: usize,
    pub has_cutter_comp: bool,
    pub total_cut_length_mm: f64,
    pub min_z_wcs: f64,
    pub max_z_wcs: f64,
}

/// Captured outcome of feed optimization, rotary direction, stock conversion, or fixture plate checks.
#[derive(Debug, Clone)]
pub struct CamEngineeringObs {
    pub passed_contract: bool,
    pub detail: String,
    pub metric_a: f64,
    pub metric_b: f64,
    pub count_a: usize,
    pub count_b: usize,
}

/// Captured outcome of single-fault project validation on disk or in memory.
#[derive(Debug, Clone)]
pub struct SingleFaultValidationObs {
    pub error_count: usize,
    pub warning_count: usize,
    pub messages: Vec<(bool, String)>,
}

/// Captured outcome of load-time tool & 4th-axis machine library drift detection.
#[derive(Debug, Clone)]
pub struct LibraryDriftObs {
    pub report: MachineLibraryDriftReport,
}

/// Captured outcome of candidate `Tool::validate()` or cutter-kind conversion.
#[derive(Debug, Clone)]
pub struct ToolValidationAndConvertObs {
    pub valid: bool,
    pub error_variant: Option<String>,
    pub error_message: Option<String>,
    pub converted_tool: Option<Tool>,
    pub preserved_diameter_mm: f64,
}

/// Captured outcome of physics-derived material preset or thread-table lookup.
#[derive(Debug, Clone)]
pub struct MaterialAndThreadObs {
    pub rpm: f64,
    pub feed_mm_min: f64,
    pub chipload_mm: f64,
    pub nominal_dia_mm: f64,
    pub pitch_mm: f64,
    pub suggestion_count: usize,
    pub label: String,
}

/// Captured outcome of specialty cutter Fusion 360 import or axial profile caliper probe.
#[derive(Debug, Clone)]
pub struct FusionAndCaliperObs {
    pub imported_ok: bool,
    pub imported_count: usize,
    pub first_kind: Option<CutterKind>,
    pub error_kind: Option<String>,
    pub caliper: Option<ToolProfileReport>,
}

/// Captured outcome of 2D sketch group transform, DXF import, or typography/primitive evaluation.
#[derive(Debug, Clone)]
pub struct SketchExtendedObs {
    pub ok: bool,
    pub error_kind: Option<String>,
    pub before_width_mm: f64,
    pub before_height_mm: f64,
    pub after_width_mm: f64,
    pub after_height_mm: f64,
    pub after_center_xy: [f64; 2],
    pub entity_count: usize,
    pub region_count: usize,
    pub arc_count: usize,
    pub available_layers: Vec<String>,
    pub unit_scale_to_mm: f64,
    pub duplicate_removed_count: usize,
    pub open_chain_count: usize,
}

/// Captured outcome of STEP units, rich B-Rep topology, STL feature recognition, extended CAD
/// measurement, or model transforms.
#[derive(Debug, Clone)]
pub struct CadExtendedObs {
    pub ok: bool,
    pub error_kind: Option<String>,
    pub extent_mm: [f64; 3],
    pub face_count: usize,
    pub planar_face_count: usize,
    pub cylindrical_face_count: usize,
    pub spherical_face_count: usize,
    pub coaxial_group_size: usize,
    pub horizontal_bore_count: usize,
    pub horizontal_bore_diameter_mm: f64,
    pub primary_value_mm: Option<f64>,
    pub summary_mm: String,
    pub summary_in: String,
}

/// Captured outcome of real-widget desktop GUI picking, shortcuts, Escape cascade, or simulation
/// controls (`DriverKind::Gui` only).
#[derive(Debug, Clone)]
pub struct GuiInteractiveObs {
    pub exotic_glyph_violations: usize,
    pub max_layout_drift_px: f32,
    pub state_changed: bool,
    pub active_pick_mode_label: String,
    pub summary: String,
    pub before_count: usize,
    pub after_count: usize,
    pub before_flag: bool,
    pub after_flag: bool,
    pub speed_multiplier: f64,
    pub current_time_sec: f64,
    pub target_time_sec: f64,
}

/// Request selector for Wave 2 core CAM/project/library/CAD/BVH kernel workflows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CamKernelWorkflowRequest {
    Reach(crate::steps::params::ReachAnalysisCase),
    AdvancedCam(crate::steps::params::AdvancedCamGeometryCase),
    StockRaycast(crate::steps::params::StockConversionRaycastCase),
    BoundaryAvoid(crate::steps::params::BoundaryAvoidRoutingCase),
    ProjectCommand(crate::steps::params::ProjectCommandWorkflowCase),
    LibraryKernel(crate::steps::params::LibraryAndKernelCase),
}

/// Request selector for CLI & MCP surface tool/WCS/sketch/workholding/op edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceEditRequest {
    PrimaryCutter(crate::steps::params::SurfaceCutterEditKind),
    UndercutCutter(crate::steps::params::SurfaceUndercutCutterEditKind),
    WcsOrSketch(crate::steps::params::SurfaceWcsOrSketchEditMode),
    WorkholdingOrOp(crate::steps::params::SurfaceWorkholdingOrOpAction),
}

/// Request selector for desktop GUI real-widget workflows (`DriverKind::Gui` only).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuiDesktopWorkflowRequest {
    ExprInput(crate::steps::params::GuiExprInputInteraction),
    PaletteAction(crate::steps::params::GuiPaletteSearchAction),
    ExtendedPick(crate::steps::params::GuiExtendedPickWorkflow),
    ViewportOverlay(crate::steps::params::GuiViewportOverlayWorkflow),
    DesktopPanel(crate::steps::params::GuiDesktopPanelInteraction),
    FocusItem(crate::steps::params::GuiFocusTargetKind),
}
