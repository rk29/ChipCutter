//! Desktop Operation, Setup, and Sketch Inspector plus Tool Library, Machine Manager,
//! Post-Processor, Settings, Project Properties, Workholding Wizards, and Mesh/Vector Import
//! modal BDD steps (`behavior/gui/inspectors_and_modals.feature`, cleaned up under Phase 45
//! `H1`/`H2`).

use std::sync::atomic::{AtomicU64, Ordering};

use chip_cam::{
    FixtureBody, FixturePlatePreset, HeightReference, Operation, OperationKind, OperationStatus,
    RotaryAxisKind, RotaryConfig, RotaryDriveMode, SetupModelTransform, SetupPartPlacement,
    SharedAvoidRegion, StockConfig, StrategyParams, TabPlacementMode,
};
use chip_fixtures::sample_sculpted_dome_stl_bytes;
use chip_gui::{
    WorkspacePane,
    app::ChipCutterApp,
    panels::{InspectorFocus, OperationTab, SetupTab, settings::SettingsSection},
};
use chip_machines::builtin_machine_definitions;
use chip_math::ParamLength;
use chip_project::ProjectDocument;
use chip_tools::{
    CutterGeometry, ProjectMaterialSelection, Tool, ToolId, default_starter_tool_library,
};

mod machine_post_modals;
mod settings_and_wizards_modals;
mod sketch_authoring_modal;
mod tool_library_modal;

use machine_post_modals::*;
#[cfg(test)]
pub use machine_post_modals::{
    verify_machine_manager_modal, verify_machine_post_modals_capture, verify_post_profile_modal,
};
use settings_and_wizards_modals::*;
#[cfg(test)]
pub use settings_and_wizards_modals::{
    verify_import_dialog_corrupt, verify_import_dialog_valid, verify_project_properties_modal_only,
    verify_settings_and_props_capture, verify_settings_modal_only,
    verify_single_workholding_wizard, verify_wizards_and_imports_capture,
};
use sketch_authoring_modal::*;
#[cfg(test)]
pub use sketch_authoring_modal::{
    verify_sketch_authoring_capture, verify_sketch_construction_toggled,
    verify_sketch_entity_renamed, verify_sketch_snapped_authoring,
};
use tool_library_modal::*;
#[cfg(test)]
pub use tool_library_modal::{
    verify_tool_library_clone_delete, verify_tool_library_create_edit_preset,
    verify_tool_library_embed_undo, verify_tool_library_fusion_and_embed,
    verify_tool_library_modal_capture,
};

use crate::{
    builders::gui_harness::{
        ModalStabilityReport, assert_no_exotic_glyphs, click_primary, find_text_rect,
        pump_panel_and_assert_ascii_glyphs, pump_ui_frame,
    },
    registry::{StepError, StepRegistry},
    steps::{cam_3d::MachinabilityAdvisorState, params::SetupInspectorTabParam},
    world::BddWorld,
};

pub(super) static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Number of consecutive headless frames pumped for every modal layout-stability audit.
pub const MODAL_STABILITY_FRAMES: usize = 10;

/// Canonical `egui::Id::unique(...)` modal window IDs audited for 10-frame layout stability.
pub(super) const WIN_TOOL_LIBRARY: &str = "chipcutter_tool_library_modal";
pub(super) const WIN_MACHINE_MANAGER: &str = "chipcutter_machine_manager_modal";
pub(super) const WIN_POST_PROFILE_INSPECTOR: &str = "chipcutter_post_profile_inspector_modal";
pub(super) const WIN_SETTINGS: &str = "chipcutter_application_settings_modal";
pub(super) const WIN_PROJECT_PROPERTIES: &str = "chipcutter_project_properties_modal";
pub(super) const WIN_FLIP_JIG_WIZARD: &str = "chipcutter_flip_jig_wizard_modal";
pub(super) const WIN_FIXTURE_PLATE_WIZARD: &str = "chipcutter_fixture_plate_wizard_modal";
pub(super) const WIN_SOFT_JAW_WIZARD: &str = "chipcutter_soft_jaw_wizard_modal";
pub(super) const WIN_MESH_IMPORT: &str = "chipcutter_mesh_import_modal";
pub(super) const WIN_VECTOR_IMPORT: &str = "chipcutter_vector_import_modal";

#[derive(Debug, Clone)]
pub struct Passes25dCapture {
    pub rendered_kinds: Vec<OperationKind>,
    pub edited_op_idx: usize,
    pub stepdown_before_mm: f64,
    pub stepdown_after_edit_mm: f64,
    pub status_after_edit: OperationStatus,
    pub stepdown_after_undo_mm: f64,
    pub status_after_undo: OperationStatus,
}

#[derive(Debug, Clone)]
pub struct Passes3dRotaryCapture {
    pub rendered_kinds: Vec<OperationKind>,
    pub edited_op_idx: usize,
    pub stepover_before_mm: f64,
    pub stepover_after_edit_mm: f64,
    pub stepover_after_undo_mm: f64,
}

#[derive(Debug, Clone)]
pub struct OpSharedAdvisorCapture {
    pub rendered_tabs: Vec<OperationTab>,
    pub advisor_had_hazard_before: bool,
    pub advisor_button_found: bool,
    pub fix_applied_via_ui: bool,
    pub hazard_cleared_after_fix: bool,
    pub undo_recorded_for_fix: bool,
}

#[derive(Debug, Clone)]
pub struct SetupAllTabsCapture {
    pub rendered_tabs: Vec<SetupTab>,
    pub stock_margin_updated: bool,
    pub height_clearance_updated: bool,
    pub fixture_plate_configured: bool,
    pub rotary_axis_updated: bool,
    pub part_placement_updated: bool,
}

#[derive(Debug, Clone)]
pub struct ToolLibraryModalCapture {
    pub stability: ModalStabilityReport,
    pub created_cutter: bool,
    pub edited_geometry: bool,
    pub cloned_cutter: bool,
    pub deleted_cutter: bool,
    pub managed_presets: bool,
    pub imported_fusion_tools: usize,
    pub project_tool_inspector_rendered: bool,
    pub project_tools_before: usize,
    pub project_tools_after_embed: usize,
    pub project_tools_after_undo: usize,
    pub global_tools_before: usize,
    pub global_tools_after: usize,
    pub presets_before: usize,
    pub presets_after: usize,
}

#[derive(Debug, Clone)]
pub struct MachinePostModalsCapture {
    pub machine_stability: Option<ModalStabilityReport>,
    pub post_stability: Option<ModalStabilityReport>,
    pub builtin_machine_readonly: bool,
    pub custom_machine_cloned_edited_deleted: bool,
    pub builtin_post_readonly: bool,
    pub custom_post_cloned_edited_deleted: bool,
    pub machine_save_dir: Option<std::path::PathBuf>,
    pub post_save_dir: Option<std::path::PathBuf>,
    pub builtin_machine_id: String,
    pub custom_machine_id: Option<String>,
    pub builtin_post_id: String,
    pub custom_post_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SettingsAndPropsCapture {
    pub settings_stability: Option<ModalStabilityReport>,
    pub project_props_stability: Option<ModalStabilityReport>,
    pub rendered_settings_sections: Vec<SettingsSection>,
    pub theme_switched_both_ways: bool,
    pub display_units_switched: bool,
    pub prefs_toggled: bool,
    pub mcp_controls_rendered: bool,
    pub project_name_updated: bool,
    pub project_material_updated: bool,
}

#[derive(Debug, Clone)]
pub struct WizardsAndImportsCapture {
    pub flip_jig_stability: Option<ModalStabilityReport>,
    pub fixture_plate_stability: Option<ModalStabilityReport>,
    pub soft_jaw_stability: Option<ModalStabilityReport>,
    pub mesh_import_stability: Option<ModalStabilityReport>,
    pub vector_import_stability: Option<ModalStabilityReport>,
    pub flip_jig_applied: bool,
    pub fixture_plate_applied: bool,
    pub soft_jaw_applied: bool,
    pub mesh_invalid_rejected: bool,
    pub mesh_valid_imported: bool,
    pub vector_invalid_rejected: bool,
    pub vector_valid_imported: bool,
}

#[derive(Debug, Clone)]
pub struct SketchAuthoringCapture {
    pub initial_entity_count: usize,
    pub authored_entity_count: usize,
    pub snapped_coords_aligned: bool,
    pub entity_property_edited: bool,
    pub construction_toggled: bool,
    pub inspector_rendered_cleanly: bool,
}

/// Optional undo callback hook registered by a modal/inspector scenario when its action supports
/// real `ChipCutterApp::undo()` verification.
pub type UndoHook = fn(&mut BddWorld) -> Result<(), StepError>;

/// Consolidated Inspector & Modal scenario capture carried on [`super::GuiState`].
#[derive(Default)]
pub struct GuiInspectorsModalsCapture {
    pub frame_time: f64,
    pub undo_hook: Option<UndoHook>,
    pub passes_25d: Option<Passes25dCapture>,
    pub passes_3d_rotary: Option<Passes3dRotaryCapture>,
    pub op_shared_advisor: Option<OpSharedAdvisorCapture>,
    pub setup_all_tabs: Option<SetupAllTabsCapture>,
    pub tool_library: Option<ToolLibraryModalCapture>,
    pub machine_post_modals: Option<MachinePostModalsCapture>,
    pub settings_project_props: Option<SettingsAndPropsCapture>,
    pub wizards_and_imports: Option<WizardsAndImportsCapture>,
    pub sketch_authoring: Option<SketchAuthoringCapture>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    // 2.5D & specialty pass tabs + stepdown edit + standalone Undo
    reg.given(
        "a workspace project containing 2.5D and specialty machining operations",
        given_workspace_project_25d_and_specialty,
    );
    reg.given(
        "the active 2.5D operation stepdown has been edited in the Operation Inspector",
        when_edit_25d_operation_stepdown,
    );
    reg.when(
        "I browse every 2.5D and specialty Operation Inspector Passes tab",
        when_browse_passes_25d_and_specialty,
    );
    reg.when(
        "I edit the active 2.5D operation stepdown in the Operation Inspector",
        when_edit_25d_operation_stepdown,
    );
    reg.then(
        "all 9 2.5D and specialty Operation Inspector Passes tabs render non-empty text with 0 exotic glyphs",
        then_verify_passes_25d_rendered,
    );
    reg.then(
        "the active 2.5D operation stepdown changes and its status becomes Dirty",
        then_verify_passes_25d_stepdown_edit,
    );
    reg.then(
        "the active 2.5D operation restores its original stepdown and Clean status",
        then_undo_restores_passes_25d,
    );

    // 3D surface & 4-axis rotary pass tabs + stepover edit + standalone Undo
    reg.given(
        "a workspace project containing 3D surfacing and 4-axis rotary operations",
        given_workspace_project_3d_and_rotary,
    );
    reg.given(
        "the active 3D Parallel operation stepover has been edited in the Operation Inspector",
        when_edit_3d_parallel_stepover,
    );
    reg.when(
        "I browse every 3D surface and 4-axis rotary Operation Inspector Passes tab",
        when_browse_passes_3d_and_rotary,
    );
    reg.when(
        "I edit the active 3D Parallel operation stepover in the Operation Inspector",
        when_edit_3d_parallel_stepover,
    );
    reg.then(
        "all 8 3D surface and 4-axis rotary Operation Inspector Passes tabs render non-empty text with 0 exotic glyphs",
        then_verify_passes_3d_rendered,
    );
    reg.then(
        "the active 3D Parallel operation stepover changes to the new value",
        then_verify_passes_3d_stepover_edit,
    );
    reg.then(
        "the active 3D Parallel operation restores its original stepover",
        then_undo_restores_passes_3d_rotary,
    );

    // Shared Operation Inspector tabs + Machinability Advisor one-click fix
    reg.given(
        "a workspace project containing an operation with a machinability hazard",
        given_workspace_project_with_machinability_hazard,
    );
    reg.when(
        "I browse all 5 shared Operation Inspector tabs",
        when_browse_shared_op_tabs,
    );
    reg.when(
        "I apply the one-click Machinability Advisor fix in the Operation Inspector",
        when_apply_advisor_fix_in_op_inspector,
    );
    reg.then(
        "all 5 shared Operation Inspector tabs render non-empty text with 0 exotic glyphs",
        then_verify_shared_op_tabs_rendered,
    );
    reg.then(
        "the Machinability Advisor fix reduces the hazard severity or finding count and updates operation parameters",
        then_verify_advisor_fix_applied,
    );

    // Setup Inspector outline across 5 tabs/sections
    reg.given(
        "a workspace project configured for multi-part, fixture-plate, and rotary setup inspection",
        given_workspace_project_for_setup_all_tabs,
    );
    reg.when_template(
        "I open the Setup Inspector and apply the {tab:SetupInspectorTabParam} configuration edit",
        when_edit_setup_inspector_tab,
    );
    reg.then_template(
        "the Setup Inspector renders {tab:SetupInspectorTabParam} controls with 0 exotic glyphs and persists the {expected:SetupInspectorTabParam} edit",
        then_verify_setup_inspector_tab,
    );

    // Tool Library Modal + Project Tool Inspector + standalone Undo
    reg.given(
        "the Tool Library dialog is open",
        when_open_tool_library_dialog,
    );
    reg.given(
        "a custom cutter has been created in the Tool Library dialog",
        when_tool_library_create_cutter,
    );
    reg.given(
        "a custom cutter has been cloned in the Tool Library dialog",
        given_tool_library_cloned_cutter,
    );
    reg.given(
        "a Fusion 360 tool library has been imported in the Tool Library dialog",
        when_tool_library_import_fusion,
    );
    reg.given(
        "a cutter has been embedded into the active project from the Tool Library dialog",
        given_tool_embedded_from_library_dialog,
    );
    reg.when(
        "I create a custom cutter in the Tool Library dialog",
        when_tool_library_create_cutter,
    );
    reg.when(
        "I switch the selected custom cutter geometry to Ball Endmill",
        when_tool_library_edit_ball_geometry,
    );
    reg.when(
        "I add a material cutting preset to the selected cutter",
        when_tool_library_add_preset,
    );
    reg.when(
        "I clone the selected custom cutter in the Tool Library dialog",
        when_tool_library_clone_cutter,
    );
    reg.when(
        "I delete the selected custom cutter in the Tool Library dialog",
        when_tool_library_delete_cutter,
    );
    reg.when(
        "I import a Fusion 360 tool library in the Tool Library dialog",
        when_tool_library_import_fusion,
    );
    reg.when(
        "I embed the selected cutter into the active project",
        when_tool_library_embed_selected,
    );
    reg.then(
        "global tool count increases by 1",
        then_verify_global_tool_count_increased,
    );
    reg.then(
        "global tool count decreases by 1",
        then_verify_global_tool_count_decreased,
    );
    reg.then(
        "the selected custom cutter has Ball Endmill geometry",
        then_verify_selected_cutter_ball_geometry,
    );
    reg.then(
        "the selected custom cutter preset count increases by 1",
        then_verify_selected_cutter_preset_increased,
    );
    reg.then(
        "at least 1 Fusion cutter is imported into the Tool Library",
        then_verify_fusion_imported_count,
    );
    reg.then(
        "the active project tool count increases by 1",
        then_verify_project_tool_count_increased,
    );
    reg.then(
        "the Project Tool Inspector renders with 0 exotic glyphs",
        then_verify_project_tool_inspector_rendered,
    );
    reg.then(
        "the active project tool count returns to its pre-embed count",
        then_undo_restores_tool_library_embed,
    );

    // Machine Manager & Post Profile Inspector
    reg.given(
        "the Machine Manager dialog is open on the built-in machine profile",
        given_machine_manager_open_on_builtin,
    );
    reg.given(
        "a custom machine profile has been cloned in the Machine Manager dialog",
        given_custom_machine_cloned_in_dialog,
    );
    reg.given(
        "the Post-Processor Profile dialog is open on the built-in post-processor profile",
        given_post_profile_dialog_open_on_builtin,
    );
    reg.given(
        "a custom post-processor profile has been cloned in the Post-Processor Profile dialog",
        given_custom_post_profile_cloned_in_dialog,
    );
    reg.when(
        "I attempt to delete the built-in machine profile",
        when_attempt_delete_builtin_machine,
    );
    reg.when(
        "I clone a custom machine profile in the Machine Manager dialog",
        when_clone_custom_machine_in_dialog,
    );
    reg.when(
        "I edit the custom machine profile spindle speed in the Machine Manager dialog",
        when_edit_custom_machine_in_dialog,
    );
    reg.when(
        "I delete the custom machine profile in the Machine Manager dialog",
        when_delete_custom_machine_in_dialog,
    );
    reg.when(
        "I attempt to delete the built-in post-processor profile",
        when_attempt_delete_builtin_post_profile,
    );
    reg.when(
        "I clone a custom post-processor profile in the Post-Processor Profile dialog",
        when_clone_custom_post_profile_in_dialog,
    );
    reg.when(
        "I edit the custom post-processor profile coordinate decimals in the Post-Processor Profile dialog",
        when_edit_custom_post_profile_in_dialog,
    );
    reg.when(
        "I delete the custom post-processor profile in the Post-Processor Profile dialog",
        when_delete_custom_post_profile_in_dialog,
    );
    reg.then(
        "the Machine Manager dialog stays within 1 px drift across 10 frames",
        then_verify_machine_manager_stability,
    );
    reg.then(
        "deleting the built-in machine profile is rejected",
        then_verify_builtin_machine_delete_rejected,
    );
    reg.then(
        "the cloned custom machine profile is present in the machine list",
        then_verify_custom_machine_present,
    );
    reg.then(
        "the custom machine profile persists the edited spindle speed",
        then_verify_custom_machine_spindle_edited,
    );
    reg.then(
        "the custom machine profile is absent from the machine list",
        then_verify_custom_machine_absent,
    );
    reg.then(
        "the built-in machine profile remains present",
        then_verify_builtin_machine_present,
    );
    reg.then(
        "the Post-Processor Profile dialog stays within 1 px drift across 10 frames",
        then_verify_post_profile_stability,
    );
    reg.then(
        "deleting the built-in post-processor profile is rejected",
        then_verify_builtin_post_delete_rejected,
    );
    reg.then(
        "the cloned custom post-processor profile is present in the available post profiles",
        then_verify_custom_post_present,
    );
    reg.then(
        "the custom post-processor profile persists the edited coordinate decimals",
        then_verify_custom_post_decimals_edited,
    );
    reg.then(
        "the custom post-processor profile is absent from the available post profiles",
        then_verify_custom_post_absent,
    );
    reg.then(
        "the built-in post-processor profile remains present",
        then_verify_builtin_post_present,
    );

    // Settings & Project Properties
    reg.when(
        "I switch theme, display units, and startup preferences in the Application Settings dialog",
        when_configure_application_settings_dialog,
    );
    reg.when(
        "I update the project name and workpiece material in the Project Properties dialog",
        when_update_project_properties_dialog,
    );
    reg.then(
        "the Application Settings dialog stays within 1 px drift across 10 frames",
        then_verify_settings_modal_stability,
    );
    reg.then(
        "Application Settings switches theme and display units",
        then_verify_settings_theme_and_units,
    );
    reg.then(
        "Application Settings renders MCP controls",
        then_verify_settings_mcp_controls,
    );
    reg.then(
        "the Project Properties dialog stays within 1 px drift across 10 frames",
        then_verify_project_properties_stability,
    );
    reg.then(
        "Project Properties saves the updated project name and material",
        then_verify_project_properties_saved,
    );

    // Workholding wizards & Mesh/Vector import modals (Scenario Outlines)
    reg.when_template(
        "I open and apply the {wizard:WorkholdingWizardKind} workholding wizard dialog",
        when_run_single_workholding_wizard,
    );
    reg.then_template(
        "the {wizard:WorkholdingWizardKind} wizard dialog stays within 1 px drift across 10 frames and applies its {expected:WorkholdingWizardKind} setup geometry",
        then_verify_single_workholding_wizard,
    );
    reg.when_template(
        "I open the {fmt:ImportDialogFormatParam} import dialog with a corrupt {fmt2:ImportDialogFormatParam} file",
        when_open_import_dialog_corrupt,
    );
    reg.then_template(
        "the {fmt:ImportDialogFormatParam} import dialog reports an error for the corrupt {fmt2:ImportDialogFormatParam} payload",
        then_verify_import_dialog_corrupt,
    );
    reg.when_template(
        "I open the {fmt:ImportDialogFormatParam} import dialog and import a valid {fmt2:ImportDialogFormatParam} file",
        when_open_import_dialog_valid,
    );
    reg.then_template(
        "the {fmt:ImportDialogFormatParam} import dialog stays within 1 px drift across 10 frames and imports the valid {fmt2:ImportDialogFormatParam} payload",
        then_verify_import_dialog_valid,
    );

    // Sketch Inspector interactive authoring
    reg.when(
        "I author 6 snapped 2D entities in the Sketch Inspector on the snap grid",
        when_author_snapped_sketch_entities,
    );
    reg.when(
        "I rename the first sketch entity in the Sketch Inspector",
        when_rename_sketch_entity_in_inspector,
    );
    reg.when(
        "I toggle construction geometry on the first sketch entity in the Sketch Inspector",
        when_toggle_sketch_entity_construction,
    );
    reg.then(
        "the sketch gains 6 entities with grid-aligned dimensions and renders the Sketch Inspector with 0 exotic glyphs",
        then_verify_sketch_snapped_authoring,
    );
    reg.then(
        "the first sketch entity name updates to the edited label",
        then_verify_sketch_entity_renamed,
    );
    reg.then(
        "the first sketch entity is marked as construction geometry",
        then_verify_sketch_construction_toggled,
    );
}

// ── Shared helpers ───────────────────────────────────────────────────────────────────────────────

pub(super) fn next_frame_time(world: &mut BddWorld) -> f64 {
    if world.gui_state.inspectors_modals.frame_time < 1.0 {
        world.gui_state.inspectors_modals.frame_time = 1.0;
    }
    world.gui_state.inspectors_modals.frame_time += 0.05;
    world.gui_state.inspectors_modals.frame_time
}

pub(super) fn require_app_and_ctx(world: &mut BddWorld) -> Result<egui::Context, StepError> {
    if world.gui_state.app.is_none() || world.gui_state.app_ctx.is_none() {
        return Err(StepError::MissingState(
            "open desktop workspace (app/ctx)".to_string(),
        ));
    }
    world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("open desktop workspace ctx".to_string()))
}

pub(super) fn make_tool(
    id: &str,
    number: u32,
    name: &str,
    stickout_length_mm: f64,
    geometry: CutterGeometry,
) -> Tool {
    let mut tool =
        crate::builders::tools::custom_tool(id, number, name, stickout_length_mm, geometry);
    tool.vendor = Some("ChipCutter BDD".to_string());
    tool
}

fn build_rich_specialty_tools(project: &mut ProjectDocument) -> Vec<ToolId> {
    let starter = default_starter_tool_library();
    let mut ids = Vec::new();
    for t in starter.tools.iter().take(4) {
        project.ensure_tool_embedded(t);
        ids.push(t.id.clone());
    }
    let extra_tools = [
        make_tool(
            "m6_thread_mill",
            21,
            "M6 Single-Point Thread Mill",
            24.0,
            CutterGeometry::ThreadMill {
                diameter_mm: 4.8,
                neck_diameter_mm: 3.4,
                neck_length_mm: 14.0,
                pitch_mm: 1.0,
                teeth_count: 1,
                thread_angle_deg: 60.0,
                flute_length_mm: 12.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 3,
            },
        ),
        make_tool(
            "m6_chamfer",
            22,
            "90deg Chamfer Mill 6mm",
            22.0,
            CutterGeometry::ChamferMill {
                diameter_mm: 6.0,
                tip_diameter_mm: 0.4,
                included_angle_deg: 90.0,
                flute_length_mm: 8.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 6.0,
                flutes: 2,
            },
        ),
        make_tool(
            "m6_vbit",
            23,
            "60deg V-Carve Bit 12mm",
            24.0,
            CutterGeometry::ChamferMill {
                diameter_mm: 12.0,
                tip_diameter_mm: 0.1,
                included_angle_deg: 60.0,
                flute_length_mm: 12.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: 6.0,
                flutes: 2,
            },
        ),
        make_tool(
            "m6_tslot",
            24,
            "T-Slot Cutter 12x3mm",
            24.0,
            CutterGeometry::SlotMill {
                diameter_mm: 12.0,
                cutting_thickness_mm: 3.0,
                corner_radius_mm: 0.2,
                neck_diameter_mm: 6.0,
                neck_length_mm: 14.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 4,
            },
        ),
        make_tool(
            "m6_dovetail",
            25,
            "60deg Dovetail Cutter 12mm",
            24.0,
            CutterGeometry::DovetailCutter {
                diameter_mm: 12.0,
                side_angle_deg: 60.0,
                cutting_height_mm: 6.0,
                corner_radius_mm: 0.2,
                neck_diameter_mm: 5.5,
                neck_length_mm: 14.0,
                overall_length_mm: 55.0,
                shank_diameter_mm: 6.0,
                flutes: 4,
            },
        ),
        make_tool(
            "m6_ball_6",
            26,
            "6mm Ball Endmill",
            26.0,
            CutterGeometry::BallEndmill {
                diameter_mm: 6.0,
                flute_length_mm: 18.0,
                overall_length_mm: 60.0,
                shank_diameter_mm: 6.0,
                flutes: 2,
            },
        ),
        make_tool(
            "m6_lollipop",
            27,
            "6mm Lollipop Undercut Cutter",
            28.0,
            CutterGeometry::LollipopEndmill {
                diameter_mm: 6.0,
                neck_diameter_mm: 3.0,
                neck_length_mm: 20.0,
                flute_length_mm: 6.0,
                overall_length_mm: 65.0,
                shank_diameter_mm: 6.0,
                flutes: 4,
            },
        ),
    ];
    for t in &extra_tools {
        project.ensure_tool_embedded(t);
        ids.push(t.id.clone());
    }
    ids
}

fn import_dome_mesh_into_app(
    app: &mut ChipCutterApp,
    tag: &str,
) -> Result<chip_cad::CadDocument, StepError> {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "chip_bdd_p44_m6_{tag}_{}_{seq}.stl",
        std::process::id()
    ));
    std::fs::write(&path, sample_sculpted_dome_stl_bytes())
        .map_err(|e| StepError::Execution(format!("write temp dome STL: {e}")))?;
    let res = app.import_mesh_headless(&path, None);
    let _ = std::fs::remove_file(&path);
    res.map_err(|e| StepError::Execution(format!("import_mesh_headless failed: {e}")))
}

// ── Undo hooks registered explicitly by each editable scenario ───────────────────────────────────

fn undo_passes_25d(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.undo();
    if let Some(cap) = world.gui_state.inspectors_modals.passes_25d.as_mut()
        && let Some(op) = app
            .project()
            .setups
            .first()
            .and_then(|s| s.operations.get(cap.edited_op_idx))
    {
        cap.stepdown_after_undo_mm = op.passes.max_stepdown.value_mm;
        cap.status_after_undo = op.runtime_status.clone();
    }
    Ok(())
}

fn then_undo_restores_passes_25d(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .passes_25d
        .as_ref()
        .ok_or_else(|| StepError::MissingState("passes_25d".to_string()))?;
    if (cap.stepdown_after_undo_mm - cap.stepdown_before_mm).abs() > 1e-6
        || cap.status_after_undo != OperationStatus::Clean
    {
        return Err(StepError::Assertion(format!(
            "Undo did not restore 2.5D operation state: before={:.3} Clean, after_undo={:.3} {:?}",
            cap.stepdown_before_mm, cap.stepdown_after_undo_mm, cap.status_after_undo
        )));
    }
    Ok(())
}

fn undo_passes_3d_rotary(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.undo();
    if let Some(cap) = world.gui_state.inspectors_modals.passes_3d_rotary.as_mut()
        && let Some(op) = app
            .project()
            .setups
            .first()
            .and_then(|s| s.operations.get(cap.edited_op_idx))
        && let StrategyParams::Parallel3D(p) = op.resolved_strategy()
    {
        cap.stepover_after_undo_mm = p.stepover.value_mm;
    }
    Ok(())
}

fn then_undo_restores_passes_3d_rotary(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .passes_3d_rotary
        .as_ref()
        .ok_or_else(|| StepError::MissingState("passes_3d_rotary".to_string()))?;
    if (cap.stepover_after_undo_mm - cap.stepover_before_mm).abs() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "Undo did not restore 3D/rotary stepover: before={:.3}, after_undo={:.3}",
            cap.stepover_before_mm, cap.stepover_after_undo_mm
        )));
    }
    Ok(())
}

// ── 2.5D & Specialty Operation Pass Tabs ─────────────────────────────────────────────

fn given_workspace_project_25d_and_specialty(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_workspace_project_25d_and_specialty")?;
    let _ctx = require_app_and_ctx(world)?;
    let suffix = world.rng.u32_range("p44m6_25d_suffix", 100, 999);
    let mut project = ProjectDocument::new(format!("2.5D Specialty Suite {suffix}"));
    let tool_ids = build_rich_specialty_tools(&mut project);
    let flat_id = tool_ids.first().cloned();

    let kinds: &[(OperationKind, &str, Option<&str>)] = &[
        (OperationKind::Facing, "Face Top", None),
        (OperationKind::Pocket2D, "Rough Pocket", None),
        (OperationKind::Contour2D, "Outer Profile", None),
        (OperationKind::DrillBore, "Peck Drill", None),
        (
            OperationKind::ThreadMill,
            "M6 Thread Mill",
            Some("m6_thread_mill"),
        ),
        (
            OperationKind::ChamferTrace,
            "Edge Chamfer",
            Some("m6_chamfer"),
        ),
        (OperationKind::VCarve, "Signage V-Carve", Some("m6_vbit")),
        (OperationKind::SlotUndercut, "T-Slot Pass", Some("m6_tslot")),
        (
            OperationKind::Dovetail,
            "Dovetail Slot",
            Some("m6_dovetail"),
        ),
        (OperationKind::Deburr3D, "3D Edge Deburr", Some("m6_ball_6")),
    ];

    let setup = project
        .setups
        .first_mut()
        .ok_or_else(|| StepError::Execution("missing default setup".to_string()))?;
    for (idx, &(kind, name, specific_tool)) in kinds.iter().enumerate() {
        let mut op = Operation::new(format!("op_25d_{idx}"), name, kind);
        op.tool_id = specific_tool
            .map(|s| ToolId(s.to_string()))
            .or_else(|| flat_id.clone());
        if let StrategyParams::Contour2D(ref mut c) = *op.strategy_mut() {
            c.tabs.enabled = true;
            c.tabs.placement = TabPlacementMode::Automatic {
                count: 4,
                by_spacing: false,
                target_spacing: ParamLength::from_mm(40.0),
            };
        }
        op.runtime_status = OperationStatus::Clean;
        setup.operations.push(op);
    }

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.install_headless_project_only(project, None, 0);
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 0,
    });
    Ok(())
}

fn when_browse_passes_25d_and_specialty(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_browse_passes_25d_and_specialty")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let op_count = app
        .project()
        .setups
        .first()
        .map_or(0, |s| s.operations.len());
    if op_count < 10 {
        return Err(StepError::Execution(format!(
            "expected >= 10 2.5D/specialty ops, found {op_count}"
        )));
    }

    let mut rendered_kinds = Vec::with_capacity(op_count);
    for op_idx in 0..op_count {
        let kind = app.project().setups[0].operations[op_idx].kind;
        app.set_inspector_focus(InspectorFocus::Operation {
            setup_idx: 0,
            op_idx,
        });
        app.set_operation_tab(OperationTab::Passes);
        let texts = pump_panel_and_assert_ascii_glyphs(
            &ctx,
            &format!("op_passes_{kind:?}"),
            egui::vec2(460.0, 1400.0),
            &mut ft,
            3,
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
        )?;
        if texts.is_empty() {
            return Err(StepError::Assertion(format!(
                "OperationInspector Passes tab for {kind:?} rendered no text"
            )));
        }
        rendered_kinds.push(kind);
    }

    world.gui_state.inspectors_modals.frame_time = ft;
    world.gui_state.inspectors_modals.passes_25d = Some(Passes25dCapture {
        rendered_kinds,
        edited_op_idx: 1,
        stepdown_before_mm: 0.0,
        stepdown_after_edit_mm: 0.0,
        status_after_edit: OperationStatus::Clean,
        stepdown_after_undo_mm: 0.0,
        status_after_undo: OperationStatus::Clean,
    });
    Ok(())
}

fn when_edit_25d_operation_stepdown(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_edit_25d_operation_stepdown")?;
    let ctx = require_app_and_ctx(world)?;
    let new_stepdown = world.rng.f64_step("p44m6_25d_stepdown_mm", 1.25, 3.5, 0.25);
    let mut ft = next_frame_time(world);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let edited_op_idx = 1usize;
    let edited_op_id = app.project().setups[0].operations[edited_op_idx].id.clone();
    let stepdown_before_mm = app.project().setups[0].operations[edited_op_idx]
        .passes
        .max_stepdown
        .value_mm;
    let adjusted = if (new_stepdown - stepdown_before_mm).abs() < 0.1 {
        stepdown_before_mm + 0.75
    } else {
        new_stepdown
    };
    let _ = app
        .edit_operation_stepdown_headless(0, &edited_op_id, adjusted)
        .map_err(StepError::Execution)?;

    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: edited_op_idx,
    });
    app.set_operation_tab(OperationTab::Passes);
    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "op_passes_after_edit",
        egui::vec2(460.0, 1400.0),
        &mut ft,
        2,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
    )?;

    let op_after = &app.project().setups[0].operations[edited_op_idx];
    let stepdown_after_edit_mm = op_after.passes.max_stepdown.value_mm;
    let status_after_edit = op_after.runtime_status.clone();

    world.gui_state.inspectors_modals.frame_time = ft;
    world.gui_state.inspectors_modals.undo_hook = Some(undo_passes_25d);
    let cap = world
        .gui_state
        .inspectors_modals
        .passes_25d
        .get_or_insert(Passes25dCapture {
            rendered_kinds: Vec::new(),
            edited_op_idx,
            stepdown_before_mm,
            stepdown_after_edit_mm,
            status_after_edit: status_after_edit.clone(),
            stepdown_after_undo_mm: stepdown_after_edit_mm,
            status_after_undo: OperationStatus::Dirty,
        });
    cap.edited_op_idx = edited_op_idx;
    cap.stepdown_before_mm = stepdown_before_mm;
    cap.stepdown_after_edit_mm = stepdown_after_edit_mm;
    cap.status_after_edit = status_after_edit;
    cap.stepdown_after_undo_mm = stepdown_after_edit_mm;
    cap.status_after_undo = OperationStatus::Dirty;
    world.cam_2d.expected_undo_check = Some(then_undo_restores_passes_25d);
    Ok(())
}

/// Pure read-only verifier for 2.5D/specialty Passes tab rendering.
pub fn verify_passes_25d_rendered(cap: &Passes25dCapture) -> Result<(), StepError> {
    let required = [
        OperationKind::Facing,
        OperationKind::Contour2D,
        OperationKind::DrillBore,
        OperationKind::ThreadMill,
        OperationKind::ChamferTrace,
        OperationKind::VCarve,
        OperationKind::SlotUndercut,
        OperationKind::Dovetail,
        OperationKind::Deburr3D,
    ];
    for req in required {
        if !cap.rendered_kinds.contains(&req) {
            return Err(StepError::Assertion(format!(
                "missing 2.5D/specialty pass tab coverage for {req:?}"
            )));
        }
    }
    Ok(())
}

/// Pure read-only verifier for 2.5D stepdown edit & Dirty status transition.
pub fn verify_passes_25d_stepdown_edit(cap: &Passes25dCapture) -> Result<(), StepError> {
    if (cap.stepdown_after_edit_mm - cap.stepdown_before_mm).abs() < 1e-6 {
        return Err(StepError::Assertion(
            "editing pass stepdown did not mutate operation parameter".to_string(),
        ));
    }
    if cap.status_after_edit != OperationStatus::Dirty {
        return Err(StepError::Assertion(format!(
            "editing pass stepdown must mark operation Dirty, got {:?}",
            cap.status_after_edit
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_passes_25d_capture(cap: &Passes25dCapture) -> Result<(), StepError> {
    verify_passes_25d_rendered(cap)?;
    verify_passes_25d_stepdown_edit(cap)
}

fn then_verify_passes_25d_rendered(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .passes_25d
        .as_ref()
        .ok_or_else(|| StepError::MissingState("passes_25d".to_string()))?;
    verify_passes_25d_rendered(cap)
}

fn then_verify_passes_25d_stepdown_edit(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .passes_25d
        .as_ref()
        .ok_or_else(|| StepError::MissingState("passes_25d".to_string()))?;
    verify_passes_25d_stepdown_edit(cap)
}

// ── 3D Surface & 4-Axis Rotary Pass Tabs ─────────────────────────────────────────────

fn given_workspace_project_3d_and_rotary(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_workspace_project_3d_and_rotary")?;
    let _ctx = require_app_and_ctx(world)?;
    let suffix = world.rng.u32_range("p44m6_3d_suffix", 100, 999);
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let doc = import_dome_mesh_into_app(app, "3d_rotary")?;

    let mut project = app.project().clone();
    project.project_name = format!("3D & 4-Axis Rotary Suite {suffix}");
    let tool_ids = build_rich_specialty_tools(&mut project);
    let flat_id = tool_ids.first().cloned();

    let setup = project
        .setups
        .first_mut()
        .ok_or_else(|| StepError::Execution("missing setup".to_string()))?;
    setup.rotary = RotaryConfig {
        mode: RotaryDriveMode::Simultaneous4Axis,
        axis: RotaryAxisKind::XAxis,
        ..RotaryConfig::default()
    };
    setup.operations.clear();

    let kinds: &[(OperationKind, &str, Option<&str>)] = &[
        (OperationKind::Adaptive3D, "3D Adaptive Rough", None),
        (
            OperationKind::Waterline3D,
            "3D Waterline",
            Some("m6_ball_6"),
        ),
        (
            OperationKind::Parallel3D,
            "3D Parallel Finish",
            Some("m6_ball_6"),
        ),
        (
            OperationKind::Scallop3D,
            "3D Scallop Finish",
            Some("m6_ball_6"),
        ),
        (
            OperationKind::Pencil3D,
            "3D Pencil Cleanup",
            Some("m6_ball_6"),
        ),
        (
            OperationKind::Undercut3D,
            "3D Lollipop Undercut",
            Some("m6_lollipop"),
        ),
        (
            OperationKind::Rotary2Linear,
            "Rotary Spiral",
            Some("m6_ball_6"),
        ),
        (
            OperationKind::Rotary4AxisSim,
            "4-Axis Simultaneous",
            Some("m6_ball_6"),
        ),
    ];
    for (idx, &(kind, name, specific_tool)) in kinds.iter().enumerate() {
        let mut op = Operation::new(format!("op_3d_{idx}"), name, kind);
        op.tool_id = specific_tool
            .map(|s| ToolId(s.to_string()))
            .or_else(|| flat_id.clone());
        op.runtime_status = OperationStatus::Clean;
        setup.operations.push(op);
    }

    app.install_headless_scene(
        project,
        std::sync::Arc::new(doc),
        1,
        chip_project::ToolpathCache::new(16),
        0,
    );
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 0,
    });
    Ok(())
}

fn when_browse_passes_3d_and_rotary(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_browse_passes_3d_and_rotary")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let op_count = app
        .project()
        .setups
        .first()
        .map_or(0, |s| s.operations.len());
    if op_count < 8 {
        return Err(StepError::Execution(format!(
            "expected >= 8 3D/rotary ops, found {op_count}"
        )));
    }

    let mut rendered_kinds = Vec::with_capacity(op_count);
    for op_idx in 0..op_count {
        let kind = app.project().setups[0].operations[op_idx].kind;
        app.set_inspector_focus(InspectorFocus::Operation {
            setup_idx: 0,
            op_idx,
        });
        app.set_operation_tab(OperationTab::Passes);
        let texts = pump_panel_and_assert_ascii_glyphs(
            &ctx,
            &format!("op_passes_3d_{kind:?}"),
            egui::vec2(460.0, 1500.0),
            &mut ft,
            3,
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
        )?;
        if texts.is_empty() {
            return Err(StepError::Assertion(format!(
                "OperationInspector Passes tab for {kind:?} rendered no text"
            )));
        }
        rendered_kinds.push(kind);
    }

    world.gui_state.inspectors_modals.frame_time = ft;
    world.gui_state.inspectors_modals.passes_3d_rotary = Some(Passes3dRotaryCapture {
        rendered_kinds,
        edited_op_idx: 2,
        stepover_before_mm: 0.0,
        stepover_after_edit_mm: 0.0,
        stepover_after_undo_mm: 0.0,
    });
    Ok(())
}

fn when_edit_3d_parallel_stepover(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_edit_3d_parallel_stepover")?;
    let _ctx = require_app_and_ctx(world)?;
    let new_stepover = world.rng.f64_step("p44m6_3d_stepover_mm", 0.35, 1.4, 0.15);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let edited_op_idx = 2usize;
    let stepover_before_mm =
        match app.project().setups[0].operations[edited_op_idx].resolved_strategy() {
            StrategyParams::Parallel3D(p) => p.stepover.value_mm,
            _ => 0.5,
        };
    let adjusted = if (new_stepover - stepover_before_mm).abs() < 0.05 {
        stepover_before_mm + 0.25
    } else {
        new_stepover
    };
    app.edit_operation_parallel3d_stepover_headless(0, edited_op_idx, adjusted)
        .map_err(StepError::Execution)?;

    let stepover_after_edit_mm =
        match app.project().setups[0].operations[edited_op_idx].resolved_strategy() {
            StrategyParams::Parallel3D(p) => p.stepover.value_mm,
            _ => stepover_before_mm,
        };

    world.gui_state.inspectors_modals.undo_hook = Some(undo_passes_3d_rotary);
    let cap = world
        .gui_state
        .inspectors_modals
        .passes_3d_rotary
        .get_or_insert(Passes3dRotaryCapture {
            rendered_kinds: Vec::new(),
            edited_op_idx,
            stepover_before_mm,
            stepover_after_edit_mm,
            stepover_after_undo_mm: stepover_after_edit_mm,
        });
    cap.edited_op_idx = edited_op_idx;
    cap.stepover_before_mm = stepover_before_mm;
    cap.stepover_after_edit_mm = stepover_after_edit_mm;
    cap.stepover_after_undo_mm = stepover_after_edit_mm;
    world.cam_2d.expected_undo_check = Some(then_undo_restores_passes_3d_rotary);
    Ok(())
}

/// Pure read-only verifier for 3D/rotary Passes tab rendering.
pub fn verify_passes_3d_rendered(cap: &Passes3dRotaryCapture) -> Result<(), StepError> {
    let required = [
        OperationKind::Adaptive3D,
        OperationKind::Waterline3D,
        OperationKind::Parallel3D,
        OperationKind::Scallop3D,
        OperationKind::Pencil3D,
        OperationKind::Undercut3D,
        OperationKind::Rotary2Linear,
        OperationKind::Rotary4AxisSim,
    ];
    for req in required {
        if !cap.rendered_kinds.contains(&req) {
            return Err(StepError::Assertion(format!(
                "missing 3D/rotary pass tab coverage for {req:?}"
            )));
        }
    }
    Ok(())
}

/// Pure read-only verifier for 3D Parallel stepover edit.
pub fn verify_passes_3d_stepover_edit(cap: &Passes3dRotaryCapture) -> Result<(), StepError> {
    if (cap.stepover_after_edit_mm - cap.stepover_before_mm).abs() < 1e-6 {
        return Err(StepError::Assertion(
            "editing 3D pass stepover did not update parameter".to_string(),
        ));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_passes_3d_rotary_capture(cap: &Passes3dRotaryCapture) -> Result<(), StepError> {
    verify_passes_3d_rendered(cap)?;
    verify_passes_3d_stepover_edit(cap)
}

fn then_verify_passes_3d_rendered(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .passes_3d_rotary
        .as_ref()
        .ok_or_else(|| StepError::MissingState("passes_3d_rotary".to_string()))?;
    verify_passes_3d_rendered(cap)
}

fn then_verify_passes_3d_stepover_edit(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .passes_3d_rotary
        .as_ref()
        .ok_or_else(|| StepError::MissingState("passes_3d_rotary".to_string()))?;
    verify_passes_3d_stepover_edit(cap)
}

// ── Shared Operation Inspector Tabs & Machinability Advisor One-Click Fix ────────────

fn given_workspace_project_with_machinability_hazard(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("given_workspace_project_with_machinability_hazard")?;
    let _ctx = require_app_and_ctx(world)?;
    let machines = builtin_machine_definitions();
    let machine = machines
        .iter()
        .find(|m| m.id == "desktop_3018_pro")
        .or_else(|| machines.first())
        .cloned()
        .ok_or_else(|| StepError::Execution("no built-in machine definitions".to_string()))?;

    let mut project = ProjectDocument::new("Machinability Hazard Workspace");
    project.machine_id = Some(machine.id.clone());
    if let Some(alum) = chip_tools::builtin_workpiece_materials()
        .into_iter()
        .find(|m| m.id.contains("6061") || m.name.contains("6061"))
    {
        project.workpiece_material = Some(ProjectMaterialSelection {
            material_id: alum.id,
            custom_name: None,
            custom_specific_cutting_energy: None,
            custom_specific_cutting_force: None,
            custom_min_chip_thickness_mm: None,
        });
    }

    let tool = make_tool(
        "hazard_3mm_flat",
        1,
        "3mm Flat Endmill",
        26.0,
        CutterGeometry::FlatEndmill {
            diameter_mm: 3.0,
            flute_length_mm: 10.0,
            overall_length_mm: 38.0,
            shank_diameter_mm: 3.175,
            flutes: 2,
        },
    );
    project.ensure_tool_embedded(&tool);
    project
        .avoid_regions
        .push(SharedAvoidRegion::new("avoid_clamp", "Toe Clamp Keep-Out"));

    let mut op = Operation::new("op_hazard_1", "Aggressive Pocket", OperationKind::Pocket2D);
    op.tool_id = Some(tool.id.clone());
    op.passes.max_stepdown = ParamLength::from_mm(8.0);
    op.feed_overrides.spindle_rpm = Some(10_000.0);
    op.feed_overrides.cutting_feed_mm_min = Some(1_800.0);
    op.feed_overrides.plunge_feed_mm_min = Some(600.0);
    op.feed_overrides.stepover_mm = Some(2.7);
    op.avoid.shared_region_ids.push("avoid_clamp".to_string());
    op.runtime_status = OperationStatus::Clean;
    project.setups[0].operations.push(op);

    world.install_project(project.clone());
    world.active_setup_idx = 0;
    world.cam_3d.advisor = Some(MachinabilityAdvisorState {
        machine,
        initial_report: None,
        applied_fix_kind: None,
        applied_fix: None,
        after_fix_report: None,
        apply_all_fixes: false,
        initial_setup_report: None,
        after_setup_report: None,
    });

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.install_headless_project_only(project, None, 0);
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 0,
    });
    Ok(())
}

fn when_browse_shared_op_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_browse_shared_op_tabs")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 0,
    });

    let all_tabs = [
        OperationTab::Geometry,
        OperationTab::Heights,
        OperationTab::Passes,
        OperationTab::Linking,
        OperationTab::Tool,
    ];
    let mut rendered_tabs = Vec::with_capacity(all_tabs.len());
    for tab in all_tabs {
        app.set_operation_tab(tab);
        let texts = pump_panel_and_assert_ascii_glyphs(
            &ctx,
            &format!("op_shared_tab_{tab:?}"),
            egui::vec2(480.0, 2200.0),
            &mut ft,
            3,
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
        )?;
        if texts.is_empty() {
            return Err(StepError::Assertion(format!(
                "OperationInspector tab {tab:?} rendered empty"
            )));
        }
        rendered_tabs.push(tab);
    }

    world.gui_state.inspectors_modals.frame_time = ft;
    world.gui_state.inspectors_modals.op_shared_advisor = Some(OpSharedAdvisorCapture {
        rendered_tabs,
        advisor_had_hazard_before: false,
        advisor_button_found: false,
        fix_applied_via_ui: false,
        hazard_cleared_after_fix: false,
        undo_recorded_for_fix: false,
    });
    Ok(())
}

fn when_apply_advisor_fix_in_op_inspector(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_apply_advisor_fix_in_op_inspector")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let advisor_had_hazard_before = world
        .cam_3d
        .advisor
        .as_ref()
        .and_then(|s| s.initial_report.as_ref())
        .is_some_and(|r| r.severity >= chip_cam::MachinabilitySeverity::Warning);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 0,
    });

    app.set_operation_tab(OperationTab::Tool);
    let undo_before = app.undo_len();
    let stepdown_before = app.project().setups[0].operations[0]
        .passes
        .max_stepdown
        .value_mm;
    let feed_before = app.project().setups[0].operations[0]
        .feed_overrides
        .cutting_feed_mm_min;

    let mut advisor_button_found = false;
    let mut fix_applied_via_ui = false;
    for _attempt in 0..4 {
        ft += 0.05;
        let shapes = pump_ui_frame(&ctx, egui::vec2(480.0, 2600.0), ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::Inspector);
        });
        let _ = assert_no_exotic_glyphs(&shapes, "op_tool_machinability_card")?;
        if let Some(btn_rect) = find_text_rect(&shapes, "Apply Safe Fix") {
            advisor_button_found = true;
            ft += 0.05;
            let click_shapes = pump_ui_frame(
                &ctx,
                egui::vec2(480.0, 2600.0),
                ft,
                click_primary(btn_rect.center()),
                |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
            );
            let _ = assert_no_exotic_glyphs(&click_shapes, "op_tool_machinability_click")?;
            fix_applied_via_ui = app.undo_len() > undo_before
                || (app.project().setups[0].operations[0]
                    .passes
                    .max_stepdown
                    .value_mm
                    - stepdown_before)
                    .abs()
                    > 1e-6
                || app.project().setups[0].operations[0]
                    .feed_overrides
                    .cutting_feed_mm_min
                    != feed_before;
            if fix_applied_via_ui {
                let after = app.analyze_machinability_headless(None);
                let still_critical = after
                    .setups
                    .first()
                    .and_then(|s| s.operations.first())
                    .is_some_and(|r| r.severity == chip_cam::MachinabilitySeverity::Critical);
                if !still_critical {
                    break;
                }
            }
        }
    }

    let report_after = app.analyze_machinability_headless(None);
    let op_report_after = report_after
        .setups
        .first()
        .and_then(|s| s.operations.first());
    let initial_sev = world
        .cam_3d
        .advisor
        .as_ref()
        .and_then(|s| s.initial_report.as_ref())
        .map(|r| r.severity);
    let hazard_cleared_after_fix = op_report_after.is_some_and(|after| {
        let initial_findings = world
            .cam_3d
            .advisor
            .as_ref()
            .and_then(|s| s.initial_report.as_ref())
            .map_or(usize::MAX, |r| r.findings.len());
        after.severity < chip_cam::MachinabilitySeverity::Critical
            || initial_sev.is_some_and(|s| after.severity < s)
            || after.findings.len() < initial_findings
    });
    let undo_recorded_for_fix = app.undo_len() > undo_before;

    world.gui_state.inspectors_modals.frame_time = ft;
    world.gui_state.inspectors_modals.op_shared_advisor = Some(OpSharedAdvisorCapture {
        rendered_tabs: vec![OperationTab::Tool],
        advisor_had_hazard_before,
        advisor_button_found,
        fix_applied_via_ui,
        hazard_cleared_after_fix,
        undo_recorded_for_fix,
    });
    Ok(())
}

/// Pure read-only verifier for shared Operation Inspector tabs rendering.
pub fn verify_shared_op_tabs_rendered(cap: &OpSharedAdvisorCapture) -> Result<(), StepError> {
    for req in [
        OperationTab::Tool,
        OperationTab::Geometry,
        OperationTab::Heights,
        OperationTab::Passes,
        OperationTab::Linking,
    ] {
        if !cap.rendered_tabs.contains(&req) {
            return Err(StepError::Assertion(format!(
                "missing OperationInspector shared tab {req:?}"
            )));
        }
    }
    Ok(())
}

/// Pure read-only verifier for Machinability Advisor one-click fix.
pub fn verify_advisor_fix_applied(cap: &OpSharedAdvisorCapture) -> Result<(), StepError> {
    if !cap.advisor_had_hazard_before {
        return Err(StepError::Assertion(
            "expected Machinability Advisor to detect a hazard before one-click fix".to_string(),
        ));
    }
    if !cap.advisor_button_found || !cap.fix_applied_via_ui || !cap.undo_recorded_for_fix {
        return Err(StepError::Assertion(format!(
            "Machinability Advisor one-click fix button did not apply via UI: {cap:?}"
        )));
    }
    if !cap.hazard_cleared_after_fix {
        return Err(StepError::Assertion(
            "applying Machinability Advisor one-click fix did not clear or reduce the cutting hazard"
                .to_string(),
        ));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_op_shared_advisor_capture(cap: &OpSharedAdvisorCapture) -> Result<(), StepError> {
    verify_shared_op_tabs_rendered(cap)?;
    verify_advisor_fix_applied(cap)
}

fn then_verify_shared_op_tabs_rendered(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .op_shared_advisor
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_shared_advisor".to_string()))?;
    verify_shared_op_tabs_rendered(cap)
}

fn then_verify_advisor_fix_applied(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .op_shared_advisor
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_shared_advisor".to_string()))?;
    verify_advisor_fix_applied(cap)
}

// ── Setup Inspector All Tabs ─────────────────────────────────────────────────────────

fn given_workspace_project_for_setup_all_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_workspace_project_for_setup_all_tabs")?;
    let _ctx = require_app_and_ctx(world)?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let _doc = import_dome_mesh_into_app(app, "setup_all_tabs")?;

    let primary_id = app
        .project()
        .primary_part_model()
        .map_or_else(|| "model_1".to_string(), |m| m.id.clone());

    app.set_setup_fixtures_headless(
        0,
        vec![
            FixtureBody::default_vise("fix_vise", "Kurt D688 Vise"),
            FixtureBody::default_fixture_plate(
                "fix_plate",
                "Saunders Plate",
                FixturePlatePreset::default(),
            ),
            FixtureBody::default_parallels("fix_par", "1-2-3 Parallels"),
        ],
    )
    .map_err(StepError::Execution)?;
    app.set_setup_rotary_headless(
        0,
        RotaryConfig {
            mode: RotaryDriveMode::Indexed3Plus1,
            axis: RotaryAxisKind::XAxis,
            ..RotaryConfig::default()
        },
    )
    .map_err(StepError::Execution)?;
    app.set_setup_part_placements_headless(
        0,
        vec![SetupPartPlacement {
            model_id: primary_id,
            body_index: None,
            body_name_hint: Some("Primary Dome".to_string()),
            included: true,
            transform: SetupModelTransform::IDENTITY,
            ..SetupPartPlacement::default()
        }],
    )
    .map_err(StepError::Execution)?;
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_selected_fixture_idx(Some(1));
    Ok(())
}

fn when_edit_setup_inspector_tab(
    world: &mut BddWorld,
    args: &crate::template::StepArgs,
) -> Result<(), StepError> {
    world.require_gui("when_edit_setup_inspector_tab")?;
    let tab: SetupInspectorTabParam = args.param("tab")?;
    let ctx = require_app_and_ctx(world)?;
    let stock_margin = world.rng.f64_step("p44m6_stock_margin_mm", 3.0, 8.0, 1.0);
    let shift_x = world.rng.f64_step("p44m6_part_shift_x_mm", 5.0, 20.0, 5.0);
    let mut ft = next_frame_time(world);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });

    let ui_tab = match tab {
        SetupInspectorTabParam::Stock => SetupTab::Stock,
        SetupInspectorTabParam::Heights => SetupTab::Heights,
        SetupInspectorTabParam::FixturePlate => SetupTab::Fixtures,
        SetupInspectorTabParam::Rotary => SetupTab::Rotary,
        SetupInspectorTabParam::PartPlacement => SetupTab::Wcs,
    };
    app.set_setup_tab(ui_tab);
    let texts = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        &format!("setup_tab_{ui_tab:?}"),
        egui::vec2(480.0, 2200.0),
        &mut ft,
        3,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
    )?;
    if texts.is_empty() {
        return Err(StepError::Assertion(format!(
            "SetupInspector tab {ui_tab:?} rendered no text"
        )));
    }

    let mut cap = SetupAllTabsCapture {
        rendered_tabs: vec![ui_tab],
        stock_margin_updated: false,
        height_clearance_updated: false,
        fixture_plate_configured: false,
        rotary_axis_updated: false,
        part_placement_updated: false,
    };

    match tab {
        SetupInspectorTabParam::Stock => {
            app.set_setup_stock_headless(
                0,
                StockConfig::RelativeBox {
                    side_pos_x: ParamLength::from_mm(stock_margin),
                    side_neg_x: ParamLength::from_mm(stock_margin),
                    side_pos_y: ParamLength::from_mm(stock_margin),
                    side_neg_y: ParamLength::from_mm(stock_margin),
                    symmetric_xy: true,
                    top_offset_z: ParamLength::from_mm(2.0),
                    bottom_offset_z: ParamLength::from_mm(2.0),
                    sheet_thickness_z: ParamLength::from_mm(12.0),
                    round_increment_mm: None,
                },
            )
            .map_err(StepError::Execution)?;
            cap.stock_margin_updated = matches!(
                app.project().setups[0].stock,
                StockConfig::RelativeBox { ref side_pos_x, .. } if (side_pos_x.value_mm - stock_margin).abs() < 1e-6
            );
        }
        SetupInspectorTabParam::Heights => {
            app.set_setup_clearance_height_headless(0, HeightReference::StockTop, 18.0)
                .map_err(StepError::Execution)?;
            cap.height_clearance_updated =
                (app.project().setups[0].heights.clearance.offset.value_mm - 18.0).abs() < 1e-6;
        }
        SetupInspectorTabParam::FixturePlate => {
            for fix_idx in 0..app.project().setups[0].fixtures.len() {
                app.set_selected_fixture_idx(Some(fix_idx));
                let _ = pump_panel_and_assert_ascii_glyphs(
                    &ctx,
                    &format!("setup_fixture_editor_{fix_idx}"),
                    egui::vec2(480.0, 2200.0),
                    &mut ft,
                    2,
                    |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
                )?;
            }
            let plate_idx = app
                .add_fixture_plate_headless(0, FixturePlatePreset::default())
                .map_err(StepError::Execution)?;
            cap.fixture_plate_configured = app.project().setups[0]
                .fixtures
                .get(plate_idx)
                .is_some_and(|f| matches!(f.kind, chip_cam::FixtureKind::FixturePlate { .. }));
        }
        SetupInspectorTabParam::Rotary => {
            app.set_setup_rotary_headless(
                0,
                RotaryConfig {
                    mode: RotaryDriveMode::Simultaneous4Axis,
                    axis: RotaryAxisKind::YAxis,
                    ..RotaryConfig::default()
                },
            )
            .map_err(StepError::Execution)?;
            cap.rotary_axis_updated = app.project().setups[0].rotary.mode
                == RotaryDriveMode::Simultaneous4Axis
                && app.project().setups[0].rotary.axis == RotaryAxisKind::YAxis;
        }
        SetupInspectorTabParam::PartPlacement => {
            let model_id = app.project().setups[0]
                .part_placements
                .first()
                .map(|p| p.model_id.clone())
                .ok_or_else(|| StepError::Execution("missing part placement".to_string()))?;
            let mut new_pose = SetupModelTransform::IDENTITY;
            new_pose.translate_mm = [shift_x, 0.0, 0.0];
            let _ = app
                .set_setup_part_pose_headless(0, &model_id, None, Some(true), Some(new_pose))
                .map_err(StepError::Execution)?;
            cap.part_placement_updated = app.project().setups[0]
                .part_placements
                .first()
                .is_some_and(|p| (p.transform.translate_mm[0] - shift_x).abs() < 1e-6);
            let _ = pump_panel_and_assert_ascii_glyphs(
                &ctx,
                "setup_wcs_post_edit",
                egui::vec2(480.0, 2200.0),
                &mut ft,
                2,
                |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
            )?;
        }
    }

    world.gui_state.inspectors_modals.frame_time = ft;
    world.gui_state.inspectors_modals.setup_all_tabs = Some(cap);
    Ok(())
}

/// Pure read-only verifier for a single Setup Inspector tab configuration edit.
pub fn verify_setup_inspector_tab_capture(
    cap: &SetupAllTabsCapture,
    tab: SetupInspectorTabParam,
) -> Result<(), StepError> {
    let (req_tab, ok, label) = match tab {
        SetupInspectorTabParam::Stock => (SetupTab::Stock, cap.stock_margin_updated, "stock"),
        SetupInspectorTabParam::Heights => {
            (SetupTab::Heights, cap.height_clearance_updated, "heights")
        }
        SetupInspectorTabParam::FixturePlate => (
            SetupTab::Fixtures,
            cap.fixture_plate_configured,
            "fixture-plate",
        ),
        SetupInspectorTabParam::Rotary => (SetupTab::Rotary, cap.rotary_axis_updated, "rotary"),
        SetupInspectorTabParam::PartPlacement => {
            (SetupTab::Wcs, cap.part_placement_updated, "part-placement")
        }
    };
    if !cap.rendered_tabs.contains(&req_tab) {
        return Err(StepError::Assertion(format!(
            "missing SetupInspector tab {req_tab:?} for {label}"
        )));
    }
    if !ok {
        return Err(StepError::Assertion(format!(
            "Setup Inspector {label} edit did not persist: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_setup_all_tabs_capture(cap: &SetupAllTabsCapture) -> Result<(), StepError> {
    for tab in [
        SetupInspectorTabParam::Stock,
        SetupInspectorTabParam::Heights,
        SetupInspectorTabParam::FixturePlate,
        SetupInspectorTabParam::Rotary,
        SetupInspectorTabParam::PartPlacement,
    ] {
        verify_setup_inspector_tab_capture(cap, tab)?;
    }
    Ok(())
}

fn then_verify_setup_inspector_tab(
    world: &mut BddWorld,
    args: &crate::template::StepArgs,
) -> Result<(), StepError> {
    let tab: SetupInspectorTabParam = args.param("tab")?;
    let expected: SetupInspectorTabParam = args.param("expected")?;
    if tab != expected {
        return Err(StepError::Assertion(format!(
            "mismatched SetupInspectorTabParam: {tab:?} != {expected:?}"
        )));
    }
    let cap = world
        .gui_state
        .inspectors_modals
        .setup_all_tabs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("setup_all_tabs".to_string()))?;
    verify_setup_inspector_tab_capture(cap, tab)
}
