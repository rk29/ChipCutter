//! Desktop Operation, Setup, and Sketch Inspector plus Tool Library, Machine Manager,
//! Post-Processor, Settings, Project Properties, Workholding Wizards, and Mesh/Vector Import
//! modal BDD steps (`behavior/gui/inspectors_and_modals.feature`, `p44-m6`).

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
use chip_math::{DisplayUnit, ParamLength};
use chip_project::ProjectDocument;
use chip_tools::{
    CoolantMode, CutterGeometry, ProjectMaterialSelection, SpindleDirection, Tool, ToolId,
    default_starter_tool_library,
};

pub(super) mod deep_coverage;
mod modals;

use modals::*;
#[cfg(test)]
pub use modals::{
    verify_machine_post_modals_capture, verify_settings_and_props_capture,
    verify_sketch_authoring_capture, verify_tool_library_modal_capture,
    verify_wizards_and_imports_capture,
};

use super::workspace_gizmos;
use crate::{
    builders::gui_harness::{
        ModalStabilityReport, assert_no_exotic_glyphs, click_primary, find_text_rect,
        pump_panel_and_assert_ascii_glyphs, pump_ui_frame,
    },
    registry::{StepError, StepRegistry},
    steps::{
        cam_3d::MachinabilityAdvisorState,
        params::{GuiModalKind, InspectorTabKind, InspectorTargetKind},
    },
    template::StepArgs,
    world::BddWorld,
};

pub(super) static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Number of consecutive headless frames pumped for every modal layout-stability audit.
pub const MODAL_STABILITY_FRAMES: usize = 10;

/// Active `p44-m6` Undo restoration mode so `When I invoke undo` & `Then undo-restores the prior
/// project-state` dispatch cleanly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum P44M6UndoKind {
    Passes25d,
    Passes3dRotary,
    ToolLibrary,
    PartGizmo,
}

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
}

#[derive(Debug, Clone)]
pub struct MachinePostModalsCapture {
    pub machine_stability: Option<ModalStabilityReport>,
    pub post_stability: Option<ModalStabilityReport>,
    pub builtin_machine_readonly: bool,
    pub custom_machine_cloned_edited_deleted: bool,
    pub builtin_post_readonly: bool,
    pub custom_post_cloned_edited_deleted: bool,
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

/// Consolidated `p44-m6` Inspector & Modal scenario capture carried on [`super::GuiState`].
#[derive(Debug, Default)]
pub struct GuiInspectorsModalsCapture {
    pub frame_time: f64,
    pub undo_kind: Option<P44M6UndoKind>,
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
    // Shared parameterized templates (used across both GUI `.feature` files)
    reg.when_param(
        "I open the {modal:GuiModalKind} dialog in the desktop interface",
        when_open_gui_modal,
    );
    reg.when_template(
        "I inspect the {tab:InspectorTabKind} tab for the active {target:InspectorTargetKind}",
        when_inspect_gui_tab,
    );

    // Scenario 1: 2.5D & specialty pass tabs
    reg.given(
        "a workspace project containing 2.5D and specialty machining operations",
        given_workspace_project_25d_and_specialty,
    );
    reg.then(
        "editing 2.5D and specialty pass settings marks affected operations as needing regeneration",
        then_verify_passes_25d_and_specialty,
    );

    // Scenario 2: 3D surface & 4-axis rotary pass tabs
    reg.given(
        "a workspace project containing 3D surfacing and 4-axis rotary operations",
        given_workspace_project_3d_and_rotary,
    );
    reg.then(
        "editing 3D surface and 4-axis rotary pass settings updates the operation parameters cleanly",
        then_verify_passes_3d_and_rotary,
    );

    // Scenario 3: Shared Operation Inspector tabs + Machinability Advisor one-click fix
    reg.given(
        "a workspace project containing an operation with a machinability hazard",
        given_workspace_project_with_machinability_hazard,
    );
    reg.then(
        "every shared Operation Inspector tab renders stably and applying the one-click Machinability Advisor fix clears the cutting hazard",
        then_verify_op_shared_tabs_and_advisor,
    );

    // Scenario 4: Setup Inspector all tabs
    reg.given(
        "a workspace project configured for multi-part, fixture-plate, and rotary setup inspection",
        given_workspace_project_for_setup_all_tabs,
    );
    reg.then(
        "every Setup Inspector tab renders stably and applies stock, height, fixture, dowel-plate grid, rotary, and part-placement edits cleanly",
        then_verify_setup_all_tabs,
    );

    // Scenario 5: Tool Library Modal + Project Tool Inspector
    reg.then(
        "the Tool Library dialog supports creating, editing, cloning, and deleting cutters, managing material cutting presets, and importing a tool library",
        then_verify_tool_library_modal,
    );

    // Scenario 6: Machine Manager & Post Profile Inspector
    reg.then(
        "built-in machine and post-processor profiles remain read-only while custom cloned profiles can be edited and deleted cleanly",
        then_verify_machine_and_post_modals,
    );

    // Scenario 7: Settings & Project Properties
    reg.then(
        "switching dark and light themes, display units, preferences, and automation controls takes effect cleanly alongside updated project properties",
        then_verify_settings_and_project_properties,
    );

    // Scenario 8: Workholding wizards & Mesh/Vector import modals
    reg.then(
        "each workholding wizard dialog and mesh or vector import dialog validates settings and applies its result cleanly",
        then_verify_wizards_and_imports,
    );

    // Scenario 9: Sketch Inspector interactive authoring
    reg.then(
        "the Sketch Inspector authors snapped 2D entities, edits entity properties, and toggles construction geometry cleanly",
        then_verify_sketch_authoring,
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
    Tool {
        id: ToolId(id.to_string()),
        tool_number: number,
        length_offset_number: number,
        diameter_offset_number: number,
        name: name.to_string(),
        vendor: Some("ChipCutter BDD".to_string()),
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm,
        geometry,
        presets: Vec::new(),
    }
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

fn import_dome_mesh_into_app(app: &mut ChipCutterApp, tag: &str) -> Result<(), StepError> {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "chip_bdd_p44_m6_{tag}_{}_{seq}.stl",
        std::process::id()
    ));
    std::fs::write(&path, sample_sculpted_dome_stl_bytes())
        .map_err(|e| StepError::Execution(format!("write temp dome STL: {e}")))?;
    let res = app.import_mesh_headless(&path, None);
    let _ = std::fs::remove_file(&path);
    res.map_err(|e| StepError::Execution(format!("import_mesh_headless failed: {e}")))?;
    Ok(())
}

// ── Undo dispatch hook (invoked by `browser_and_undo::when_invoke_undo`) ─────────────────────────

pub(super) fn try_invoke_p44_m6_undo(world: &mut BddWorld) -> Option<Result<(), StepError>> {
    let kind = world.gui_state.inspectors_modals.undo_kind?;
    Some(match kind {
        P44M6UndoKind::Passes25d => {
            let Some(app) = world.gui_state.app.as_mut() else {
                return Some(Err(StepError::MissingState("app".to_string())));
            };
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
        P44M6UndoKind::Passes3dRotary => {
            let Some(app) = world.gui_state.app.as_mut() else {
                return Some(Err(StepError::MissingState("app".to_string())));
            };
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
        P44M6UndoKind::ToolLibrary => {
            let Some(app) = world.gui_state.app.as_mut() else {
                return Some(Err(StepError::MissingState("app".to_string())));
            };
            app.undo();
            if let Some(cap) = world.gui_state.inspectors_modals.tool_library.as_mut() {
                cap.project_tools_after_undo = app.project().tools.len();
            }
            Ok(())
        }
        P44M6UndoKind::PartGizmo => workspace_gizmos::invoke_part_gizmo_undo(world),
    })
}

pub(super) fn then_undo_restores_p44_m6_project_state(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let kind = world
        .gui_state
        .inspectors_modals
        .undo_kind
        .ok_or_else(|| StepError::MissingState("p44_m6 undo_kind".to_string()))?;
    match kind {
        P44M6UndoKind::Passes25d => {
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
        P44M6UndoKind::Passes3dRotary => {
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
        P44M6UndoKind::ToolLibrary => {
            let cap = world
                .gui_state
                .inspectors_modals
                .tool_library
                .as_ref()
                .ok_or_else(|| StepError::MissingState("tool_library".to_string()))?;
            if cap.project_tools_after_undo != cap.project_tools_before {
                return Err(StepError::Assertion(format!(
                    "Undo did not restore prior project tool count: before={}, after_embed={}, after_undo={}",
                    cap.project_tools_before,
                    cap.project_tools_after_embed,
                    cap.project_tools_after_undo
                )));
            }
            Ok(())
        }
        P44M6UndoKind::PartGizmo => Ok(()),
    }
}

// ── Shared Parameterized Dispatchers ─────────────────────────────────────────────────────────────

fn when_open_gui_modal(world: &mut BddWorld, modal: GuiModalKind) -> Result<(), StepError> {
    world.require_gui("when_open_gui_modal")?;
    match modal {
        GuiModalKind::ToolLibrary => handle_open_tool_library_modal(world),
        GuiModalKind::MachineManager => handle_open_machine_manager_modal(world),
        GuiModalKind::PostProfileInspector => handle_open_post_profile_inspector_modal(world),
        GuiModalKind::Settings => handle_open_settings_modal(world),
        GuiModalKind::ProjectProperties => handle_open_project_properties_modal(world),
        GuiModalKind::FlipJigWizard => handle_open_flip_jig_wizard_modal(world),
        GuiModalKind::FixturePlateWizard => handle_open_fixture_plate_wizard_modal(world),
        GuiModalKind::SoftJawWizard => handle_open_soft_jaw_wizard_modal(world),
        GuiModalKind::MeshImport => handle_open_mesh_import_modal(world),
        GuiModalKind::VectorImport => handle_open_vector_import_modal(world),
        GuiModalKind::CommandPalette
        | GuiModalKind::ShortcutsCheatsheet
        | GuiModalKind::About
        | GuiModalKind::WelcomeModal => workspace_gizmos::handle_open_workspace_modal(world, modal),
    }
}

fn when_inspect_gui_tab(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    world.require_gui("when_inspect_gui_tab")?;
    let tab: InspectorTabKind = args.param("tab")?;
    let target: InspectorTargetKind = args.param("target")?;
    match (tab, target) {
        (InspectorTabKind::Passes25dAndSpecialty, InspectorTargetKind::Operation) => {
            handle_inspect_passes_25d_and_specialty(world)
        }
        (InspectorTabKind::Passes3dAndRotary, InspectorTargetKind::Operation) => {
            handle_inspect_passes_3d_and_rotary(world)
        }
        (InspectorTabKind::OpSharedTabsAndAdvisor, InspectorTargetKind::Operation) => {
            handle_inspect_op_shared_tabs_and_advisor(world)
        }
        (InspectorTabKind::SetupAllTabs, InspectorTargetKind::Setup) => {
            handle_inspect_setup_all_tabs(world)
        }
        (InspectorTabKind::SketchAuthoring, InspectorTargetKind::Sketch) => {
            handle_inspect_sketch_authoring(world)
        }
        (InspectorTabKind::SimulationHud, InspectorTargetKind::Workspace)
        | (InspectorTabKind::GCodePreview, InspectorTargetKind::Workspace)
        | (InspectorTabKind::DiagnosticsLog, InspectorTargetKind::Workspace)
        | (InspectorTabKind::BackplotInspector, InspectorTargetKind::Backplot)
        | (InspectorTabKind::KeepoutInspector, InspectorTargetKind::KeepOutRegion) => {
            workspace_gizmos::handle_inspect_workspace_tab(world, tab, target)
        }
        _ => Err(StepError::InvalidParameter(format!(
            "incompatible inspector tab {:?} for target {:?}",
            tab, target
        ))),
    }
}

// ── Scenario 1: 2.5D & Specialty Operation Pass Tabs ─────────────────────────────────────────────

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

fn handle_inspect_passes_25d_and_specialty(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = require_app_and_ctx(world)?;
    let new_stepdown = world.rng.f64_step("p44m6_25d_stepdown_mm", 1.25, 3.5, 0.25);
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

    // Mutate Pocket2D pass stepdown with atomic Undo & Dirty invalidation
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

    // Re-render edited operation Passes tab to verify updated UI reflects Dirty status cleanly
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: edited_op_idx,
    });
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
    world.gui_state.inspectors_modals.undo_kind = Some(P44M6UndoKind::Passes25d);
    world.gui_state.inspectors_modals.passes_25d = Some(Passes25dCapture {
        rendered_kinds,
        edited_op_idx,
        stepdown_before_mm,
        stepdown_after_edit_mm,
        status_after_edit,
        stepdown_after_undo_mm: stepdown_after_edit_mm,
        status_after_undo: OperationStatus::Dirty,
    });
    world.cam_2d.expected_undo_check = Some(then_undo_restores_p44_m6_project_state);
    Ok(())
}

/// Pure Rule 4 verifier for Scenario 1 (`passes-25d-and-specialty`).
pub fn verify_passes_25d_capture(cap: &Passes25dCapture) -> Result<(), StepError> {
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

fn then_verify_passes_25d_and_specialty(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .passes_25d
        .as_ref()
        .ok_or_else(|| StepError::MissingState("passes_25d".to_string()))?;
    verify_passes_25d_capture(cap)
}

// ── Scenario 2: 3D Surface & 4-Axis Rotary Pass Tabs ─────────────────────────────────────────────

fn given_workspace_project_3d_and_rotary(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_workspace_project_3d_and_rotary")?;
    let _ctx = require_app_and_ctx(world)?;
    let suffix = world.rng.u32_range("p44m6_3d_suffix", 100, 999);
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    import_dome_mesh_into_app(app, "3d_rotary")?;
    app.project_mut().project_name = format!("3D & 4-Axis Rotary Suite {suffix}");
    let tool_ids = build_rich_specialty_tools(app.project_mut());
    let flat_id = tool_ids.first().cloned();

    let setup = app
        .project_mut()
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
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: 0,
    });
    Ok(())
}

fn handle_inspect_passes_3d_and_rotary(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = require_app_and_ctx(world)?;
    let new_stepover = world.rng.f64_step("p44m6_3d_stepover_mm", 0.35, 1.4, 0.15);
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

    // Mutate Parallel3D stepover with atomic Undo snapshot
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
    app.record_undo_snapshot("Edit 3D Stepover");
    let op_mut = &mut app.project_mut().setups[0].operations[edited_op_idx];
    if let StrategyParams::Parallel3D(ref mut p) = *op_mut.strategy_mut() {
        p.use_cusp_height = false;
        p.stepover = ParamLength::from_mm(adjusted);
    }
    op_mut.mark_dirty();
    let stepover_after_edit_mm = match op_mut.resolved_strategy() {
        StrategyParams::Parallel3D(p) => p.stepover.value_mm,
        _ => stepover_before_mm,
    };

    world.gui_state.inspectors_modals.frame_time = ft;
    world.gui_state.inspectors_modals.undo_kind = Some(P44M6UndoKind::Passes3dRotary);
    world.gui_state.inspectors_modals.passes_3d_rotary = Some(Passes3dRotaryCapture {
        rendered_kinds,
        edited_op_idx,
        stepover_before_mm,
        stepover_after_edit_mm,
        stepover_after_undo_mm: stepover_after_edit_mm,
    });
    world.cam_2d.expected_undo_check = Some(then_undo_restores_p44_m6_project_state);
    Ok(())
}

/// Pure Rule 4 verifier for Scenario 2 (`passes-3d-and-rotary`).
pub fn verify_passes_3d_rotary_capture(cap: &Passes3dRotaryCapture) -> Result<(), StepError> {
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
    if (cap.stepover_after_edit_mm - cap.stepover_before_mm).abs() < 1e-6 {
        return Err(StepError::Assertion(
            "editing 3D pass stepover did not update parameter".to_string(),
        ));
    }
    Ok(())
}

fn then_verify_passes_3d_and_rotary(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .passes_3d_rotary
        .as_ref()
        .ok_or_else(|| StepError::MissingState("passes_3d_rotary".to_string()))?;
    verify_passes_3d_rotary_capture(cap)
}

// ── Scenario 3: Shared Operation Inspector Tabs & Machinability Advisor One-Click Fix ────────────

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

    world.project = Some(project.clone());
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

fn handle_inspect_op_shared_tabs_and_advisor(world: &mut BddWorld) -> Result<(), StepError> {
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

    // On Tool tab, render and click the real "Apply Safe Fix" button in MachinabilityCard!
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
        rendered_tabs,
        advisor_had_hazard_before,
        advisor_button_found,
        fix_applied_via_ui,
        hazard_cleared_after_fix,
        undo_recorded_for_fix,
    });
    Ok(())
}

/// Pure Rule 4 verifier for Scenario 3 (`op-shared-tabs-and-advisor`).
pub fn verify_op_shared_advisor_capture(cap: &OpSharedAdvisorCapture) -> Result<(), StepError> {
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
    if !cap.advisor_had_hazard_before {
        return Err(StepError::Assertion(
            "expected Machinability Advisor to detect a hazard before one-click fix".to_string(),
        ));
    }
    if !cap.advisor_button_found || !cap.fix_applied_via_ui || !cap.undo_recorded_for_fix {
        return Err(StepError::Assertion(format!(
            "Machinability Advisor one-click fix button did not apply cleanly via UI: {cap:?}"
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

fn then_verify_op_shared_tabs_and_advisor(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .op_shared_advisor
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op_shared_advisor".to_string()))?;
    verify_op_shared_advisor_capture(cap)
}

// ── Scenario 4: Setup Inspector All Tabs ─────────────────────────────────────────────────────────

fn given_workspace_project_for_setup_all_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_workspace_project_for_setup_all_tabs")?;
    let _ctx = require_app_and_ctx(world)?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    import_dome_mesh_into_app(app, "setup_all_tabs")?;

    let primary_id = app
        .project()
        .primary_part_model()
        .map_or_else(|| "model_1".to_string(), |m| m.id.clone());

    let setup = app
        .project_mut()
        .setups
        .first_mut()
        .ok_or_else(|| StepError::Execution("missing setup".to_string()))?;
    setup.name = "Multi-Part Rotary Plate Setup".to_string();
    setup.fixtures = vec![
        FixtureBody::default_vise("fix_vise", "Kurt D688 Vise"),
        FixtureBody::default_fixture_plate(
            "fix_plate",
            "Saunders Plate",
            FixturePlatePreset::default(),
        ),
        FixtureBody::default_parallels("fix_par", "1-2-3 Parallels"),
    ];
    setup.rotary = RotaryConfig {
        mode: RotaryDriveMode::Indexed3Plus1,
        axis: RotaryAxisKind::XAxis,
        ..RotaryConfig::default()
    };
    setup.part_placements = vec![SetupPartPlacement {
        model_id: primary_id,
        body_index: None,
        body_name_hint: Some("Primary Dome".to_string()),
        included: true,
        transform: SetupModelTransform::IDENTITY,
    }];
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_selected_fixture_idx(Some(1));
    Ok(())
}

fn handle_inspect_setup_all_tabs(world: &mut BddWorld) -> Result<(), StepError> {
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

    let tabs = [
        SetupTab::Wcs,
        SetupTab::Stock,
        SetupTab::Heights,
        SetupTab::Fixtures,
        SetupTab::Rotary,
    ];
    let mut rendered_tabs = Vec::with_capacity(tabs.len());
    for tab in tabs {
        app.set_setup_tab(tab);
        let texts = pump_panel_and_assert_ascii_glyphs(
            &ctx,
            &format!("setup_tab_{tab:?}"),
            egui::vec2(480.0, 2200.0),
            &mut ft,
            3,
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
        )?;
        if texts.is_empty() {
            return Err(StepError::Assertion(format!(
                "SetupInspector tab {tab:?} rendered no text"
            )));
        }
        // Select every fixture item on Fixtures tab to exercise fixture_plate_editor & catalog editors
        if tab == SetupTab::Fixtures {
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
        }
        rendered_tabs.push(tab);
    }

    // Apply stock, height, fixture-plate grid, rotary, and part-placement edits
    app.record_undo_snapshot("Edit Setup Stock");
    app.project_mut().setups[0].stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(stock_margin),
        side_neg_x: ParamLength::from_mm(stock_margin),
        side_pos_y: ParamLength::from_mm(stock_margin),
        side_neg_y: ParamLength::from_mm(stock_margin),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(2.0),
        bottom_offset_z: ParamLength::from_mm(2.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    let stock_margin_updated = matches!(
        app.project().setups[0].stock,
        StockConfig::RelativeBox { ref side_pos_x, .. } if (side_pos_x.value_mm - stock_margin).abs() < 1e-6
    );

    app.record_undo_snapshot("Edit Setup Clearance");
    app.project_mut().setups[0].heights.clearance.reference = HeightReference::StockTop;
    app.project_mut().setups[0].heights.clearance.offset = ParamLength::from_mm(18.0);
    let height_clearance_updated =
        (app.project().setups[0].heights.clearance.offset.value_mm - 18.0).abs() < 1e-6;

    let plate_idx = app
        .add_fixture_plate_headless(0, FixturePlatePreset::default())
        .map_err(StepError::Execution)?;
    let fixture_plate_configured = app.project().setups[0]
        .fixtures
        .get(plate_idx)
        .is_some_and(|f| matches!(f.kind, chip_cam::FixtureKind::FixturePlate { .. }));

    app.record_undo_snapshot("Edit Setup Rotary");
    app.project_mut().setups[0].rotary = RotaryConfig {
        mode: RotaryDriveMode::Simultaneous4Axis,
        axis: RotaryAxisKind::YAxis,
        ..RotaryConfig::default()
    };
    let rotary_axis_updated = app.project().setups[0].rotary.mode
        == RotaryDriveMode::Simultaneous4Axis
        && app.project().setups[0].rotary.axis == RotaryAxisKind::YAxis;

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
    let part_placement_updated = app.project().setups[0]
        .part_placements
        .first()
        .is_some_and(|p| (p.transform.translate_mm[0] - shift_x).abs() < 1e-6);

    // Re-render WCS tab (which hosts PartPlacementsCard) after pose update
    app.set_setup_tab(SetupTab::Wcs);
    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "setup_wcs_post_edit",
        egui::vec2(480.0, 2200.0),
        &mut ft,
        2,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
    )?;
    deep_coverage::exercise_all_setup_variants_in_inspector(&ctx, app, &mut ft)?;

    world.gui_state.inspectors_modals.frame_time = ft;
    world.gui_state.inspectors_modals.setup_all_tabs = Some(SetupAllTabsCapture {
        rendered_tabs,
        stock_margin_updated,
        height_clearance_updated,
        fixture_plate_configured,
        rotary_axis_updated,
        part_placement_updated,
    });
    Ok(())
}

/// Pure Rule 4 verifier for Scenario 4 (`setup-all-tabs`).
pub fn verify_setup_all_tabs_capture(cap: &SetupAllTabsCapture) -> Result<(), StepError> {
    for req in [
        SetupTab::Wcs,
        SetupTab::Stock,
        SetupTab::Heights,
        SetupTab::Fixtures,
        SetupTab::Rotary,
    ] {
        if !cap.rendered_tabs.contains(&req) {
            return Err(StepError::Assertion(format!(
                "missing SetupInspector tab {req:?}"
            )));
        }
    }
    if !cap.stock_margin_updated
        || !cap.height_clearance_updated
        || !cap.fixture_plate_configured
        || !cap.rotary_axis_updated
        || !cap.part_placement_updated
    {
        return Err(StepError::Assertion(format!(
            "one or more Setup Inspector edits failed to apply cleanly: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_setup_all_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .setup_all_tabs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("setup_all_tabs".to_string()))?;
    verify_setup_all_tabs_capture(cap)
}
