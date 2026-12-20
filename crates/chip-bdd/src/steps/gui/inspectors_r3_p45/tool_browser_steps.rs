//! Step bindings and pure the reusable step-library rule verifiers for
//! `behavior/gui/tool_library_and_browser_context_menus.feature`.

use super::invoke_r3;
use crate::{
    builders::gui_harness::verify_modal_stability_report,
    driver::{
        BrowserNonSetupMenusCapture, BrowserSetupOpsFixtureMenusCapture, GuiR3Outcome,
        GuiR3Request, ToolLibraryFiltersAndGuardCapture, ToolLibraryProfilesCapture,
    },
    registry::{StepError, StepRegistry},
    steps::params::ToolLibraryScopeChoice,
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── Scenario 1: Tool Library All Cutter Profiles & 2D Schematics ─────────────────────────────
    reg.when(
        "I create a custom cutter and cycle through every cutter geometry profile and undercut starter template in the Tool Library dialog",
        when_tool_library_all_profiles,
    );
    reg.then(
        "the Tool Library dialog renders geometry controls and 2D cutter schematics cleanly for every cutter profile with stable layout",
        then_verify_tool_library_profiles,
    );

    // ── Scenario 2: Tool Library Filters, Presets, Sync & In-Use Delete Guard ────────────────────
    reg.given(
        "the workspace contains an operation referencing a custom cutter in the tool library",
        given_in_use_custom_cutter_workspace,
    );
    reg.when_param(
        "I switch the Tool Library scope filter to {scope:ToolLibraryScopeChoice}",
        when_tool_library_switch_scope,
    );
    reg.when(
        "I search tools, clone a built-in cutter, manage material presets, sync into the project, and confirm deleting an in-use cutter in the Tool Library dialog",
        when_tool_library_filters_and_guard,
    );
    reg.then(
        "the Tool Library filters, preset generator, project sync, and in-use deletion confirmation behave accurately with stable layout",
        then_verify_tool_library_filters_and_guard,
    );

    // ── Scenarios 3 & 4: Project Browser Context Menus ───────────────────────────────────────────
    reg.given(
        "the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools",
        given_full_browser_hierarchy_workspace,
    );
    reg.when(
        "I invoke Project Browser context menu actions across project root, models, sketches, sketch entities, keep-out regions, and tools",
        when_browser_non_setup_context_menus,
    );
    reg.then(
        "each Project Browser context menu action updates the project or triggers the expected workspace command cleanly",
        then_verify_browser_non_setup_menus,
    );

    reg.when(
        "I invoke Project Browser context menu actions across setups, operations, and fixtures",
        when_browser_setup_ops_fixture_menus,
    );
    reg.then(
        "Setup, Operation, and Fixture context menu actions add, suppress, hide, reorder, duplicate, and delete items accurately with Undo support",
        then_verify_browser_setup_ops_fixture_menus,
    );
}

// ── Given / When Implementations ─────────────────────────────────────────────────────────────────

fn when_tool_library_all_profiles(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(
        world,
        GuiR3Request::ToolLibraryAllCutterProfilesAndSchematics,
    )? {
        GuiR3Outcome::ToolLibraryProfiles(cap) => {
            world.gui_state.inspectors_r3_p45.tool_library_profiles = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for tool library profiles: {other:?}"
        ))),
    }
}

fn given_in_use_custom_cutter_workspace(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("p45_r3_tl_guard_suffix", 100, 999);
    let _ = invoke_r3(
        world,
        GuiR3Request::PrepareInUseCustomCutterWorkspace { suffix },
    )?;
    world
        .gui_state
        .inspectors_r3_p45
        .tool_library_scopes_switched
        .clear();
    world.gui_state.inspectors_r3_p45.tool_library_filters_guard = None;
    Ok(())
}

fn when_tool_library_switch_scope(
    world: &mut BddWorld,
    scope: ToolLibraryScopeChoice,
) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::ToolLibrarySwitchScope { scope })? {
        GuiR3Outcome::ToolLibraryScopeSwitched(actual) => {
            world
                .gui_state
                .inspectors_r3_p45
                .tool_library_scopes_switched
                .push(actual);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for tool library scope switch: {other:?}"
        ))),
    }
}

fn when_tool_library_filters_and_guard(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::ToolLibraryPresetsSyncAndDeleteGuard)? {
        GuiR3Outcome::ToolLibraryFiltersAndGuard(mut cap) => {
            cap.scopes_exercised = world
                .gui_state
                .inspectors_r3_p45
                .tool_library_scopes_switched
                .clone();
            world.gui_state.inspectors_r3_p45.tool_library_filters_guard = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for tool library filters & guard: {other:?}"
        ))),
    }
}

fn given_full_browser_hierarchy_workspace(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("p45_r3_browser_suffix", 100, 999);
    let _ = invoke_r3(
        world,
        GuiR3Request::PrepareFullBrowserHierarchyWorkspace { suffix },
    )?;
    world.gui_state.inspectors_r3_p45.browser_non_setup_menus = None;
    world
        .gui_state
        .inspectors_r3_p45
        .browser_setup_ops_fixture_menus = None;
    Ok(())
}

fn when_browser_non_setup_context_menus(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(
        world,
        GuiR3Request::BrowserContextMenusRootModelsSketchesKeepOutsTools,
    )? {
        GuiR3Outcome::BrowserNonSetupMenus(cap) => {
            world.gui_state.inspectors_r3_p45.browser_non_setup_menus = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for browser non-setup menus: {other:?}"
        ))),
    }
}

fn when_browser_setup_ops_fixture_menus(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::BrowserContextMenusSetupsOpsFixtures)? {
        GuiR3Outcome::BrowserSetupOpsFixtureMenus(cap) => {
            world
                .gui_state
                .inspectors_r3_p45
                .browser_setup_ops_fixture_menus = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for browser setup/ops/fixture menus: {other:?}"
        ))),
    }
}

// ── Pure the reusable step-library rule Verifiers ────────────────────────────────────────────────────────────────────────

/// Pure read-only verifier for Tool Library all-cutter-profiles & schematics scenario.
pub fn verify_tool_library_profiles(cap: &ToolLibraryProfilesCapture) -> Result<(), StepError> {
    verify_modal_stability_report("tool_library_profiles", &cap.modal_stability)?;
    if !cap.custom_cutter_created
        || cap.profiles_switched_count < 10
        || cap.undercut_templates_created < 3
        || !cap.unit_and_spindle_dir_toggled
        || !cap.thread_mill_sync_clicked
    {
        return Err(StepError::Assertion(format!(
            "Tool Library cutter profiles verification failed: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_tool_library_profiles(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .tool_library_profiles
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tool_library_profiles".to_string()))?;
    verify_tool_library_profiles(cap)
}

/// Pure read-only verifier for Tool Library filters, presets, sync & in-use delete guard scenario.
pub fn verify_tool_library_filters_and_guard(
    cap: &ToolLibraryFiltersAndGuardCapture,
) -> Result<(), StepError> {
    verify_modal_stability_report("tool_library_filters_guard", &cap.modal_stability)?;
    if cap.scopes_exercised.len() < 3
        || !cap.search_and_clear_filter_worked
        || !cap.machine_scope_switched
        || !cap.builtin_cloned_and_duplicated
        || !cap.presets_generated_edited_and_deleted
        || !cap.synced_into_project
        || !cap.in_use_delete_guard_cancel_and_confirm_worked
    {
        return Err(StepError::Assertion(format!(
            "Tool Library filters & delete guard verification failed: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_tool_library_filters_and_guard(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .tool_library_filters_guard
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tool_library_filters_guard".to_string()))?;
    verify_tool_library_filters_and_guard(cap)
}

/// Pure read-only verifier for Project Browser context menus across root/models/sketches/keep-outs/tools.
pub fn verify_browser_non_setup_menus(cap: &BrowserNonSetupMenusCapture) -> Result<(), StepError> {
    if !cap.root_added_setup_sketch_keepout
        || !cap.root_opened_props_and_tools_modals
        || !cap.root_collapse_and_expand_worked
        || !cap.model_properties_focused
        || !cap.sketch_entity_added_toggled_duplicated_deleted
        || !cap.sketch_visibility_duplicated_deleted
        || !cap.keepout_suppressed_applied_duplicated_deleted
        || !cap.tools_edited_and_unused_pruned
        || cap.frames_audited < 10
    {
        return Err(StepError::Assertion(format!(
            "Project Browser non-setup context menus verification failed: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_browser_non_setup_menus(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .browser_non_setup_menus
        .as_ref()
        .ok_or_else(|| StepError::MissingState("browser_non_setup_menus".to_string()))?;
    verify_browser_non_setup_menus(cap)
}

/// Pure read-only verifier for Project Browser context menus across setups, operations, and fixtures.
pub fn verify_browser_setup_ops_fixture_menus(
    cap: &BrowserSetupOpsFixtureMenusCapture,
) -> Result<(), StepError> {
    if !cap.setups_folder_added_setup
        || !cap.setup_activated_aligned_duplicated_reordered_deleted
        || cap.setup_added_ops_across_categories < 4
        || cap.setup_added_fixtures_plate_and_rotary < 3
        || !cap.operation_visibility_suppress_dup_reorder_delete_worked
        || !cap.fixture_suppress_dup_reorder_delete_worked
        || !cap.undo_restored_browser_mutation
        || cap.frames_audited < 10
    {
        return Err(StepError::Assertion(format!(
            "Project Browser setup/op/fixture context menus verification failed: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_browser_setup_ops_fixture_menus(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .browser_setup_ops_fixture_menus
        .as_ref()
        .ok_or_else(|| StepError::MissingState("browser_setup_ops_fixture_menus".to_string()))?;
    verify_browser_setup_ops_fixture_menus(cap)
}
