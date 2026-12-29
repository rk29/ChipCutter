//! Step bindings and pure read-only verifiers for
//! `behavior/gui/tool_library_and_browser_context_menus.feature`.

use super::invoke_r3;
use crate::{
    builders::gui_harness::verify_modal_stability_report,
    driver::{
        BrowserNonSetupMenusCapture, BrowserSetupOpsFixtureMenusCapture,
        GuiInspectorCoverageOutcome, GuiInspectorCoverageRequest,
        ToolLibraryFiltersAndGuardCapture, ToolLibraryProfilesCapture,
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
        "the Tool Library dialog stays within 1 px drift across 10 frames",
        then_verify_tool_library_modal_stability,
    );
    reg.then(
        "the custom cutter switches to inch units, CCW spindle direction, and all 10 profiles",
        then_verify_tool_library_custom_and_profiles,
    );
    reg.then(
        "all 3 undercut starter templates are created in the Tool Library",
        then_verify_tool_library_undercut_templates,
    );

    // ── Tool Library Scopes, Search, Cloning, Presets & In-Use Delete Guard ──────────────────────
    reg.given(
        "the workspace contains an operation referencing a custom cutter in the tool library",
        given_in_use_custom_cutter_workspace,
    );
    reg.given(
        "an unmatched search query is active in the Tool Library dialog",
        given_tool_library_unmatched_search_active,
    );
    reg.given(
        "a built-in cutter has been cloned to My Tools in the Tool Library dialog",
        given_tool_library_builtin_cloned,
    );
    reg.given(
        "a custom cutter with generated material presets is selected in the Tool Library dialog",
        given_tool_library_custom_with_presets,
    );
    reg.given(
        "a cloned custom cutter is synced and referenced by the active operation",
        given_tool_library_synced_in_use_cutter,
    );
    reg.when_param(
        "I switch the Tool Library scope filter to {scope:ToolLibraryScopeChoice}",
        when_tool_library_switch_scope,
    );
    reg.when(
        "I enter an unmatched search query in the Tool Library dialog",
        when_tool_library_search_unmatched,
    );
    reg.when(
        "I click Clear filter in the Tool Library dialog",
        when_tool_library_clear_search_filter,
    );
    reg.when(
        "I switch the active machine in the Tool Library dialog",
        when_tool_library_switch_machine_scope,
    );
    reg.when(
        "I clone a built-in cutter to My Tools in the Tool Library dialog",
        when_tool_library_clone_builtin,
    );
    reg.when(
        "I duplicate the selected custom cutter in the Tool Library dialog",
        when_tool_library_duplicate_selected,
    );
    reg.when(
        "I add, generate, and edit material presets in the Tool Library dialog",
        when_tool_library_add_generate_edit_presets,
    );
    reg.when(
        "I delete the active material preset in the Tool Library dialog",
        when_tool_library_delete_preset,
    );
    reg.when(
        "I request Delete Tool and choose Cancel in the Tool Library dialog",
        when_tool_library_cancel_in_use_delete,
    );
    reg.when(
        "I request Delete Tool and choose Confirm Delete Tool in the Tool Library dialog",
        when_tool_library_confirm_in_use_delete,
    );
    reg.then_template(
        "the Tool Library activates the {scope:ToolLibraryScopeChoice} scope filter pill",
        then_verify_tool_library_scope_activated,
    );
    reg.then(
        "the Tool Library displays the No matching tools state",
        then_verify_tool_library_no_matching_tools,
    );
    reg.then(
        "the Tool Library search query is empty",
        then_verify_tool_library_search_query_empty,
    );
    reg.then(
        "the active machine changes to the selected profile",
        then_verify_tool_library_machine_scope_switched,
    );
    reg.then(
        "the global tool count increases by 1 in the Tool Library",
        then_verify_tool_library_global_count_increased,
    );
    reg.then(
        "the selected cutter gains at least 2 material presets",
        then_verify_tool_library_presets_gained,
    );
    reg.then(
        "the active material preset has Mist coolant and Optimal Load enabled",
        then_verify_tool_library_preset_mist_and_optimal_load,
    );
    reg.then(
        "the selected cutter preset count decreases by 1",
        then_verify_tool_library_preset_count_decreased,
    );
    reg.then(
        "the Tool Library displays the in-use cutter confirmation prompt",
        then_verify_tool_library_in_use_confirm_prompt,
    );
    reg.then(
        "the in-use custom cutter remains in the global tool library",
        then_verify_tool_library_in_use_remains_global,
    );
    reg.then(
        "the in-use custom cutter is absent from the global tool library",
        then_verify_tool_library_in_use_absent_global,
    );
    reg.then(
        "the embedded project copy of the custom cutter is retained",
        then_verify_tool_library_embedded_copy_retained,
    );

    // ── Project Browser Context Menus & Standalone Undo ──────────────────────────────────────────
    reg.given(
        "the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools",
        given_full_browser_hierarchy_workspace,
    );
    reg.given(
        "LayoutSketchA is hidden via the Project Browser context menu",
        given_browser_sketch_hidden,
    );
    reg.given(
        "LayoutSketchA has been duplicated via the Project Browser context menu",
        given_browser_sketch_duplicated,
    );
    reg.given(
        "ClampKeepOutA is suppressed via the Project Browser context menu",
        given_browser_keepout_suppressed,
    );
    reg.given(
        "ClampKeepOutA has been duplicated via the Project Browser context menu",
        given_browser_keepout_duplicated,
    );
    reg.given(
        "SetupAlpha has been duplicated via the Project Browser context menu",
        given_browser_setup_duplicated,
    );
    reg.given(
        "FaceOpAlpha is hidden and suppressed via the Project Browser context menu",
        given_browser_op_hidden_suppressed,
    );
    reg.given(
        "FaceOpAlpha has been duplicated via the Project Browser context menu",
        given_browser_op_duplicated,
    );
    reg.given(
        "ToeClampAlpha is suppressed via the Project Browser context menu",
        given_browser_fixture_suppressed,
    );
    reg.given(
        "ToeClampAlpha has been duplicated via the Project Browser context menu",
        given_browser_fixture_duplicated,
    );
    reg.given(
        "a duplicated fixture has been deleted via the Project Browser context menu",
        given_duplicated_fixture_deleted_for_undo,
    );
    reg.when_template(
        "I invoke Project Browser context menu actions on the {category:BrowserNodeMenuCategoryParam} node",
        when_browser_non_setup_category,
    );
    reg.when(
        "I delete HoleCircB via the Project Browser context menu",
        when_browser_delete_sketch_entity,
    );
    reg.when(
        "I show LayoutSketchA via the Project Browser context menu",
        when_browser_show_sketch,
    );
    reg.when(
        "I delete the duplicated sketch via the Project Browser context menu",
        when_browser_delete_duplicated_sketch,
    );
    reg.when(
        "I unsuppress ClampKeepOutA via the Project Browser context menu",
        when_browser_unsuppress_keepout,
    );
    reg.when(
        "I delete the duplicated keep-out via the Project Browser context menu",
        when_browser_delete_duplicated_keepout,
    );
    reg.when_template(
        "I invoke Project Browser context menu actions on the {category:BrowserSetupMenuCategoryParam} hierarchy",
        when_browser_setup_category,
    );
    reg.when(
        "I delete the duplicated setup via the Project Browser context menu",
        when_browser_delete_duplicated_setup,
    );
    reg.when(
        "I show path and unsuppress FaceOpAlpha via the Project Browser context menu",
        when_browser_show_and_unsuppress_op,
    );
    reg.when(
        "I delete the duplicated operation via the Project Browser context menu",
        when_browser_delete_duplicated_op,
    );
    reg.when(
        "I unsuppress ToeClampAlpha via the Project Browser context menu",
        when_browser_unsuppress_fixture,
    );
    reg.when(
        "I delete the duplicated fixture via the Project Browser context menu",
        when_browser_delete_duplicated_fixture,
    );
    reg.then_template(
        "the {category:BrowserNodeMenuCategoryParam} Project Browser context menu updates project state with 0 exotic glyphs",
        then_verify_browser_non_setup_category,
    );
    reg.then(
        "the active sketch entity count decreases by 1",
        then_verify_browser_non_setup_count_decreased,
    );
    reg.then(
        "LayoutSketchA is currently visible",
        then_verify_browser_sketch_visible,
    );
    reg.then(
        "the project sketch count decreases by 1",
        then_verify_browser_non_setup_count_decreased,
    );
    reg.then(
        "ClampKeepOutA is currently unsuppressed",
        then_verify_browser_keepout_unsuppressed,
    );
    reg.then(
        "the project keep-out count decreases by 1",
        then_verify_browser_non_setup_count_decreased,
    );
    reg.then_template(
        "the {category:BrowserSetupMenuCategoryParam} Project Browser context menu applies every action with 0 exotic glyphs",
        then_verify_browser_setup_category,
    );
    reg.then(
        "the project setup count decreases by 1",
        then_verify_browser_setup_count_decreased,
    );
    reg.then(
        "FaceOpAlpha is currently unsuppressed",
        then_verify_browser_op_unsuppressed,
    );
    reg.then(
        "the active setup operation count decreases by 1",
        then_verify_browser_setup_count_decreased,
    );
    reg.then(
        "ToeClampAlpha is currently enabled",
        then_verify_browser_fixture_enabled,
    );
    reg.then(
        "the active setup fixture count decreases by 1",
        then_verify_browser_setup_count_decreased,
    );
    reg.then(
        "the deleted fixture is restored in the active setup",
        then_verify_browser_fixture_delete_undo,
    );
}

// ── Given / When Implementations ─────────────────────────────────────────────────────────────────

fn when_tool_library_custom_and_profiles(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(
        world,
        GuiInspectorCoverageRequest::ToolLibraryCustomAndAllProfiles,
    )? {
        GuiInspectorCoverageOutcome::ToolLibraryProfiles(cap) => {
            world.gui_state.inspector_coverage.tool_library_profiles = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for tool library profiles: {other:?}"
        ))),
    }
}

fn when_tool_library_undercut_templates(world: &mut BddWorld) -> Result<(), StepError> {
    match invoke_r3(
        world,
        GuiInspectorCoverageRequest::ToolLibraryUndercutTemplates,
    )? {
        GuiInspectorCoverageOutcome::ToolLibraryProfiles(cap) => {
            world.gui_state.inspector_coverage.tool_library_profiles = Some(cap);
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
        GuiInspectorCoverageRequest::PrepareInUseCustomCutterWorkspace { suffix },
    )?;
    world
        .gui_state
        .inspector_coverage
        .tool_library_scopes_switched
        .clear();
    world.gui_state.inspector_coverage.tool_library_profiles = None;
    world
        .gui_state
        .inspector_coverage
        .tool_library_filters_guard = None;
    Ok(())
}

fn when_tool_library_switch_scope(
    world: &mut BddWorld,
    scope: ToolLibraryScopeChoice,
) -> Result<(), StepError> {
    match invoke_r3(
        world,
        GuiInspectorCoverageRequest::ToolLibrarySwitchScope { scope },
    )? {
        GuiInspectorCoverageOutcome::ToolLibraryScopeSwitched(actual) => {
            world
                .gui_state
                .inspector_coverage
                .tool_library_scopes_switched
                .push(actual);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for tool library scope switch: {other:?}"
        ))),
    }
}

fn dispatch_tl_guard(
    world: &mut BddWorld,
    req: GuiInspectorCoverageRequest,
) -> Result<(), StepError> {
    match invoke_r3(world, req)? {
        GuiInspectorCoverageOutcome::ToolLibraryFiltersAndGuard(mut cap) => {
            cap.scopes_exercised = world
                .gui_state
                .inspector_coverage
                .tool_library_scopes_switched
                .clone();
            world
                .gui_state
                .inspector_coverage
                .tool_library_filters_guard = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for tool library filters/guard: {other:?}"
        ))),
    }
}

fn given_tool_library_unmatched_search_active(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_tl_guard(
        world,
        GuiInspectorCoverageRequest::ToolLibrarySearchUnmatched,
    )
}

fn given_tool_library_builtin_cloned(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_tl_guard(world, GuiInspectorCoverageRequest::ToolLibraryCloneBuiltin)
}

fn given_tool_library_custom_with_presets(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_tl_guard(world, GuiInspectorCoverageRequest::ToolLibraryCloneBuiltin)?;
    dispatch_tl_guard(
        world,
        GuiInspectorCoverageRequest::ToolLibraryAddGenerateEditPresets,
    )
}

fn given_tool_library_synced_in_use_cutter(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = invoke_r3(
        world,
        GuiInspectorCoverageRequest::ToolLibraryPrepareSyncedInUseCutter,
    )?;
    Ok(())
}

fn when_tool_library_search_unmatched(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_tl_guard(
        world,
        GuiInspectorCoverageRequest::ToolLibrarySearchUnmatched,
    )
}

fn when_tool_library_clear_search_filter(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_tl_guard(
        world,
        GuiInspectorCoverageRequest::ToolLibraryClearSearchFilter,
    )
}

fn when_tool_library_switch_machine_scope(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_tl_guard(
        world,
        GuiInspectorCoverageRequest::ToolLibrarySwitchMachineScope,
    )
}

fn when_tool_library_clone_builtin(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_tl_guard(world, GuiInspectorCoverageRequest::ToolLibraryCloneBuiltin)
}

fn when_tool_library_duplicate_selected(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_tl_guard(
        world,
        GuiInspectorCoverageRequest::ToolLibraryDuplicateSelected,
    )
}

fn when_tool_library_add_generate_edit_presets(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_tl_guard(
        world,
        GuiInspectorCoverageRequest::ToolLibraryAddGenerateEditPresets,
    )
}

fn when_tool_library_delete_preset(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_tl_guard(world, GuiInspectorCoverageRequest::ToolLibraryDeletePreset)
}

fn when_tool_library_cancel_in_use_delete(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_tl_guard(
        world,
        GuiInspectorCoverageRequest::ToolLibraryCancelInUseDelete,
    )
}

fn when_tool_library_confirm_in_use_delete(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_tl_guard(
        world,
        GuiInspectorCoverageRequest::ToolLibraryConfirmInUseDelete,
    )
}

fn given_full_browser_hierarchy_workspace(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("p45_r3_browser_suffix", 100, 999);
    let _ = invoke_r3(
        world,
        GuiInspectorCoverageRequest::PrepareFullBrowserHierarchyWorkspace { suffix },
    )?;
    world.gui_state.inspector_coverage.browser_non_setup_menus = None;
    world
        .gui_state
        .inspector_coverage
        .browser_setup_ops_fixture_menus = None;
    Ok(())
}

fn dispatch_browser_non_setup(
    world: &mut BddWorld,
    req: GuiInspectorCoverageRequest,
) -> Result<(), StepError> {
    match invoke_r3(world, req)? {
        GuiInspectorCoverageOutcome::BrowserNonSetupMenus(cap) => {
            world.gui_state.inspector_coverage.browser_non_setup_menus = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for browser non-setup menu: {other:?}"
        ))),
    }
}

fn dispatch_browser_setup(
    world: &mut BddWorld,
    req: GuiInspectorCoverageRequest,
) -> Result<(), StepError> {
    match invoke_r3(world, req)? {
        GuiInspectorCoverageOutcome::BrowserSetupOpsFixtureMenus(cap) => {
            world
                .gui_state
                .inspector_coverage
                .browser_setup_ops_fixture_menus = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected r3 outcome for browser setup menu: {other:?}"
        ))),
    }
}

fn given_browser_sketch_hidden(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_browser_non_setup(world, GuiInspectorCoverageRequest::BrowserHideSketch)
}

fn given_browser_sketch_duplicated(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_browser_non_setup(world, GuiInspectorCoverageRequest::BrowserDuplicateSketch)
}

fn given_browser_keepout_suppressed(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_browser_non_setup(world, GuiInspectorCoverageRequest::BrowserSuppressKeepout)
}

fn given_browser_keepout_duplicated(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_browser_non_setup(world, GuiInspectorCoverageRequest::BrowserDuplicateKeepout)
}

fn given_browser_setup_duplicated(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_browser_setup(world, GuiInspectorCoverageRequest::BrowserDuplicateSetup)
}

fn given_browser_op_hidden_suppressed(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_browser_setup(
        world,
        GuiInspectorCoverageRequest::BrowserHideAndSuppressOperation,
    )
}

fn given_browser_op_duplicated(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_browser_setup(
        world,
        GuiInspectorCoverageRequest::BrowserDuplicateOperation,
    )
}

fn given_browser_fixture_suppressed(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_browser_setup(world, GuiInspectorCoverageRequest::BrowserSuppressFixture)
}

fn given_browser_fixture_duplicated(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_browser_setup(world, GuiInspectorCoverageRequest::BrowserDuplicateFixture)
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
        .inspector_coverage
        .browser_setup_ops_fixture_menus
        .as_mut()
    {
        cap.undo_restored_browser_mutation = undone && after_undo == before_undo + 1;
    }
    Ok(())
}

fn given_duplicated_fixture_deleted_for_undo(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_browser_setup(
        world,
        GuiInspectorCoverageRequest::BrowserDeleteDuplicatedFixtureForUndo,
    )?;
    world.gui_state.inspectors_modals.undo_hook = Some(undo_browser_fixture_delete);
    Ok(())
}

fn when_browser_non_setup_category(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let category: BrowserNodeMenuCategoryParam = args.param("category")?;
    dispatch_browser_non_setup(
        world,
        GuiInspectorCoverageRequest::BrowserNonSetupMenuCategory { category },
    )
}

fn when_browser_delete_sketch_entity(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_browser_non_setup(
        world,
        GuiInspectorCoverageRequest::BrowserDeleteSketchEntity,
    )
}

fn when_browser_show_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_browser_non_setup(world, GuiInspectorCoverageRequest::BrowserShowSketch)
}

fn when_browser_delete_duplicated_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_browser_non_setup(
        world,
        GuiInspectorCoverageRequest::BrowserDeleteDuplicatedSketch,
    )
}

fn when_browser_unsuppress_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_browser_non_setup(world, GuiInspectorCoverageRequest::BrowserUnsuppressKeepout)
}

fn when_browser_delete_duplicated_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_browser_non_setup(
        world,
        GuiInspectorCoverageRequest::BrowserDeleteDuplicatedKeepout,
    )
}

fn when_browser_setup_category(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let category: BrowserSetupMenuCategoryParam = args.param("category")?;
    dispatch_browser_setup(
        world,
        GuiInspectorCoverageRequest::BrowserSetupMenuCategory { category },
    )
}

fn when_browser_delete_duplicated_setup(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_browser_setup(
        world,
        GuiInspectorCoverageRequest::BrowserDeleteDuplicatedSetup,
    )
}

fn when_browser_show_and_unsuppress_op(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_browser_setup(
        world,
        GuiInspectorCoverageRequest::BrowserShowAndUnsuppressOperation,
    )
}

fn when_browser_delete_duplicated_op(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_browser_setup(
        world,
        GuiInspectorCoverageRequest::BrowserDeleteDuplicatedOperation,
    )
}

fn when_browser_unsuppress_fixture(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_browser_setup(world, GuiInspectorCoverageRequest::BrowserUnsuppressFixture)
}

fn when_browser_delete_duplicated_fixture(world: &mut BddWorld) -> Result<(), StepError> {
    dispatch_browser_setup(
        world,
        GuiInspectorCoverageRequest::BrowserDeleteDuplicatedFixture,
    )
}

// ── Pure Read-Only Verifiers ─────────────────────────────────────────────────────────────────────

fn tl_profiles_cap(world: &BddWorld) -> Result<&ToolLibraryProfilesCapture, StepError> {
    world
        .gui_state
        .inspector_coverage
        .tool_library_profiles
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tool_library_profiles".to_string()))
}

fn tl_guard_cap(world: &BddWorld) -> Result<&ToolLibraryFiltersAndGuardCapture, StepError> {
    world
        .gui_state
        .inspector_coverage
        .tool_library_filters_guard
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tool_library_filters_guard".to_string()))
}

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

fn then_verify_tool_library_modal_stability(world: &mut BddWorld) -> Result<(), StepError> {
    if let Some(obs) = world.cross_surface_parity.gui_tool_holder_parity.as_ref() {
        return crate::steps::gui::cross_surface_parity_ui::verify_tool_library_holder_stability(
            obs,
        );
    }
    if let Some(obs) = world.tapered_cutters.gui_tool_lib_taper.as_ref() {
        return crate::steps::gui::tapered_cutters_ui::verify_tool_library_stability(obs);
    }
    if let Some(cap) = world
        .gui_state
        .inspector_coverage
        .tool_library_profiles
        .as_ref()
    {
        return verify_modal_stability_report("tool_library_profiles", &cap.modal_stability);
    }
    if let Some(cap) = world
        .gui_state
        .inspector_coverage
        .tool_library_filters_guard
        .as_ref()
    {
        return verify_modal_stability_report("tool_library_guard", &cap.modal_stability);
    }
    let cap = world
        .gui_state
        .inspectors_modals
        .tool_library
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tool_library_modal_stability".to_string()))?;
    verify_modal_stability_report("tool-library", &cap.stability)
}

fn then_verify_tool_library_custom_and_profiles(world: &mut BddWorld) -> Result<(), StepError> {
    verify_tool_library_custom_and_profiles(tl_profiles_cap(world)?)
}

fn then_verify_tool_library_undercut_templates(world: &mut BddWorld) -> Result<(), StepError> {
    verify_tool_library_undercut_templates(tl_profiles_cap(world)?)
}

fn then_verify_tool_library_scope_activated(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let scope: ToolLibraryScopeChoice = args.param("scope")?;
    if !world
        .gui_state
        .inspector_coverage
        .tool_library_scopes_switched
        .contains(&scope)
    {
        return Err(StepError::Assertion(format!(
            "Tool Library scope filter {scope:?} was not activated"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Tool Library unmatched search empty state.
pub fn verify_tool_library_no_matching_tools(
    cap: &ToolLibraryFiltersAndGuardCapture,
) -> Result<(), StepError> {
    if !cap.no_matching_tools_displayed {
        return Err(StepError::Assertion(format!(
            "expected No matching tools display: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Tool Library cleared search query.
pub fn verify_tool_library_search_query_empty(
    cap: &ToolLibraryFiltersAndGuardCapture,
) -> Result<(), StepError> {
    if !cap.search_query_currently_empty {
        return Err(StepError::Assertion(format!(
            "expected empty Tool Library search query: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Tool Library active machine switch.
pub fn verify_tool_library_machine_scope_switched(
    cap: &ToolLibraryFiltersAndGuardCapture,
) -> Result<(), StepError> {
    if !cap.machine_scope_switched {
        return Err(StepError::Assertion(format!(
            "expected Tool Library active machine switch: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Tool Library global tool count increasing by 1.
pub fn verify_tool_library_global_count_increased(
    cap: &ToolLibraryFiltersAndGuardCapture,
) -> Result<(), StepError> {
    if cap.global_tool_count_after != cap.global_tool_count_before + 1 {
        return Err(StepError::Assertion(format!(
            "expected global tool count +1 ({} -> {}): {cap:?}",
            cap.global_tool_count_before, cap.global_tool_count_after
        )));
    }
    Ok(())
}

/// Pure read-only verifier for selected cutter gaining at least 2 presets.
pub fn verify_tool_library_presets_gained(
    cap: &ToolLibraryFiltersAndGuardCapture,
) -> Result<(), StepError> {
    if cap.preset_count_after < cap.preset_count_before + 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 material presets added ({} -> {}): {cap:?}",
            cap.preset_count_before, cap.preset_count_after
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Mist coolant and Optimal Load enabled on active preset.
pub fn verify_tool_library_preset_mist_and_optimal_load(
    cap: &ToolLibraryFiltersAndGuardCapture,
) -> Result<(), StepError> {
    if !cap.preset_mist_and_optimal_load_enabled {
        return Err(StepError::Assertion(format!(
            "expected Mist coolant & Optimal Load enabled: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for selected cutter preset count decreasing by 1.
pub fn verify_tool_library_preset_count_decreased(
    cap: &ToolLibraryFiltersAndGuardCapture,
) -> Result<(), StepError> {
    if cap.preset_count_after + 1 != cap.preset_count_before {
        return Err(StepError::Assertion(format!(
            "expected preset count -1 ({} -> {}): {cap:?}",
            cap.preset_count_before, cap.preset_count_after
        )));
    }
    Ok(())
}

/// Pure read-only verifier for in-use cutter confirmation prompt displayed.
pub fn verify_tool_library_in_use_confirm_prompt(
    cap: &ToolLibraryFiltersAndGuardCapture,
) -> Result<(), StepError> {
    if !cap.in_use_confirm_prompt_displayed {
        return Err(StepError::Assertion(format!(
            "expected in-use cutter confirmation prompt: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for in-use custom cutter remaining in global library.
pub fn verify_tool_library_in_use_remains_global(
    cap: &ToolLibraryFiltersAndGuardCapture,
) -> Result<(), StepError> {
    if !cap.target_tool_in_global_library {
        return Err(StepError::Assertion(format!(
            "expected in-use custom cutter to remain in global library: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for in-use custom cutter absent from global library.
pub fn verify_tool_library_in_use_absent_global(
    cap: &ToolLibraryFiltersAndGuardCapture,
) -> Result<(), StepError> {
    if cap.target_tool_in_global_library {
        return Err(StepError::Assertion(format!(
            "expected in-use custom cutter to be absent from global library: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for embedded project copy retained after global deletion.
pub fn verify_tool_library_embedded_copy_retained(
    cap: &ToolLibraryFiltersAndGuardCapture,
) -> Result<(), StepError> {
    if !cap.target_tool_in_project_library {
        return Err(StepError::Assertion(format!(
            "expected embedded project copy of custom cutter to be retained: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_tool_library_filters_and_guard(
    cap: &ToolLibraryFiltersAndGuardCapture,
) -> Result<(), StepError> {
    verify_modal_stability_report("tool_library_guard", &cap.modal_stability)?;
    if !cap.search_and_clear_filter_worked
        || !cap.machine_scope_switched
        || !cap.builtin_cloned_and_duplicated
        || !cap.presets_generated_edited_and_deleted
        || !cap.synced_into_project
        || !cap.in_use_delete_guard_cancel_and_confirm_worked
        || cap.scopes_exercised.len() < 3
    {
        return Err(StepError::Assertion(format!(
            "Tool Library filters/guard composite verification failed: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_tool_library_no_matching_tools(world: &mut BddWorld) -> Result<(), StepError> {
    verify_tool_library_no_matching_tools(tl_guard_cap(world)?)
}

fn then_verify_tool_library_search_query_empty(world: &mut BddWorld) -> Result<(), StepError> {
    verify_tool_library_search_query_empty(tl_guard_cap(world)?)
}

fn then_verify_tool_library_machine_scope_switched(world: &mut BddWorld) -> Result<(), StepError> {
    verify_tool_library_machine_scope_switched(tl_guard_cap(world)?)
}

fn then_verify_tool_library_global_count_increased(world: &mut BddWorld) -> Result<(), StepError> {
    verify_tool_library_global_count_increased(tl_guard_cap(world)?)
}

fn then_verify_tool_library_presets_gained(world: &mut BddWorld) -> Result<(), StepError> {
    verify_tool_library_presets_gained(tl_guard_cap(world)?)
}

fn then_verify_tool_library_preset_mist_and_optimal_load(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    verify_tool_library_preset_mist_and_optimal_load(tl_guard_cap(world)?)
}

fn then_verify_tool_library_preset_count_decreased(world: &mut BddWorld) -> Result<(), StepError> {
    verify_tool_library_preset_count_decreased(tl_guard_cap(world)?)
}

fn then_verify_tool_library_in_use_confirm_prompt(world: &mut BddWorld) -> Result<(), StepError> {
    verify_tool_library_in_use_confirm_prompt(tl_guard_cap(world)?)
}

fn then_verify_tool_library_in_use_remains_global(world: &mut BddWorld) -> Result<(), StepError> {
    verify_tool_library_in_use_remains_global(tl_guard_cap(world)?)
}

fn then_verify_tool_library_in_use_absent_global(world: &mut BddWorld) -> Result<(), StepError> {
    verify_tool_library_in_use_absent_global(tl_guard_cap(world)?)
}

fn then_verify_tool_library_embedded_copy_retained(world: &mut BddWorld) -> Result<(), StepError> {
    verify_tool_library_embedded_copy_retained(tl_guard_cap(world)?)
}

fn browser_non_setup_cap(world: &BddWorld) -> Result<&BrowserNonSetupMenusCapture, StepError> {
    world
        .gui_state
        .inspector_coverage
        .browser_non_setup_menus
        .as_ref()
        .ok_or_else(|| StepError::MissingState("browser_non_setup_menus".to_string()))
}

fn browser_setup_cap(world: &BddWorld) -> Result<&BrowserSetupOpsFixtureMenusCapture, StepError> {
    world
        .gui_state
        .inspector_coverage
        .browser_setup_ops_fixture_menus
        .as_ref()
        .ok_or_else(|| StepError::MissingState("browser_setup_ops_fixture_menus".to_string()))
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
    verify_browser_non_setup_category(browser_non_setup_cap(world)?, category)
}

fn then_verify_browser_non_setup_count_decreased(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = browser_non_setup_cap(world)?;
    if cap.count_after + 1 != cap.count_before || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "expected Project Browser item count -1 ({} -> {}): {cap:?}",
            cap.count_before, cap.count_after
        )));
    }
    Ok(())
}

fn then_verify_browser_sketch_visible(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = browser_non_setup_cap(world)?;
    if !cap.sketch_currently_visible || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "expected LayoutSketchA currently visible: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_browser_keepout_unsuppressed(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = browser_non_setup_cap(world)?;
    if cap.keepout_currently_suppressed || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "expected ClampKeepOutA currently unsuppressed: {cap:?}"
        )));
    }
    Ok(())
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
    verify_browser_setup_category(browser_setup_cap(world)?, category)
}

fn then_verify_browser_setup_count_decreased(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = browser_setup_cap(world)?;
    if cap.count_after + 1 != cap.count_before || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "expected Project Browser setup-hierarchy count -1 ({} -> {}): {cap:?}",
            cap.count_before, cap.count_after
        )));
    }
    Ok(())
}

fn then_verify_browser_op_unsuppressed(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = browser_setup_cap(world)?;
    if cap.operation_currently_suppressed || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "expected FaceOpAlpha currently unsuppressed: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_browser_fixture_enabled(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = browser_setup_cap(world)?;
    if !cap.fixture_currently_enabled || cap.frames_audited < 2 {
        return Err(StepError::Assertion(format!(
            "expected ToeClampAlpha currently enabled: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_browser_fixture_delete_undo(world: &mut BddWorld) -> Result<(), StepError> {
    verify_browser_fixture_delete_undo(browser_setup_cap(world)?)
}
