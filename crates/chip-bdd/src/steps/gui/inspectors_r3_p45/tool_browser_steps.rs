//! Step bindings and pure read-only verifiers for
//! `behavior/gui/tool_library_and_browser_context_menus.feature`.

use super::invoke_r3;
use crate::{
    builders::gui_harness::verify_modal_stability_report,
    driver::{
        BrowserNonSetupMenusCapture, BrowserSetupOpsFixtureMenusCapture, GuiR3Outcome,
        GuiR3Request, ToolLibraryFiltersAndGuardCapture, ToolLibraryProfilesCapture,
    },
    registry::{StepError, StepRegistry},
    steps::params::{
        BrowserNodeMenuCategoryParam, BrowserSetupMenuCategoryParam, ToolLibraryScopeChoice,
    },
    template::StepArgs,
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── Tool Library Cutter Profiles & Undercut Templates ────────────────────────────────────────
    reg.when(
        "I create a custom cutter and cycle all 10 cutter profiles in the Tool Library dialog",
        when_tool_library_custom_and_profiles,
    );
    reg.when(
        "I create all 3 undercut starter templates and expand detail sections in the Tool Library dialog",
        when_tool_library_undercut_templates,
    );
    reg.then(
        "the Tool Library dialog stays within 1 px drift across 10 frames, toggles unit and spindle direction, and switches all 10 profiles",
        then_verify_tool_library_custom_and_profiles,
    );
    reg.then(
        "the Tool Library dialog stays within 1 px drift across 10 frames and creates all 3 undercut starter templates",
        then_verify_tool_library_undercut_templates,
    );

    // ── Tool Library Scopes, Search, Cloning, Presets & In-Use Delete Guard ──────────────────────
    reg.given(
        "the workspace contains an operation referencing a custom cutter in the tool library",
        given_in_use_custom_cutter_workspace,
    );
    reg.when_param(
        "I switch the Tool Library scope filter to {scope:ToolLibraryScopeChoice}",
        when_tool_library_switch_scope,
    );
    reg.then_template(
        "the Tool Library activates the {scope:ToolLibraryScopeChoice} scope filter pill",
        then_verify_tool_library_scope_activated,
    );
    reg.when(
        "I search for an unmatched tool, clear the filter, and switch the active machine in the Tool Library dialog",
        when_tool_library_search_and_machine_scope,
    );
    reg.when(
        "I clone and duplicate a built-in cutter and generate, edit, and delete material presets in the Tool Library dialog",
        when_tool_library_clone_and_presets,
    );
    reg.when(
        "I sync a cloned cutter into an active operation and test Cancel then Confirm deletion in the Tool Library dialog",
        when_tool_library_in_use_delete_guard,
    );
    reg.then(
        "the Tool Library dialog stays within 1 px drift across 10 frames, clears the search query, and switches the active machine",
        then_verify_tool_library_search_and_machine_scope,
    );
    reg.then(
        "cloning and duplicating increment global tool count and presets are added, generated, edited, and deleted",
        then_verify_tool_library_clone_and_presets,
    );
    reg.then(
        "Cancel preserves the global cutter and Confirm removes it from global tools while keeping the embedded project copy",
        then_verify_tool_library_in_use_delete_guard,
    );

    // ── Project Browser Context Menus & Standalone Undo ──────────────────────────────────────────
    reg.given(
        "the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools",
        given_full_browser_hierarchy_workspace,
    );
    reg.given(
        "a duplicated fixture has been deleted via the Project Browser context menu",
        given_duplicated_fixture_deleted_for_undo,
    );
    reg.when_template(
        "I invoke Project Browser context menu actions on the {category:BrowserNodeMenuCategoryParam} node",
        when_browser_non_setup_category,
    );
    reg.then_template(
        "the {category:BrowserNodeMenuCategoryParam} Project Browser context menu updates project state with 0 exotic glyphs",
        then_verify_browser_non_setup_category,
    );
    reg.when_template(
        "I invoke Project Browser context menu actions on the {category:BrowserSetupMenuCategoryParam} hierarchy",
        when_browser_setup_category,
    );
    reg.then_template(
        "the {category:BrowserSetupMenuCategoryParam} Project Browser context menu applies every action with 0 exotic glyphs",
        then_verify_browser_setup_category,
    );
    reg.then(
        "the deleted fixture is restored in the active setup",
        then_verify_browser_fixture_delete_undo,
    );
}

// ── Given / When Implementations ─────────────────────────────────────────────────────────────────

fn when_tool_library_custom_and_profiles(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::ToolLibraryCustomAndAllProfiles)? {
        GuiR3Outcome::ToolLibraryProfiles(cap) => {
            world.gui_state.inspectors_r3_p45.tool_library_profiles = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for tool library profiles: {other:?}"
        ))),
    }
}

fn when_tool_library_undercut_templates(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::ToolLibraryUndercutTemplates)? {
        GuiR3Outcome::ToolLibraryProfiles(cap) => {
            world.gui_state.inspectors_r3_p45.tool_library_profiles = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for tool library undercut templates: {other:?}"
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

fn dispatch_tl_guard(world: &mut BddWorld, req: GuiR3Request) -> Result<(), StepError> {
    match invoke_r3(world, req)? {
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
            "unexpected r3 outcome for tool library filters/guard: {other:?}"
        ))),
    }
}

fn when_tool_library_search_and_machine_scope(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_tl_guard(world, GuiR3Request::ToolLibrarySearchAndMachineScope)
}

fn when_tool_library_clone_and_presets(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_tl_guard(world, GuiR3Request::ToolLibraryCloneAndPresets)
}

fn when_tool_library_in_use_delete_guard(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_tl_guard(world, GuiR3Request::ToolLibraryInUseDeleteGuard)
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

fn undo_browser_fixture_delete(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let before_undo = app.project().setups[0].fixtures.len();
    let undone = app.undo_headless();
    let after_undo = app.project().setups[0].fixtures.len();
    if let Some(cap) = world
        .gui_state
        .inspectors_r3_p45
        .browser_setup_ops_fixture_menus
        .as_mut()
    {
        cap.undo_restored_browser_mutation = undone && after_undo == before_undo + 1;
    }
    Ok(())
}

fn given_duplicated_fixture_deleted_for_undo(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(world, GuiR3Request::BrowserDeleteDuplicatedFixtureForUndo)? {
        GuiR3Outcome::BrowserSetupOpsFixtureMenus(cap) => {
            world
                .gui_state
                .inspectors_r3_p45
                .browser_setup_ops_fixture_menus = Some(cap);
            world.gui_state.inspectors_modals.undo_hook = Some(undo_browser_fixture_delete);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for fixture delete undo setup: {other:?}"
        ))),
    }
}

fn when_browser_non_setup_category(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let category: BrowserNodeMenuCategoryParam = args.param("category")?;
    match invoke_r3(
        world,
        GuiR3Request::BrowserNonSetupMenuCategory { category },
    )? {
        GuiR3Outcome::BrowserNonSetupMenus(cap) => {
            world.gui_state.inspectors_r3_p45.browser_non_setup_menus = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for browser non-setup menu {category:?}: {other:?}"
        ))),
    }
}

fn when_browser_setup_category(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let category: BrowserSetupMenuCategoryParam = args.param("category")?;
    match invoke_r3(world, GuiR3Request::BrowserSetupMenuCategory { category })? {
        GuiR3Outcome::BrowserSetupOpsFixtureMenus(cap) => {
            world
                .gui_state
                .inspectors_r3_p45
                .browser_setup_ops_fixture_menus = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for browser setup menu {category:?}: {other:?}"
        ))),
    }
}

// ── Pure Read-Only Verifiers ─────────────────────────────────────────────────────────────────────

/// Pure read-only verifier for Tool Library custom cutter & 10 profile switches.
pub fn verify_tool_library_custom_and_profiles(
    cap: &ToolLibraryProfilesCapture,
) -> Result<(), StepError> {
    verify_modal_stability_report("tool_library_profiles", &cap.modal_stability)?;
    if !cap.custom_cutter_created
        || cap.profiles_switched_count < 10
        || !cap.unit_and_spindle_dir_toggled
        || !cap.thread_mill_sync_clicked
    {
        return Err(StepError::Assertion(format!(
            "Tool Library custom/profiles verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Tool Library undercut starter templates.
pub fn verify_tool_library_undercut_templates(
    cap: &ToolLibraryProfilesCapture,
) -> Result<(), StepError> {
    verify_modal_stability_report("tool_library_undercuts", &cap.modal_stability)?;
    if cap.undercut_templates_created < 3 {
        return Err(StepError::Assertion(format!(
            "Tool Library undercut starter templates verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_tool_library_profiles(cap: &ToolLibraryProfilesCapture) -> Result<(), StepError> {
    verify_tool_library_custom_and_profiles(cap)?;
    verify_tool_library_undercut_templates(cap)
}

fn then_verify_tool_library_custom_and_profiles(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .tool_library_profiles
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tool_library_profiles".to_string()))?;
    verify_tool_library_custom_and_profiles(cap)
}

fn then_verify_tool_library_undercut_templates(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .tool_library_profiles
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tool_library_profiles".to_string()))?;
    verify_tool_library_undercut_templates(cap)
}

fn then_verify_tool_library_scope_activated(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let scope: ToolLibraryScopeChoice = args.param("scope")?;
    if !world
        .gui_state
        .inspectors_r3_p45
        .tool_library_scopes_switched
        .contains(&scope)
    {
        return Err(StepError::Assertion(format!(
            "Tool Library scope filter {scope:?} was not activated"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Tool Library search filter clear & machine scope switch.
pub fn verify_tool_library_search_and_machine_scope(
    cap: &ToolLibraryFiltersAndGuardCapture,
) -> Result<(), StepError> {
    verify_modal_stability_report("tool_library_search_machine", &cap.modal_stability)?;
    if !cap.search_and_clear_filter_worked || !cap.machine_scope_switched {
        return Err(StepError::Assertion(format!(
            "Tool Library search/machine scope verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Tool Library clone, duplicate, and material preset CRUD.
pub fn verify_tool_library_clone_and_presets(
    cap: &ToolLibraryFiltersAndGuardCapture,
) -> Result<(), StepError> {
    verify_modal_stability_report("tool_library_clone_presets", &cap.modal_stability)?;
    if !cap.builtin_cloned_and_duplicated || !cap.presets_generated_edited_and_deleted {
        return Err(StepError::Assertion(format!(
            "Tool Library clone/presets verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Tool Library sync + in-use delete confirmation guard.
pub fn verify_tool_library_in_use_delete_guard(
    cap: &ToolLibraryFiltersAndGuardCapture,
) -> Result<(), StepError> {
    verify_modal_stability_report("tool_library_delete_guard", &cap.modal_stability)?;
    if !cap.synced_into_project || !cap.in_use_delete_guard_cancel_and_confirm_worked {
        return Err(StepError::Assertion(format!(
            "Tool Library in-use delete guard verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_tool_library_filters_and_guard(
    cap: &ToolLibraryFiltersAndGuardCapture,
) -> Result<(), StepError> {
    verify_tool_library_search_and_machine_scope(cap)?;
    verify_tool_library_clone_and_presets(cap)?;
    verify_tool_library_in_use_delete_guard(cap)?;
    if cap.scopes_exercised.len() < 3 {
        return Err(StepError::Assertion(format!(
            "Tool Library expected >= 3 scope filters exercised, got {}",
            cap.scopes_exercised.len()
        )));
    }
    Ok(())
}

fn then_verify_tool_library_search_and_machine_scope(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .tool_library_filters_guard
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tool_library_filters_guard".to_string()))?;
    verify_tool_library_search_and_machine_scope(cap)
}

fn then_verify_tool_library_clone_and_presets(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .tool_library_filters_guard
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tool_library_filters_guard".to_string()))?;
    verify_tool_library_clone_and_presets(cap)
}

fn then_verify_tool_library_in_use_delete_guard(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .tool_library_filters_guard
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tool_library_filters_guard".to_string()))?;
    verify_tool_library_in_use_delete_guard(cap)
}

/// Pure read-only verifier for a single non-setup Project Browser context menu node category.
pub fn verify_browser_non_setup_category(
    cap: &BrowserNonSetupMenusCapture,
    category: BrowserNodeMenuCategoryParam,
) -> Result<(), StepError> {
    let ok = match category {
        BrowserNodeMenuCategoryParam::ProjectRoot => {
            cap.root_added_setup_sketch_keepout
                && cap.root_opened_props_and_tools_modals
                && cap.root_collapse_and_expand_worked
        }
        BrowserNodeMenuCategoryParam::Model => cap.model_properties_focused,
        BrowserNodeMenuCategoryParam::SketchEntity => {
            cap.sketch_entity_added_toggled_duplicated_deleted
        }
        BrowserNodeMenuCategoryParam::Sketch => cap.sketch_visibility_duplicated_deleted,
        BrowserNodeMenuCategoryParam::KeepOut => cap.keepout_suppressed_applied_duplicated_deleted,
        BrowserNodeMenuCategoryParam::Tools => cap.tools_edited_and_unused_pruned,
    };
    if !ok || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Project Browser {category:?} context menu verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_browser_non_setup_menus(cap: &BrowserNonSetupMenusCapture) -> Result<(), StepError> {
    for cat in [
        BrowserNodeMenuCategoryParam::ProjectRoot,
        BrowserNodeMenuCategoryParam::Model,
        BrowserNodeMenuCategoryParam::SketchEntity,
        BrowserNodeMenuCategoryParam::Sketch,
        BrowserNodeMenuCategoryParam::KeepOut,
        BrowserNodeMenuCategoryParam::Tools,
    ] {
        verify_browser_non_setup_category(cap, cat)?;
    }
    if cap.frames_audited < 10 {
        return Err(StepError::Assertion(format!(
            "Project Browser non-setup frames_audited too low: {}",
            cap.frames_audited
        )));
    }
    Ok(())
}

fn then_verify_browser_non_setup_category(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let category: BrowserNodeMenuCategoryParam = args.param("category")?;
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .browser_non_setup_menus
        .as_ref()
        .ok_or_else(|| StepError::MissingState("browser_non_setup_menus".to_string()))?;
    verify_browser_non_setup_category(cap, category)
}

/// Pure read-only verifier for a single setup-hierarchy Project Browser context menu category.
pub fn verify_browser_setup_category(
    cap: &BrowserSetupOpsFixtureMenusCapture,
    category: BrowserSetupMenuCategoryParam,
) -> Result<(), StepError> {
    let ok = match category {
        BrowserSetupMenuCategoryParam::SetupsAndAdd => {
            cap.setups_folder_added_setup
                && cap.setup_activated_aligned_duplicated_reordered_deleted
                && cap.setup_added_ops_across_categories >= 4
                && cap.setup_added_fixtures_plate_and_rotary >= 3
        }
        BrowserSetupMenuCategoryParam::Operation => {
            cap.operation_visibility_suppress_dup_reorder_delete_worked
        }
        BrowserSetupMenuCategoryParam::Fixture => cap.fixture_suppress_dup_reorder_delete_worked,
    };
    if !ok || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "Project Browser {category:?} context menu verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for standalone Undo of a Project Browser fixture deletion.
pub fn verify_browser_fixture_delete_undo(
    cap: &BrowserSetupOpsFixtureMenusCapture,
) -> Result<(), StepError> {
    if !cap.fixture_suppress_dup_reorder_delete_worked || !cap.undo_restored_browser_mutation {
        return Err(StepError::Assertion(format!(
            "Project Browser fixture deletion Undo verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_browser_setup_ops_fixture_menus(
    cap: &BrowserSetupOpsFixtureMenusCapture,
) -> Result<(), StepError> {
    for cat in [
        BrowserSetupMenuCategoryParam::SetupsAndAdd,
        BrowserSetupMenuCategoryParam::Operation,
        BrowserSetupMenuCategoryParam::Fixture,
    ] {
        verify_browser_setup_category(cap, cat)?;
    }
    verify_browser_fixture_delete_undo(cap)?;
    if cap.frames_audited < 10 {
        return Err(StepError::Assertion(format!(
            "Project Browser setup/op/fixture frames_audited too low: {}",
            cap.frames_audited
        )));
    }
    Ok(())
}

fn then_verify_browser_setup_category(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let category: BrowserSetupMenuCategoryParam = args.param("category")?;
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .browser_setup_ops_fixture_menus
        .as_ref()
        .ok_or_else(|| StepError::MissingState("browser_setup_ops_fixture_menus".to_string()))?;
    verify_browser_setup_category(cap, category)
}

fn then_verify_browser_fixture_delete_undo(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_r3_p45
        .browser_setup_ops_fixture_menus
        .as_ref()
        .ok_or_else(|| StepError::MissingState("browser_setup_ops_fixture_menus".to_string()))?;
    verify_browser_fixture_delete_undo(cap)
}
