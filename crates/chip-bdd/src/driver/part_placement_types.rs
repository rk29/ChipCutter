//! Driver-neutral request & observation DTOs for Phase 46 (`p46-m5` BDD promotion).

use std::path::PathBuf;

use crate::builders::gui_harness::ModalStabilityReport;

/// Spatial arrangement mode for [`P46ArrangeReq`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum P46ArrangeMode {
    LinearX,
    LinearY,
    GridXY { max_row_width_mm: f64 },
}

/// Z-grounding mode for [`P46ArrangeReq`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum P46ZGroundMode {
    Zero,
    StockBottom,
    CustomZ(f64),
}

/// Alignment plane/axis for [`P46AlignReq`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum P46AlignMode {
    Bottoms,
    Tops,
    CenterX,
    CenterY,
}

/// Posed 3D bounds summary for one part in a Setup.
#[derive(Debug, Clone, PartialEq)]
pub struct P46PartBounds {
    pub part_key: String,
    pub model_id: String,
    pub min_mm: [f64; 3],
    pub max_mm: [f64; 3],
    pub translate_mm: [f64; 3],
    pub rotate_deg: [f64; 3],
}

/// Request to arrange Setup parts.
#[derive(Debug, Clone, PartialEq)]
pub struct P46ArrangeReq {
    pub setup_id: String,
    pub mode: P46ArrangeMode,
    pub gap_mm: f64,
    pub ground_z: P46ZGroundMode,
    pub part_selectors: Vec<String>,
}

/// Report from arranging Setup parts.
#[derive(Debug, Clone, PartialEq)]
pub struct P46ArrangeReport {
    pub row_count: usize,
    pub stock_bottom_z: f64,
    pub parts: Vec<P46PartBounds>,
}

/// Request to align Setup parts.
#[derive(Debug, Clone, PartialEq)]
pub struct P46AlignReq {
    pub setup_id: String,
    pub mode: P46AlignMode,
    pub reference: Option<String>,
    pub part_selectors: Vec<String>,
}

/// Report from aligning Setup parts.
#[derive(Debug, Clone, PartialEq)]
pub struct P46AlignReport {
    pub parts: Vec<P46PartBounds>,
}

/// Request to update a single Setup part pose (axis-angle, flat-face, Z-leveling).
#[derive(Debug, Clone, PartialEq)]
pub struct P46PoseReq {
    pub setup_id: String,
    pub part_selector: String,
    pub rot_axis: Option<[f64; 3]>,
    pub rot_angle_deg: Option<f64>,
    pub lay_flat_face: Option<u32>,
    pub drop_z0: bool,
}

/// Report from updating a Setup part pose.
#[derive(Debug, Clone, PartialEq)]
pub struct P46PoseReport {
    pub part: P46PartBounds,
    pub other_setup_poses: Vec<([f64; 3], [f64; 3])>,
}

/// Request to transform an existing SketchLayer as a 2D group.
#[derive(Debug, Clone, PartialEq)]
pub struct P46SketchTransformReq {
    pub sketch_id: String,
    pub scale_xy: (f64, f64),
    pub fit_width_mm: Option<f64>,
    pub fit_height_mm: Option<f64>,
    pub rotation_deg: f64,
    pub translate_mm: (f64, f64),
    pub center_at_origin: bool,
    pub anchor_origin: bool,
}

/// Report from transforming or importing a 2D SketchLayer.
#[derive(Debug, Clone, PartialEq)]
pub struct P46SketchTransformReport {
    pub sketch_id: String,
    pub bbox_min_mm: [f64; 2],
    pub bbox_max_mm: [f64; 2],
    pub entity_count: usize,
    pub region_count: usize,
    pub entity_centers: Vec<[f64; 2]>,
    pub circle_radii: Vec<f64>,
}

/// Request to import a 2D DXF/SVG drawing with group transform parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct P46Import2dTransformReq {
    pub file_path: PathBuf,
    pub setup_id: String,
    pub scale: Option<f64>,
    pub fit_width_mm: Option<f64>,
    pub fit_height_mm: Option<f64>,
    pub center_at_origin: bool,
    pub rotation_deg: f64,
}

/// Unified core request dispatched through [`crate::driver::BddDriver::part_placement_execute`].
#[derive(Debug, Clone)]
pub enum PartPlacementRequest {
    ArrangeParts(P46ArrangeReq),
    AlignParts(P46AlignReq),
    SetPartPose(P46PoseReq),
    InspectSetupParts { setup_id: String },
    TransformSketch(P46SketchTransformReq),
    Import2dTransformed(P46Import2dTransformReq),
    InspectSketch { sketch_id: String },
}

/// Unified core outcome returned by [`crate::driver::BddDriver::part_placement_execute`].
#[derive(Debug, Clone)]
pub enum PartPlacementOutcome {
    Arrange(P46ArrangeReport),
    Align(P46AlignReport),
    Pose(P46PoseReport),
    SetupParts(Vec<P46PartBounds>),
    Sketch(P46SketchTransformReport),
}

/// Workspace seed kind for `@gui` Phase 46 scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum P46GuiSeedKind {
    SingleModelSetup { activate_gizmo: bool },
    MultiModelSetup,
    Pure2dSketchWithOp,
}

/// GUI-only request dispatched through [`crate::driver::BddDriver::part_placement_gui_execute`].
#[derive(Debug, Clone)]
pub enum PartPlacementGuiRequest {
    /// Seed the open desktop workspace with a project + CAD assets via `open_project_headless`.
    SeedWorkspace(P46GuiSeedKind),
    /// Activate 3D gizmo via `G` (Translate) in the desktop workspace.
    GizmoActivateTranslate,
    /// Switch active 3D gizmo to `R` (Rotate) in the desktop workspace.
    GizmoSwitchToRotate,
    /// Press `Escape` in the desktop workspace to dismiss the active 3D gizmo.
    GizmoDismissWithEscape,
    /// Drag a single axial or planar handle via real viewport pointer events with snapping enabled.
    GizmoDragSingleHandle {
        handle: crate::steps::params::GizmoDragHandleParam,
        snap_step_mm: f64,
    },
    /// Click `Center at Origin` in the rendered Sketch Inspector group transform card.
    SketchInspectorCenterAtOrigin,
    /// Switch gizmo pivot across `PartCenter`, `BottomCenter`, `WcsOrigin` via Setup Inspector
    /// Pivot ComboBox clicks.
    GizmoSwitchPivotModes,
    /// Click `2D Grid` and `Arrange Parts in XY` in the rendered Setup Inspector `PartPlacementsCard`.
    InspectorArrangeGrid,
    /// Capture offscreen wgpu 3D viewport snapshots in BOTH Translate (axial + planar + HUD) and
    /// Rotate (rotation rings) modes and audit Setup Inspector toolbar clipping.
    GizmoViewportCapture,
    /// Open rendered Vector Import modal on `vector_path`, drive Scale + Center at (0,0), inspect
    /// rendered `Group Bounds:` text, and commit the sketch.
    VectorImportPreview {
        vector_path: PathBuf,
        uniform_scale: f64,
        center_at_origin: bool,
    },
    /// Expand `Layer / Group Transform` in rendered Sketch Inspector, drive Scale/dX/dY/Rotate UI
    /// inputs, click `Apply` and `Center at Origin`, and verify undo/redo.
    SketchInspectorGroupTransform {
        scale: f64,
        dx_mm: f64,
        dy_mm: f64,
        rotation_deg: f64,
    },
    /// Audit 10-frame layout stability and ASCII glyph hygiene across Vector Import modal and
    /// expanded `Layer / Group Transform` Sketch Inspector card.
    InspectUiStability { vector_path: PathBuf },
    /// Invoke single-step undo on the active GUI app.
    Undo,
}

/// GUI-only outcome returned by [`crate::driver::BddDriver::part_placement_gui_execute`].
#[derive(Debug, Clone)]
pub enum PartPlacementGuiOutcome {
    Seeded,
    GizmoModeState {
        enabled: bool,
        is_translate: bool,
        is_rotate: bool,
    },
    GizmoSingleDrag {
        handle: crate::steps::params::GizmoDragHandleParam,
        pre_drag_translate: [f64; 3],
        post_drag_translate: [f64; 3],
    },
    SketchCenteredAtOrigin {
        bbox_center: [f64; 2],
        layer_bounds_rendered: bool,
    },
    #[cfg(test)]
    GizmoDragSnappedHandles {
        pre_drag_translate: [f64; 3],
        post_axial_translate: [f64; 3],
        post_planar_xz_translate: [f64; 3],
        post_planar_yz_translate: [f64; 3],
        axial_undo_restored: bool,
        planar_xz_undo_restored: bool,
    },
    GizmoPivotSwitched {
        pivot_part_center: [f64; 3],
        pivot_bottom_center: [f64; 3],
        pivot_wcs_origin: [f64; 3],
    },
    InspectorGridArranged {
        grid_part_bounds: Vec<P46PartBounds>,
        grid_row_count: usize,
    },
    GizmoViewportCapture {
        png_len: usize,
        width: u32,
        height: u32,
        non_bg_pixels: usize,
        unique_colors: usize,
        delta_vs_baseline_pixels: usize,
        rotate_delta_vs_baseline_pixels: usize,
        rotate_vs_translate_delta_pixels: usize,
        occluded_center_gizmo_pixels: usize,
        inspector_gizmo_controls_unclipped: bool,
        hud_readout_present: bool,
        hud_rendered_texts_matched: bool,
    },
    VectorImportPreview {
        base_dims_mm: (f64, f64),
        scaled_dims_mm: (f64, f64),
        centered_bbox_center: [f64; 2],
        preview_group_bounds_rendered: bool,
        committed_sketch_count: usize,
        committed_bbox_dims_mm: (f64, f64),
        committed_bbox_center: [f64; 2],
    },
    SketchInspectorGroupTransform {
        pre_bbox_min: [f64; 2],
        pre_bbox_max: [f64; 2],
        post_bbox_min: [f64; 2],
        post_bbox_max: [f64; 2],
        dependent_op_dirty: bool,
        layer_bounds_rendered: bool,
        center_origin_verified: bool,
        redo_restored_post_bbox: bool,
    },
    UiStability {
        import_modal_stability: ModalStabilityReport,
        sketch_inspector_texts: Vec<String>,
        exotic_glyph_violations: Vec<String>,
    },
    UndoRestored {
        part_translate: Option<[f64; 3]>,
        sketch_bbox_min: Option<[f64; 2]>,
        sketch_bbox_max: Option<[f64; 2]>,
    },
}

/// Scenario-scoped Phase 46 observation state stored on [`crate::world::BddWorld`].
#[derive(Debug, Clone, Default)]
pub struct PartPlacementState {
    pub arrange_gap_mm: f64,
    pub linear_report: Option<P46ArrangeReport>,
    pub linear_y_report: Option<P46ArrangeReport>,
    pub grid_report: Option<P46ArrangeReport>,
    pub align_pre_parts: Vec<P46PartBounds>,
    pub align_bottom_report: Option<P46AlignReport>,
    pub align_top_report: Option<P46AlignReport>,
    pub align_center_report: Option<P46AlignReport>,
    pub pose_report: Option<P46PoseReport>,
    pub pose_pre_bounds: Option<P46PartBounds>,
    pub pose_rot_angle_deg: f64,
    pub setup2_initial_poses: Vec<([f64; 3], [f64; 3])>,
    pub pre_error_parts: Vec<P46PartBounds>,
    pub error_msg: Option<String>,
    pub temp_dir_paths: Vec<PathBuf>,

    pub sketch_pre_report: Option<P46SketchTransformReport>,
    pub sketch_fit_width_report: Option<P46SketchTransformReport>,
    pub sketch_post_report: Option<P46SketchTransformReport>,
    pub sketch_scale_factor: f64,
    pub sketch_fit_width_mm: f64,
    pub sketch_fit_height_mm: f64,
    pub sketch_aspect_ratio_pre: f64,
    pub sketch_dx_mm: f64,
    pub sketch_dy_mm: f64,
    pub sketch_rot_deg: f64,
    pub vector_file_path: Option<PathBuf>,
    pub sketch_error_msg: Option<String>,

    pub gui_gizmo_mode_outcome: Option<PartPlacementGuiOutcome>,
    pub gui_drag_outcome: Option<PartPlacementGuiOutcome>,
    pub gui_drag_snap_step: f64,
    pub gui_undo_outcome: Option<PartPlacementGuiOutcome>,
    pub gui_pivot_outcome: Option<PartPlacementGuiOutcome>,
    pub gui_grid_outcome: Option<PartPlacementGuiOutcome>,
    pub gui_viewport_capture: Option<PartPlacementGuiOutcome>,
    pub gui_import_preview: Option<PartPlacementGuiOutcome>,
    pub gui_import_scale: f64,
    pub gui_sketch_center: Option<PartPlacementGuiOutcome>,
    pub gui_sketch_transform: Option<PartPlacementGuiOutcome>,
    pub gui_sketch_scale: f64,
    pub gui_stability: Option<PartPlacementGuiOutcome>,
}

impl Drop for PartPlacementState {
    fn drop(&mut self) {
        for dir in self.temp_dir_paths.drain(..) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}
