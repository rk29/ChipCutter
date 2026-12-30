//! Step bindings and pure read-only verifiers for
//! `behavior/gui/tool_library_and_browser_context_menus.feature`.

use super::dispatch_r3;
use crate::{
    builders::gui_harness::verify_modal_stability_report,
    driver::{
        BrowserNonSetupMenusCapture, BrowserSetupOpsFixtureMenusCapture,
        GuiInspectorCoverageRequest as Req, ToolLibraryFiltersAndGuardCapture,
        ToolLibraryProfilesCapture,
    },
    registry::{StepError, StepRegistry},
    steps::params::{
        BrowserNodeMenuCategoryParam, BrowserNonSetupItemAction, BrowserSetupItemAction,
        BrowserSetupMenuCategoryParam, ToolLibraryFilterAction, ToolLibraryPresetGuardAction,
        ToolLibraryScopeChoice,
    },
    template::StepArgs,
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── Tool Library Cutter Profiles & Undercut Templates ────────────────────────────────────────
    reg.when(
        "I create a custom cutter and cycle all 10 cutter profiles in the Tool Library dialog",
        |w| dispatch_r3(w, Req::ToolLibraryCustomAndAllProfiles),
    );
    reg.when(
        "I create all 3 undercut starter templates and expand detail sections in the Tool Library dialog",
        |w| dispatch_r3(w, Req::ToolLibraryUndercutTemplates),
    );
    reg.then(
        "the Tool Library dialog stays within 1 px drift across 10 frames",
        then_verify_tool_library_modal_stability,
    );
    reg.then(
        "the custom cutter switches to inch units, CCW spindle direction, and all 10 profiles",
        then_slot!(gui_state.inspector_coverage.tool_library_profiles => verify_tool_library_custom_and_profiles),
    );
    reg.then(
        "all 3 undercut starter templates are created in the Tool Library",
        then_slot!(gui_state.inspector_coverage.tool_library_profiles => verify_tool_library_undercut_templates),
    );

    // ── Tool Library Scopes, Search, Cloning, Presets & In-Use Delete Guard ──────────────────────
    reg.given(
        "the workspace contains an operation referencing a custom cutter in the tool library",
        |w| {
            let suffix = w.rng.u32_range("p45_r3_tl_guard_suffix", 100, 999);
            dispatch_r3(w, Req::PrepareInUseCustomCutterWorkspace { suffix })?;
            let ic = &mut w.gui_state.inspector_coverage;
            ic.tool_library_scopes_switched.clear();
            ic.tool_library_profiles = None;
            ic.tool_library_filters_guard = None;
            Ok(())
        },
    );
    reg.given(
        "an unmatched search query is active in the Tool Library dialog",
        |w| dispatch_r3(w, Req::ToolLibrarySearchUnmatched),
    );
    reg.given(
        "a built-in cutter has been cloned to My Tools in the Tool Library dialog",
        |w| dispatch_r3(w, Req::ToolLibraryCloneBuiltin),
    );
    reg.given(
        "a custom cutter with generated material presets is selected in the Tool Library dialog",
        |w| {
            dispatch_r3(w, Req::ToolLibraryCloneBuiltin)?;
            dispatch_r3(w, Req::ToolLibraryAddGenerateEditPresets)
        },
    );
    reg.given(
        "a cloned custom cutter is synced and referenced by the active operation",
        |w| dispatch_r3(w, Req::ToolLibraryPrepareSyncedInUseCutter),
    );
    reg.when_param(
        "I switch the Tool Library scope filter to {scope:ToolLibraryScopeChoice}",
        |w: &mut BddWorld, scope: ToolLibraryScopeChoice| {
            dispatch_r3(w, Req::ToolLibrarySwitchScope { scope })
        },
    );
    reg.when_param(
        "I perform Tool Library catalog action {action:ToolLibraryFilterAction}",
        |w, action: ToolLibraryFilterAction| {
            dispatch_r3(
                w,
                match action {
                    ToolLibraryFilterAction::SearchUnmatched => Req::ToolLibrarySearchUnmatched,
                    ToolLibraryFilterAction::ClearSearchFilter => Req::ToolLibraryClearSearchFilter,
                    ToolLibraryFilterAction::SwitchMachineScope => {
                        Req::ToolLibrarySwitchMachineScope
                    }
                    ToolLibraryFilterAction::CloneBuiltin => Req::ToolLibraryCloneBuiltin,
                    ToolLibraryFilterAction::DuplicateSelected => Req::ToolLibraryDuplicateSelected,
                },
            )
        },
    );
    reg.when_param(
        "I perform Tool Library preset or guard action {action:ToolLibraryPresetGuardAction}",
        |w, action: ToolLibraryPresetGuardAction| {
            dispatch_r3(
                w,
                match action {
                    ToolLibraryPresetGuardAction::EditMaterialPresets => {
                        Req::ToolLibraryAddGenerateEditPresets
                    }
                    ToolLibraryPresetGuardAction::DeleteMaterialPreset => {
                        Req::ToolLibraryDeletePreset
                    }
                    ToolLibraryPresetGuardAction::CancelInUseDelete => {
                        Req::ToolLibraryCancelInUseDelete
                    }
                    ToolLibraryPresetGuardAction::ConfirmInUseDelete => {
                        Req::ToolLibraryConfirmInUseDelete
                    }
                },
            )
        },
    );
    reg.then_template(
        "the Tool Library activates the {scope:ToolLibraryScopeChoice} scope filter pill",
        |w: &mut BddWorld, args: &StepArgs| {
            let scope: ToolLibraryScopeChoice = args.param("scope")?;
            ensure_step!(
                w.gui_state
                    .inspector_coverage
                    .tool_library_scopes_switched
                    .contains(&scope),
                "Tool Library scope filter {scope:?} was not activated"
            );
            Ok(())
        },
    );
    reg.then_param(
        "the Tool Library confirms catalog action {action:ToolLibraryFilterAction}",
        |w, action: ToolLibraryFilterAction| {
            let c = require_state!(
                w.gui_state
                    .inspector_coverage
                    .tool_library_filters_guard
                    .as_ref()
            );
            match action {
                ToolLibraryFilterAction::SearchUnmatched => {
                    verify_tool_library_no_matching_tools(c)
                }
                ToolLibraryFilterAction::ClearSearchFilter => {
                    verify_tool_library_search_query_empty(c)
                }
                ToolLibraryFilterAction::SwitchMachineScope => {
                    verify_tool_library_machine_scope_switched(c)
                }
                ToolLibraryFilterAction::CloneBuiltin
                | ToolLibraryFilterAction::DuplicateSelected => {
                    verify_tool_library_global_count_increased(c)
                }
            }
        },
    );
    reg.then_param(
        "the Tool Library confirms preset or guard action {action:ToolLibraryPresetGuardAction}",
        |w, action: ToolLibraryPresetGuardAction| {
            let c = require_state!(
                w.gui_state
                    .inspector_coverage
                    .tool_library_filters_guard
                    .as_ref()
            );
            match action {
                ToolLibraryPresetGuardAction::EditMaterialPresets => {
                    verify_tool_library_presets_gained(c)?;
                    verify_tool_library_preset_mist_and_optimal_load(c)
                }
                ToolLibraryPresetGuardAction::DeleteMaterialPreset => {
                    verify_tool_library_preset_count_decreased(c)
                }
                ToolLibraryPresetGuardAction::CancelInUseDelete => {
                    verify_tool_library_in_use_confirm_prompt(c)?;
                    verify_tool_library_in_use_remains_global(c)
                }
                ToolLibraryPresetGuardAction::ConfirmInUseDelete => {
                    verify_tool_library_in_use_absent_global(c)?;
                    verify_tool_library_embedded_copy_retained(c)
                }
            }
        },
    );

    // ── Project Browser Context Menus & Standalone Undo ──────────────────────────────────────────
    reg.given(
        "the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools",
        |w| {
            let suffix = w.rng.u32_range("p45_r3_browser_suffix", 100, 999);
            dispatch_r3(w, Req::PrepareFullBrowserHierarchyWorkspace { suffix })?;
            w.gui_state.inspector_coverage.browser_non_setup_menus = None;
            w.gui_state
                .inspector_coverage
                .browser_setup_ops_fixture_menus = None;
            Ok(())
        },
    );
    reg.given(
        "LayoutSketchA is hidden via the Project Browser context menu",
        |w| dispatch_r3(w, Req::BrowserHideSketch),
    );
    reg.given(
        "LayoutSketchA has been duplicated via the Project Browser context menu",
        |w| dispatch_r3(w, Req::BrowserDuplicateSketch),
    );
    reg.given(
        "ClampKeepOutA is suppressed via the Project Browser context menu",
        |w| dispatch_r3(w, Req::BrowserSuppressKeepout),
    );
    reg.given(
        "ClampKeepOutA has been duplicated via the Project Browser context menu",
        |w| dispatch_r3(w, Req::BrowserDuplicateKeepout),
    );
    reg.given(
        "SetupAlpha has been duplicated via the Project Browser context menu",
        |w| dispatch_r3(w, Req::BrowserDuplicateSetup),
    );
    reg.given(
        "FaceOpAlpha is hidden and suppressed via the Project Browser context menu",
        |w| dispatch_r3(w, Req::BrowserHideAndSuppressOperation),
    );
    reg.given(
        "FaceOpAlpha has been duplicated via the Project Browser context menu",
        |w| dispatch_r3(w, Req::BrowserDuplicateOperation),
    );
    reg.given(
        "ToeClampAlpha is suppressed via the Project Browser context menu",
        |w| dispatch_r3(w, Req::BrowserSuppressFixture),
    );
    reg.given(
        "ToeClampAlpha has been duplicated via the Project Browser context menu",
        |w| dispatch_r3(w, Req::BrowserDuplicateFixture),
    );
    reg.given(
        "a duplicated fixture has been deleted via the Project Browser context menu",
        |w| {
            dispatch_r3(w, Req::BrowserDeleteDuplicatedFixtureForUndo)?;
            w.gui_state.inspectors_modals.undo_hook = Some(undo_browser_fixture_delete);
            Ok(())
        },
    );
    reg.when_template(
        "I invoke Project Browser context menu actions on the {category:BrowserNodeMenuCategoryParam} node",
        |w: &mut BddWorld, args: &StepArgs| {
            let category: BrowserNodeMenuCategoryParam = args.param("category")?;
            dispatch_r3(w, Req::BrowserNonSetupMenuCategory { category })
        },
    );
    reg.when_param(
        "I invoke Project Browser item action {action:BrowserNonSetupItemAction}",
        |w, action: BrowserNonSetupItemAction| {
            dispatch_r3(
                w,
                match action {
                    BrowserNonSetupItemAction::DeleteSketchEntity => Req::BrowserDeleteSketchEntity,
                    BrowserNonSetupItemAction::ShowSketch => Req::BrowserShowSketch,
                    BrowserNonSetupItemAction::DeleteDuplicatedSketch => {
                        Req::BrowserDeleteDuplicatedSketch
                    }
                    BrowserNonSetupItemAction::UnsuppressKeepout => Req::BrowserUnsuppressKeepout,
                    BrowserNonSetupItemAction::DeleteDuplicatedKeepout => {
                        Req::BrowserDeleteDuplicatedKeepout
                    }
                },
            )
        },
    );
    reg.when_template(
        "I invoke Project Browser context menu actions on the {category:BrowserSetupMenuCategoryParam} hierarchy",
        |w: &mut BddWorld, args: &StepArgs| {
            let category: BrowserSetupMenuCategoryParam = args.param("category")?;
            dispatch_r3(w, Req::BrowserSetupMenuCategory { category })
        },
    );
    reg.when_param(
        "I invoke Project Browser setup action {action:BrowserSetupItemAction}",
        |w, action: BrowserSetupItemAction| {
            dispatch_r3(
                w,
                match action {
                    BrowserSetupItemAction::DeleteDuplicatedSetup => {
                        Req::BrowserDeleteDuplicatedSetup
                    }
                    BrowserSetupItemAction::ShowUnsuppressOperation => {
                        Req::BrowserShowAndUnsuppressOperation
                    }
                    BrowserSetupItemAction::DeleteDuplicatedOperation => {
                        Req::BrowserDeleteDuplicatedOperation
                    }
                    BrowserSetupItemAction::UnsuppressFixture => Req::BrowserUnsuppressFixture,
                    BrowserSetupItemAction::DeleteDuplicatedFixture => {
                        Req::BrowserDeleteDuplicatedFixture
                    }
                },
            )
        },
    );
    reg.then_template(
        "the {category:BrowserNodeMenuCategoryParam} Project Browser context menu updates project state with 0 exotic glyphs",
        |w: &mut BddWorld, args: &StepArgs| {
            let category: BrowserNodeMenuCategoryParam = args.param("category")?;
            let cap = require_state!(w.gui_state.inspector_coverage.browser_non_setup_menus.as_ref());
            verify_browser_non_setup_category(cap, category)
        },
    );
    reg.then_param(
        "Project Browser confirms item action {action:BrowserNonSetupItemAction}",
        |w, action: BrowserNonSetupItemAction| match action {
            BrowserNonSetupItemAction::DeleteSketchEntity
            | BrowserNonSetupItemAction::DeleteDuplicatedSketch
            | BrowserNonSetupItemAction::DeleteDuplicatedKeepout => {
                then_verify_browser_non_setup_count_decreased(w)
            }
            BrowserNonSetupItemAction::ShowSketch => {
                let c = require_state!(
                    w.gui_state
                        .inspector_coverage
                        .browser_non_setup_menus
                        .as_ref()
                );
                ensure_step!(
                    c.sketch_currently_visible && c.frames_audited >= 2,
                    "expected LayoutSketchA visible: {c:?}"
                );
                Ok(())
            }
            BrowserNonSetupItemAction::UnsuppressKeepout => {
                let c = require_state!(
                    w.gui_state
                        .inspector_coverage
                        .browser_non_setup_menus
                        .as_ref()
                );
                ensure_step!(
                    !c.keepout_currently_suppressed && c.frames_audited >= 2,
                    "expected ClampKeepOutA unsuppressed: {c:?}"
                );
                Ok(())
            }
        },
    );
    reg.then_template(
        "the {category:BrowserSetupMenuCategoryParam} Project Browser context menu applies every action with 0 exotic glyphs",
        |w: &mut BddWorld, args: &StepArgs| {
            let category: BrowserSetupMenuCategoryParam = args.param("category")?;
            let cap = require_state!(
                w.gui_state
                    .inspector_coverage
                    .browser_setup_ops_fixture_menus
                    .as_ref()
            );
            verify_browser_setup_category(cap, category)
        },
    );
    reg.then_param(
        "Project Browser confirms setup action {action:BrowserSetupItemAction}",
        |w, action: BrowserSetupItemAction| match action {
            BrowserSetupItemAction::DeleteDuplicatedSetup
            | BrowserSetupItemAction::DeleteDuplicatedOperation
            | BrowserSetupItemAction::DeleteDuplicatedFixture => {
                then_verify_browser_setup_count_decreased(w)
            }
            BrowserSetupItemAction::ShowUnsuppressOperation => {
                let c = require_state!(
                    w.gui_state
                        .inspector_coverage
                        .browser_setup_ops_fixture_menus
                        .as_ref()
                );
                ensure_step!(
                    !c.operation_currently_suppressed && c.frames_audited >= 2,
                    "expected FaceOpAlpha unsuppressed: {c:?}"
                );
                Ok(())
            }
            BrowserSetupItemAction::UnsuppressFixture => {
                let c = require_state!(
                    w.gui_state
                        .inspector_coverage
                        .browser_setup_ops_fixture_menus
                        .as_ref()
                );
                ensure_step!(
                    c.fixture_currently_enabled && c.frames_audited >= 2,
                    "expected ToeClampAlpha enabled: {c:?}"
                );
                Ok(())
            }
        },
    );
    reg.then(
        "the deleted fixture is restored in the active setup",
        then_slot!(gui_state.inspector_coverage.browser_setup_ops_fixture_menus => verify_browser_fixture_delete_undo),
    );
}

fn undo_browser_fixture_delete(world: &mut BddWorld) -> Result<(), StepError> {
    let app = require_state!(world.gui_state.app.as_mut(), "app");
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
    let cap = require_state!(world.gui_state.inspectors_modals.tool_library.as_ref());
    verify_modal_stability_report("tool-library", &cap.stability)
}

fn then_verify_browser_non_setup_count_decreased(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = require_state!(
        world
            .gui_state
            .inspector_coverage
            .browser_non_setup_menus
            .as_ref()
    );
    ensure_step!(
        cap.count_after + 1 == cap.count_before && cap.frames_audited >= 2,
        "expected Project Browser item count -1 ({} -> {}): {cap:?}",
        cap.count_before,
        cap.count_after
    );
    Ok(())
}

fn then_verify_browser_setup_count_decreased(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = require_state!(
        world
            .gui_state
            .inspector_coverage
            .browser_setup_ops_fixture_menus
            .as_ref()
    );
    ensure_step!(
        cap.count_after + 1 == cap.count_before && cap.frames_audited >= 2,
        "expected Project Browser setup-hierarchy count -1 ({} -> {}): {cap:?}",
        cap.count_before,
        cap.count_after
    );
    Ok(())
}

// ── Pure Read-Only Verifiers ─────────────────────────────────────────────────────────────────────

pub fn verify_tool_library_custom_and_profiles(
    cap: &ToolLibraryProfilesCapture,
) -> Result<(), StepError> {
    verify_modal_stability_report("tool_library_profiles", &cap.modal_stability)?;
    ensure_step!(
        cap.custom_cutter_created
            && cap.profiles_switched_count >= 10
            && cap.unit_and_spindle_dir_toggled
            && cap.thread_mill_sync_clicked,
        "Tool Library custom/profiles verification failed: {cap:?}"
    );
    Ok(())
}

pub fn verify_tool_library_undercut_templates(
    cap: &ToolLibraryProfilesCapture,
) -> Result<(), StepError> {
    verify_modal_stability_report("tool_library_undercuts", &cap.modal_stability)?;
    ensure_step!(
        cap.undercut_templates_created >= 3,
        "Tool Library undercut starter templates verification failed: {cap:?}"
    );
    Ok(())
}

define_capture_verifiers! {
    pub fn verify_tool_library_no_matching_tools(cap: &ToolLibraryFiltersAndGuardCapture) =>
        cap.no_matching_tools_displayed, "expected No matching tools display: {cap:?}";
    pub fn verify_tool_library_search_query_empty(cap: &ToolLibraryFiltersAndGuardCapture) =>
        cap.search_query_currently_empty, "expected empty Tool Library search query: {cap:?}";
    pub fn verify_tool_library_machine_scope_switched(cap: &ToolLibraryFiltersAndGuardCapture) =>
        cap.machine_scope_switched, "expected Tool Library active machine switch: {cap:?}";
    pub fn verify_tool_library_global_count_increased(cap: &ToolLibraryFiltersAndGuardCapture) =>
        cap.global_tool_count_after == cap.global_tool_count_before + 1,
        "expected global tool count +1 ({} -> {}): {cap:?}",
        cap.global_tool_count_before, cap.global_tool_count_after;
    pub fn verify_tool_library_presets_gained(cap: &ToolLibraryFiltersAndGuardCapture) =>
        cap.preset_count_after >= cap.preset_count_before + 2,
        "expected >= 2 material presets added ({} -> {}): {cap:?}",
        cap.preset_count_before, cap.preset_count_after;
    pub fn verify_tool_library_preset_mist_and_optimal_load(cap: &ToolLibraryFiltersAndGuardCapture) =>
        cap.preset_mist_and_optimal_load_enabled,
        "expected Mist coolant & Optimal Load enabled: {cap:?}";
    pub fn verify_tool_library_preset_count_decreased(cap: &ToolLibraryFiltersAndGuardCapture) =>
        cap.preset_count_after + 1 == cap.preset_count_before,
        "expected preset count -1 ({} -> {}): {cap:?}",
        cap.preset_count_before, cap.preset_count_after;
    pub fn verify_tool_library_in_use_confirm_prompt(cap: &ToolLibraryFiltersAndGuardCapture) =>
        cap.in_use_confirm_prompt_displayed,
        "expected in-use cutter confirmation prompt: {cap:?}";
    pub fn verify_tool_library_in_use_remains_global(cap: &ToolLibraryFiltersAndGuardCapture) =>
        cap.target_tool_in_global_library,
        "expected in-use custom cutter to remain in global library: {cap:?}";
    pub fn verify_tool_library_in_use_absent_global(cap: &ToolLibraryFiltersAndGuardCapture) =>
        !cap.target_tool_in_global_library,
        "expected in-use custom cutter to be absent from global library: {cap:?}";
    pub fn verify_tool_library_embedded_copy_retained(cap: &ToolLibraryFiltersAndGuardCapture) =>
        cap.target_tool_in_project_library,
        "expected embedded project copy of custom cutter to be retained: {cap:?}";
    pub fn verify_browser_fixture_delete_undo(cap: &BrowserSetupOpsFixtureMenusCapture) =>
        cap.fixture_suppress_dup_reorder_delete_worked && cap.undo_restored_browser_mutation,
        "Project Browser fixture deletion Undo verification failed: {cap:?}";
}

define_composite_verifiers! {
    #[cfg(test)]
    pub fn verify_tool_library_profiles(cap: &ToolLibraryProfilesCapture) => [
        verify_tool_library_custom_and_profiles,
        verify_tool_library_undercut_templates,
    ];
}

#[cfg(test)]
pub fn verify_tool_library_filters_and_guard(
    cap: &ToolLibraryFiltersAndGuardCapture,
) -> Result<(), StepError> {
    verify_modal_stability_report("tool_library_guard", &cap.modal_stability)?;
    ensure_step!(
        cap.search_and_clear_filter_worked
            && cap.machine_scope_switched
            && cap.builtin_cloned_and_duplicated
            && cap.presets_generated_edited_and_deleted
            && cap.synced_into_project
            && cap.in_use_delete_guard_cancel_and_confirm_worked
            && cap.scopes_exercised.len() >= 3,
        "Tool Library filters/guard composite verification failed: {cap:?}"
    );
    Ok(())
}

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
    ensure_step!(
        ok && cap.frames_audited >= 2,
        "Project Browser {category:?} context menu verification failed: {cap:?}"
    );
    Ok(())
}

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
    ensure_step!(
        cap.frames_audited >= 10,
        "Project Browser non-setup frames_audited too low: {}",
        cap.frames_audited
    );
    Ok(())
}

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
    ensure_step!(
        ok && cap.frames_audited >= 2,
        "Project Browser {category:?} context menu verification failed: {cap:?}"
    );
    Ok(())
}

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
    ensure_step!(
        cap.frames_audited >= 10,
        "Project Browser setup/op/fixture frames_audited too low: {}",
        cap.frames_audited
    );
    Ok(())
}
