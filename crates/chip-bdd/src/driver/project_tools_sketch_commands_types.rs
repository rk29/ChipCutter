//! Driver-neutral request, outcome, snapshot, and world-state DTOs for Project Properties,
//! Material Presets, Machine Swap, Tool Library, and 2D Sketch Command Parity (`D7` & `D6`).

use chip_math::DisplayUnit;
use chip_project::ProjectDocument;
use chip_sketch::SketchLayer;
use chip_tools::{ProjectMaterialSelection, Tool};

use crate::steps::params::{ProjectPropertyFault, SketchAuthoringFault, ToolLibraryFault};

/// Immutable snapshot of project-level properties and machine/setup configuration used to verify
/// rejected project property or machine swap requests leave state completely untouched.
#[derive(Debug, Clone, PartialEq)]
pub struct P57ProjectPropsSnapshot {
    pub project_name: String,
    pub display_units: DisplayUnit,
    pub machine_id: Option<String>,
    pub workpiece_material: Option<ProjectMaterialSelection>,
    pub setup_post_profiles: Vec<String>,
    pub tool_ids: Vec<String>,
}

impl P57ProjectPropsSnapshot {
    /// Captures a snapshot from `project`.
    #[must_use]
    pub fn from_project(project: &ProjectDocument) -> Self {
        Self {
            project_name: project.project_name.clone(),
            display_units: project.display_units,
            machine_id: project.machine_id.clone(),
            workpiece_material: project.workpiece_material.clone(),
            setup_post_profiles: project
                .setups
                .iter()
                .map(|s| s.post_profile.clone())
                .collect(),
            tool_ids: project.tools.iter().map(|t| t.id.0.clone()).collect(),
        }
    }
}

/// Observation returned after submitting an invalid single-fault project property or machine swap
/// request.
#[derive(Debug, Clone, PartialEq)]
pub struct P57ProjectPropertyFaultObs {
    pub fault: ProjectPropertyFault,
    pub rejected: bool,
    pub error_message: String,
    pub before: P57ProjectPropsSnapshot,
    pub after: P57ProjectPropsSnapshot,
}

/// Observation returned after submitting an invalid single-fault project tool library request.
#[derive(Debug, Clone, PartialEq)]
pub struct P57ToolLibraryFaultObs {
    pub fault: ToolLibraryFault,
    pub rejected: bool,
    pub error_message: String,
    pub before_tools: Vec<Tool>,
    pub after_tools: Vec<Tool>,
}

/// Observation returned after submitting an invalid single-fault 2D sketch authoring request.
#[derive(Debug, Clone, PartialEq)]
pub struct P57SketchFaultObs {
    pub fault: SketchAuthoringFault,
    pub rejected: bool,
    pub error_message: String,
    pub before_sketches: Vec<SketchLayer>,
    pub after_sketches: Vec<SketchLayer>,
}

/// Cross-driver D7/D6 command request dispatched through [`crate::driver::BddDriver::project_tools_sketch_command_execute`].
#[derive(Debug, Clone)]
pub enum ProjectToolsSketchCommandRequest {
    // D7 — Project Properties, Material Presets, & Machine Swap
    UpdateProjectProperties {
        machine_id: Option<String>,
        sync_setups: bool,
        display_units: Option<DisplayUnit>,
    },
    SwitchWorkpieceMaterialAndApplyPresets {
        material_id: String,
    },
    SwapProjectMachine {
        target_machine_id: String,
        sync_setups: bool,
        prune_unused: bool,
    },
    SubmitInvalidProjectPropertyFault {
        fault: ProjectPropertyFault,
    },

    // D7 — Embedded Project Tool Library & Cutting Presets
    AddProjectFlatEndmill {
        diameter_mm: f64,
    },
    UpdateProjectToolDiameter {
        tool_id: String,
        diameter_mm: f64,
    },
    SyncProjectToolsFromGlobal {
        global_tool: Box<Tool>,
        overwrite_existing: bool,
    },
    ForceRemoveProjectTool {
        tool_id: String,
    },
    PruneUnusedProjectTools,
    UpsertProjectToolPreset {
        tool_id: String,
        preset_id: String,
        material_id: String,
        rpm: f64,
        feed_mm_min: f64,
    },
    SubmitInvalidToolLibraryFault {
        primary_tool_id: String,
        clearing_tool_id: String,
        fault: ToolLibraryFault,
    },

    // D6 — 2D Sketches, Typography, Vector Import, & Transforms
    AddEmptySketch {
        setup_id: String,
        name: String,
    },
    Import2dVectorScaled {
        setup_id: String,
        dxf_bytes: Vec<u8>,
        scale_factor: f64,
    },
    AddCustomFontText {
        sketch_idx: usize,
        font_file_name: String,
        font_bytes: Vec<u8>,
        cap_height_mm: f64,
    },
    MoveSketchCircle {
        sketch_idx: usize,
        entity_idx: usize,
        dx_mm: f64,
        dy_mm: f64,
    },
    RebindSketchPlanarFace {
        sketch_idx: usize,
        target_face_id: u32,
    },
    SetSketchVisibility {
        sketch_idx: usize,
        visible: bool,
    },
    TransformSketchLayer {
        sketch_idx: usize,
        scale_factor: f64,
        shift_x_mm: f64,
    },
    RebuildAllSketches,
    SubmitInvalidSketchFault {
        sketch_idx: usize,
        existing_entity_id: String,
        fault: SketchAuthoringFault,
    },

    // Interactive Undo
    Undo,
}

/// Structured outcome returned by [`crate::driver::BddDriver::project_tools_sketch_command_execute`].
#[derive(Debug, Clone)]
pub enum ProjectToolsSketchCommandOutcome {
    Done,
    ToolAdded {
        tool_id: String,
    },
    SketchAdded {
        sketch_idx: usize,
        sketch_id: String,
    },
    ProjectPropertyFault(Box<P57ProjectPropertyFaultObs>),
    ToolLibraryFault(P57ToolLibraryFaultObs),
    SketchFault(P57SketchFaultObs),
    Undone {
        label: Option<String>,
    },
}

/// Pure-data per-scenario state recorded by Project/Tool and 2D Sketch command parity steps
/// (captured cleanly by [`crate::prefix_cache::PrefixSnapshot`]).
#[derive(Debug, Clone, Default)]
pub struct ProjectToolsSketchCommandsState {
    pub has_pending_undo: bool,
    pub original_machine_id: Option<String>,
    pub target_machine_id: Option<String>,
    pub custom_post_profile_id: Option<String>,
    pub original_pocket_tool_id: Option<String>,
    pub larger_flat_tool_id: Option<String>,
    pub vcarve_clearing_tool_id: Option<String>,
    pub unused_ball_tool_id: Option<String>,
    pub added_tool_id: Option<String>,
    pub upserted_preset_id: Option<String>,
    pub global_tool_override: Option<Tool>,
    pub custom_font_file_name: Option<String>,
    pub custom_font_bytes: Option<Vec<u8>>,
    pub circle_center_before_xy: Option<[f64; 2]>,
    pub two_circles_spacing_before_mm: Option<f64>,
    pub two_circles_centroid_before_xy: Option<[f64; 2]>,
    pub imported_baseline_area_mm2: Option<f64>,
    pub initial_face_id: Option<u32>,
    pub alternate_face_id: Option<u32>,
    pub last_project_property_fault: Option<P57ProjectPropertyFaultObs>,
    pub last_tool_library_fault: Option<P57ToolLibraryFaultObs>,
    pub last_sketch_fault: Option<P57SketchFaultObs>,
}
