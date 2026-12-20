//! Typed driver request and outcome DTOs for
//! `behavior/automation/mcp_executor_edge_coverage.feature`.
//!
//! Kept in a dedicated module so `crates/chip-bdd/src/driver/mod.rs` remains compact.

use std::collections::BTreeSet;

use chip_project::ProjectDocument;

use crate::steps::params::{McpBackplotStockKind, McpFixtureCatalogKind, McpWorkholdingWizardKind};

/// Request payload dispatched through `BddDriver::mcp_execute_edge_workflow`.
#[derive(Debug)]
pub enum McpEdgeWorkflowRequest<'a> {
    ConfigureRotaryAndCylinderStock {
        project: &'a ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
    },
    ConfigureWcsDatums {
        project: &'a ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
    },
    ConfigureRigidPoses {
        project: &'a ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
    },
    RejectInvalidRotaryAxis {
        project: &'a ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
    },
    PlaceFixtureCatalog {
        project: &'a ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        fixture_kind: McpFixtureCatalogKind,
    },
    RejectInvalidFixture {
        project: &'a ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
    },
    RunWorkholdingWizard {
        project: &'a ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        wizard_kind: McpWorkholdingWizardKind,
    },
    RejectUnknownWizard {
        project: &'a ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
    },
    AuthorSketchPrimitives {
        project: &'a ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
    },
    MoveSketchCircle {
        project: &'a ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
    },
    ToggleSketchCircleConstruction {
        project: &'a ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
    },
    ExtractSketchFeatures {
        project: &'a ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
    },
    RemoveSketchCircle {
        project: &'a ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
    },
    RemoveParametricSketch {
        project: &'a ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
    },
    AddSpecialtyCutters {
        project: &'a ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
    },
    EditProjectCutterAndPreset {
        project: &'a ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
    },
    SeedCustomMachineProfile,
    SeedExportedMachineProfile,
    CloneCustomMachineProfile,
    EditCustomMachineProfile,
    ExportCustomMachineProfile,
    DeleteCustomMachineProfile,
    ImportCustomMachineProfile,
    SeedCustomPostProfile,
    SeedExportedPostProfile,
    CloneCustomPostProfile,
    EditCustomPostProfile,
    ExportCustomPostProfile,
    DeleteCustomPostProfile,
    ImportCustomPostProfile,
    RejectBuiltinMachineEdit,
    RejectBuiltinPostEdit,
    VerifyBackplotStockKind {
        project: &'a ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        stock_kind: McpBackplotStockKind,
    },
    RejectInvalidBackplotInput {
        project: &'a ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
    },
    SimRayProbesAndSmoothPreview {
        project: &'a ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
    },
    SimHoldingTabVerification {
        project: &'a ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
    },
    SimExportMachinedStockStl {
        project: &'a ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
    },
}

/// Captured verification result returned from `BddDriver::mcp_execute_edge_workflow`.
#[derive(Debug, Clone)]
pub enum McpEdgeWorkflowOutcome {
    RotaryStockWcsPoses(McpRotarySetupPoseCapture),
    FixturePlaced(McpFixtureCatalogEntry),
    WizardRan(McpWizardOutcomeEntry),
    ParametricSketches(McpSketchAuthoringCapture),
    ToolsMachinesPosts(McpProfilesLifecycleCapture),
    BackplotVerified(McpBackplotStockCapture),
    ExtendedSimProbes(McpExtendedSimProbesCapture),
    RejectionObserved { rejected: bool, detail: String },
    Seeded,
}

/// Outcome of rotary setup, stock modes, WCS datums, and part poses.
#[derive(Debug, Clone, Default)]
pub struct McpRotarySetupPoseCapture {
    pub rotary_enabled: bool,
    pub rotary_axis_updated: bool,
    pub cylinder_stock_reported: bool,
    pub wcs_modes_applied: usize,
    pub model_pose_applied: bool,
    pub part_pose_applied: bool,
    pub invalid_rotary_axis_rejected: bool,
}

/// Outcome of placing a single catalog fixture kind.
#[derive(Debug, Clone)]
pub struct McpFixtureCatalogEntry {
    pub kind: McpFixtureCatalogKind,
    pub fixture_id: String,
    pub triangle_count: usize,
    pub has_telemetry_or_plate_fields: bool,
    pub listed_in_workholding_list: bool,
    pub invalid_input_rejected: bool,
}

/// Outcome of running one workholding wizard.
#[derive(Debug, Clone)]
pub struct McpWizardOutcomeEntry {
    pub wizard: McpWorkholdingWizardKind,
    pub setup_count_after: usize,
    pub created_setup_id: Option<String>,
    pub pin_or_pocket_verified: bool,
    pub exported_stl_files_exist: bool,
    pub invalid_wizard_rejected: bool,
}

/// Outcome of parametric sketch entity authoring & edits.
#[derive(Debug, Clone, Default)]
pub struct McpSketchAuthoringCapture {
    pub authored_entity_kinds: BTreeSet<String>,
    pub inspected_entity_count: usize,
    pub moved_entity_count: usize,
    pub construction_toggled: bool,
    pub region_count_after_rebuild: usize,
    pub extracted_feature_count: usize,
    pub entity_removed: bool,
    pub sketch_removed: bool,
}

/// Outcome of specialty tools, custom machines, and custom post profiles.
#[derive(Debug, Clone, Default)]
pub struct McpProfilesLifecycleCapture {
    pub added_cutter_kinds: BTreeSet<String>,
    pub global_tool_added_and_inspected: bool,
    pub tool_edited_duplicated_and_preset_added: bool,
    pub referenced_tool_removal_rejected: bool,
    pub machine_clone_edit_export_import_ok: bool,
    pub machine_listed: bool,
    pub machine_absent: bool,
    pub machine_updated: bool,
    pub machine_exported_exists: bool,
    pub builtin_machine_edit_rejected: bool,
    pub post_clone_edit_export_import_ok: bool,
    pub post_listed: bool,
    pub post_absent: bool,
    pub post_updated: bool,
    pub post_exported_exists: bool,
    pub builtin_post_edit_rejected: bool,
}

/// Outcome of verifying one external G-code backplot stock mode.
#[derive(Debug, Clone)]
pub struct McpBackplotStockCapture {
    pub stock_kind: McpBackplotStockKind,
    pub passed: bool,
    pub resolved_stock_kind: String,
    pub resolved_tool_count: usize,
    pub exported_stl_triangles: usize,
    pub exported_stl_exists: bool,
    pub report_file_exists: bool,
    pub invalid_input_rejected: bool,
}

/// Outcome of extended stock simulation probes, smooth preview, tabs, and STL export.
#[derive(Debug, Clone, Default)]
pub struct McpExtendedSimProbesCapture {
    pub tridexel_ray_probe_non_empty: bool,
    pub heightmap_ray_probe_non_empty: bool,
    pub smooth_preview_reported: bool,
    pub verified_tab_count: usize,
    pub tabs_passed: bool,
    pub from_part_solid_passed: bool,
    pub exported_stl_triangles: usize,
    pub exported_stl_exists: bool,
    pub report_file_exists: bool,
    pub rotary_u_zone_count: usize,
}
