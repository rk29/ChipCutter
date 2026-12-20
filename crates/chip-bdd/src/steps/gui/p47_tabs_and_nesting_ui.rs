//! Phase 47 (`p47-m6`) `@gui` BDD steps for:
//! - `behavior/gui/tabbed_multi_project_workspace.feature` (5 scenarios)
//! - `behavior/gui/nesting_patterns_and_shared_tabs_ui.feature` (3 scenarios)
//!
//! Routes 100% through `world.driver.open_welcome_desktop_session(...)` and
//! `world.driver.p47_gui_execute(...)` (returns `NotApplicableToDriver` on non-GUI drivers).

use std::path::PathBuf;

use chip_gui::theme::AppTheme;
use chip_project::{
    ModelEntry, ProjectDocument, compute_sha256_hex, create_private_temp_extract_dir,
};

use crate::{
    builders::geometry::build_parametric_plate_step,
    driver::p47_types::{
        P47CloseAllTabsObs, P47DirtyCloseChoice, P47GuiOutcome, P47GuiRequest,
        P47InspectorNestingObs, P47InspectorPatternObs, P47InspectorStabilityObs, P47OpenedTabObs,
        P47SharedTabsUiObs, P47TabBarThemeObs, P47TabCloseObs, P47TabIsolationObs,
        P47ZeroTabWelcomeObs,
    },
    registry::{StepError, StepRegistry},
    steps::params::{PartPatternUiMode, WorkspaceThemeKind},
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // ── tabbed_multi_project_workspace.feature ──────────────────────────────────────────────────
    reg.given(
        "a freshly launched desktop workspace with no open project tabs",
        given_fresh_zero_tab_desktop_workspace,
    );
    reg.when(
        "I inspect the main window before opening a project",
        when_inspect_main_window_zero_tabs,
    );
    reg.when(
        "I open a saved project file from the main window",
        when_open_first_saved_project,
    );
    reg.then(
        "the main window displays the Welcome screen directly with no separate Welcome dialog when no project tabs are open",
        then_verify_zero_tab_welcome_screen,
    );
    reg.then(
        "opening the project creates the first workspace tab and enters the project workspace",
        then_verify_first_workspace_tab_opened,
    );

    reg.when(
        "I open a first saved project file into the workspace",
        when_open_first_saved_project,
    );
    reg.when(
        "I open a second saved project file in a new workspace tab",
        when_open_second_saved_project,
    );
    reg.when(
        "I edit and select distinct items in each project tab and switch between tabs",
        when_edit_select_and_switch_tabs,
    );
    reg.then(
        "each open project appears in its own workspace tab",
        then_verify_distinct_workspace_tabs,
    );
    reg.then(
        "switching between open workspace tabs isolates each tab's active selection, undo history, and 3D viewport geometry",
        then_verify_tab_isolation,
    );

    reg.given(
        "an open desktop workspace with two distinct saved projects open in separate workspace tabs",
        given_two_distinct_saved_project_tabs,
    );
    reg.when(
        "I open the first project file again from the desktop workspace",
        when_reopen_first_project_file,
    );
    reg.then(
        "the desktop workspace focuses the existing tab for that project without opening a duplicate tab",
        then_verify_duplicate_open_focuses_existing_tab,
    );

    reg.given(
        "an open desktop workspace with a clean project tab and two edited project tabs with unsaved changes",
        given_clean_and_two_dirty_project_tabs,
    );
    reg.when(
        "I close the clean project tab",
        when_close_clean_project_tab,
    );
    reg.when(
        "I request to close an edited project tab and cancel the confirmation prompt",
        when_close_dirty_tab_and_cancel,
    );
    reg.when(
        "I request to close an edited project tab and choose discard at the confirmation prompt",
        when_close_dirty_tab_and_discard,
    );
    reg.when(
        "I request to close the remaining edited project tab and choose save at the confirmation prompt",
        when_close_remaining_dirty_tab_and_save,
    );
    reg.then(
        "closing the clean project tab closes it immediately without prompting",
        then_verify_clean_tab_closed_immediately,
    );
    reg.then(
        "canceling preserves the edited project tab while discarding and saving each close their edited tab safely",
        then_verify_dirty_tab_close_outcomes,
    );
    reg.then(
        "closing the final open project tab returns the main window to the Welcome screen with no open tabs",
        then_verify_final_tab_close_returns_welcome,
    );

    reg.given(
        "an open desktop workspace with multiple open project tabs including unsaved changes",
        given_multiple_tabs_with_unsaved_changes,
    );
    reg.when_param(
        "I inspect the workspace project tab bar in {theme:WorkspaceThemeKind} theme",
        when_inspect_tab_bar_in_theme,
    );
    reg.when(
        "I choose to close all open project tabs and resolve the unsaved tab confirmation",
        when_close_all_tabs_and_resolve,
    );
    reg.then(
        "the workspace project tab bar maintains a stable height with zero missing glyphs across themes",
        then_verify_tab_bar_stable_across_themes,
    );
    reg.then(
        "closing all open project tabs closes every tab safely and returns the main window to the Welcome screen with no open tabs",
        then_verify_close_all_tabs_returns_welcome,
    );

    // ── nesting_patterns_and_shared_tabs_ui.feature ─────────────────────────────────────────────
    reg.when_param(
        "I apply a {mode:PartPatternUiMode} part pattern from the Setup Inspector",
        when_apply_pattern_from_setup_inspector,
    );
    reg.then(
        "the Setup Inspector pattern controls update the placed part instances cleanly and revert with undo",
        then_verify_inspector_patterns_and_undo,
    );

    reg.when(
        "I configure sheet dimensions, spacing, and grain-direction rotation in the Setup Inspector nesting controls",
        when_configure_inspector_nesting,
    );
    reg.when(
        "I run 2D sheet nesting from the Setup Inspector",
        when_run_inspector_nesting,
    );
    reg.then(
        "the Setup Inspector displays sheet utilization and reports any unplaced overflow parts clearly",
        then_verify_inspector_nesting_utilization_and_overflow,
    );

    reg.given(
        "the workspace contains multiple imported 3D part models and a 2d-contour operation in the setup",
        given_workspace_with_multiple_parts_and_contour,
    );
    reg.when(
        "I enable shared holding tabs in the Contour Operation Inspector",
        when_enable_shared_tabs_in_contour_inspector,
    );
    reg.when(
        "I inspect the Setup Inspector pattern and nesting controls alongside the Contour Operation Inspector shared-tab controls",
        when_inspect_nesting_and_shared_tabs_stability,
    );
    reg.then(
        "shared holding tabs are enabled on the contour operation",
        then_verify_shared_tabs_enabled_on_contour,
    );
    reg.then(
        "the pattern, nesting, and shared-tab inspector controls maintain stable layout with zero missing glyphs",
        then_verify_nesting_and_shared_tabs_ui_stability,
    );
}

fn run_p47_gui(world: &mut BddWorld, req: P47GuiRequest) -> Result<P47GuiOutcome, StepError> {
    world.require_gui("p47_gui")?;
    let ctx = world
        .gui_state
        .app_ctx
        .as_ref()
        .ok_or_else(|| StepError::MissingState("gui_state.app_ctx".into()))?
        .clone();
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("gui_state.app".into()))?;
    let out = world.driver.p47_gui_execute(app, &ctx, req)?;
    world.mark_driver_exercised();
    Ok(out)
}

fn write_saved_project_on_disk(
    world: &mut BddWorld,
    slug: &str,
    project_name: &str,
    dims: [f64; 3],
) -> Result<PathBuf, StepError> {
    let dir = create_private_temp_extract_dir(&format!("p47_tab_{slug}"))
        .map_err(|e| StepError::Execution(format!("create temp tab dir: {e}")))?;
    let step_name = format!("{slug}.step");
    let step_bytes =
        build_parametric_plate_step(project_name, dims, 0.0, &[], &[], false)?.into_bytes();
    std::fs::write(dir.join(&step_name), &step_bytes)
        .map_err(|e| StepError::Execution(format!("write step fixture: {e}")))?;

    let mut proj = ProjectDocument::new(project_name);
    proj.models = vec![ModelEntry::new(
        slug,
        &step_name,
        compute_sha256_hex(&step_bytes),
    )];
    let proj_path = dir.join(format!("{slug}.chip.toml"));
    proj.save_to_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("save project fixture: {e}")))?;

    world.p47.temp_dir_paths.push(dir);
    Ok(proj_path)
}

fn given_fresh_zero_tab_desktop_workspace(world: &mut BddWorld) -> Result<(), StepError> {
    let (ctx, app) = world.driver.open_welcome_desktop_session(None)?;
    world.mark_driver_exercised();
    world.gui_state.app_ctx = Some(ctx);
    world.gui_state.app = Some(app);
    Ok(())
}

fn when_inspect_main_window_zero_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    let P47GuiOutcome::ZeroTabWelcome(obs) =
        run_p47_gui(world, P47GuiRequest::InspectZeroTabWelcome)?
    else {
        return Err(StepError::Execution(
            "expected ZeroTabWelcome outcome".into(),
        ));
    };
    world.p47.zero_tab_welcome = Some(obs);
    Ok(())
}

fn when_open_first_saved_project(world: &mut BddWorld) -> Result<(), StepError> {
    let path =
        write_saved_project_on_disk(world, "alpha_job", "Alpha Bracket", [48.0, 32.0, 10.0])?;
    world.p47.saved_project_paths.push(path.clone());
    let P47GuiOutcome::OpenedTab(obs) =
        run_p47_gui(world, P47GuiRequest::OpenSavedProjectFile { path })?
    else {
        return Err(StepError::Execution("expected OpenedTab outcome".into()));
    };
    if let Some(tid) = obs.active_tab_id {
        world.p47.opened_tab_ids.push(tid);
    }
    world.p47.first_open_tab = Some(obs);
    Ok(())
}

fn when_open_second_saved_project(world: &mut BddWorld) -> Result<(), StepError> {
    let path = write_saved_project_on_disk(world, "beta_job", "Beta Housing", [54.0, 38.0, 12.0])?;
    world.p47.saved_project_paths.push(path.clone());
    let P47GuiOutcome::OpenedTab(obs) =
        run_p47_gui(world, P47GuiRequest::OpenSavedProjectFile { path })?
    else {
        return Err(StepError::Execution("expected OpenedTab outcome".into()));
    };
    if let Some(tid) = obs.active_tab_id {
        world.p47.opened_tab_ids.push(tid);
    }
    world.p47.second_open_tab = Some(obs);
    Ok(())
}

/// Pure read-only verifier for zero-tab embedded main-window Welcome screen.
pub fn verify_zero_tab_welcome_screen(obs: &P47ZeroTabWelcomeObs) -> Result<(), StepError> {
    if !obs.is_welcome_view || obs.tab_count != 0 {
        return Err(StepError::Assertion(format!(
            "expected zero-tab Welcome View (is_welcome={}, tab_count={})",
            obs.is_welcome_view, obs.tab_count
        )));
    }
    if !obs.welcome_actions_rendered {
        return Err(StepError::Assertion(
            "embedded Welcome screen omitted primary action controls".into(),
        ));
    }
    if !obs.no_floating_welcome_modal {
        return Err(StepError::Assertion(
            "deprecated floating Welcome dialog controls unexpectedly rendered".into(),
        ));
    }
    if !obs.tab_bar_hidden {
        return Err(StepError::Assertion(
            "project tab bar must be hidden when 0 tabs are open".into(),
        ));
    }
    if !obs.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "Welcome screen rendered banned exotic glyphs: {:?}",
            obs.exotic_glyph_violations
        )));
    }
    Ok(())
}

fn then_verify_zero_tab_welcome_screen(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .p47
        .zero_tab_welcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.zero_tab_welcome".into()))?;
    verify_zero_tab_welcome_screen(obs)
}

/// Pure read-only verifier for opening the first saved project into a workspace tab.
pub fn verify_first_workspace_tab_opened(obs: &P47OpenedTabObs) -> Result<(), StepError> {
    if obs.is_welcome_view || obs.tab_count != 1 || obs.active_tab_id.is_none() {
        return Err(StepError::Assertion(format!(
            "expected 1 active project tab leaving Welcome View, got {obs:?}"
        )));
    }
    if obs.active_project_name.trim().is_empty() {
        return Err(StepError::Assertion(
            "opened project tab has empty project name".into(),
        ));
    }
    Ok(())
}

fn then_verify_first_workspace_tab_opened(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .p47
        .first_open_tab
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.first_open_tab".into()))?;
    verify_first_workspace_tab_opened(obs)
}

fn when_edit_select_and_switch_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    if world.p47.opened_tab_ids.len() < 2 {
        return Err(StepError::MissingState("two opened tab IDs".into()));
    }
    let tab_a_id = world.p47.opened_tab_ids[0];
    let tab_b_id = world.p47.opened_tab_ids[1];
    let P47GuiOutcome::TabIsolation(obs) = run_p47_gui(
        world,
        P47GuiRequest::EditSelectAndSwitchTabs {
            tab_a_id,
            tab_b_id,
            rename_a: "Alpha Bracket Edited".to_string(),
            rename_b: "Beta Housing Edited".to_string(),
        },
    )?
    else {
        return Err(StepError::Execution("expected TabIsolation outcome".into()));
    };
    world.p47.tab_isolation = Some(obs);
    Ok(())
}

/// Pure read-only verifier ensuring multiple opened projects each appear in their own tab.
pub fn verify_distinct_workspace_tabs(obs: &P47TabIsolationObs) -> Result<(), StepError> {
    if obs.tab_count < 2 || obs.tab_titles.len() < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 distinct workspace tabs, got count={} titles={:?}",
            obs.tab_count, obs.tab_titles
        )));
    }
    if obs.tab_a_name == obs.tab_b_name {
        return Err(StepError::Assertion(format!(
            "distinct project tabs collapsed to identical name '{}'",
            obs.tab_a_name
        )));
    }
    Ok(())
}

/// Pure read-only verifier ensuring selection focus, undo stacks, and 3D CAD revisions are isolated.
pub fn verify_tab_isolation(obs: &P47TabIsolationObs) -> Result<(), StepError> {
    if !obs.tab_a_focus_isolated || !obs.tab_b_focus_isolated {
        return Err(StepError::Assertion(format!(
            "inspector selection leaked across tabs (a_ok={}, b_ok={})",
            obs.tab_a_focus_isolated, obs.tab_b_focus_isolated
        )));
    }
    if obs.tab_a_undo_len == 0 || obs.tab_b_undo_len == 0 || !obs.tab_a_undo_isolated {
        return Err(StepError::Assertion(format!(
            "undo history not isolated across tabs (a_undo={}, b_undo={}, isolated={})",
            obs.tab_a_undo_len, obs.tab_b_undo_len, obs.tab_a_undo_isolated
        )));
    }
    if obs.tab_a_cad_rev == 0 || obs.tab_b_cad_rev == 0 || obs.tab_a_cad_rev == obs.tab_b_cad_rev {
        return Err(StepError::Assertion(format!(
            "3D viewport CAD revisions not isolated across tabs (rev_a={}, rev_b={})",
            obs.tab_a_cad_rev, obs.tab_b_cad_rev
        )));
    }
    Ok(())
}

fn then_verify_distinct_workspace_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .p47
        .tab_isolation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.tab_isolation".into()))?;
    verify_distinct_workspace_tabs(obs)
}

fn then_verify_tab_isolation(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .p47
        .tab_isolation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.tab_isolation".into()))?;
    verify_tab_isolation(obs)
}

fn given_two_distinct_saved_project_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    given_fresh_zero_tab_desktop_workspace(world)?;
    when_open_first_saved_project(world)?;
    when_open_second_saved_project(world)?;
    Ok(())
}

fn when_reopen_first_project_file(world: &mut BddWorld) -> Result<(), StepError> {
    let first_path = world
        .p47
        .saved_project_paths
        .first()
        .cloned()
        .ok_or_else(|| StepError::MissingState("first saved project path".into()))?;
    // Open via non-normalized canonical equivalent (`parent/./file`).
    let non_norm = first_path
        .parent()
        .map(|p| p.join(".").join(first_path.file_name().unwrap_or_default()))
        .unwrap_or(first_path);
    let P47GuiOutcome::OpenedTab(obs) = run_p47_gui(
        world,
        P47GuiRequest::OpenSavedProjectFile { path: non_norm },
    )?
    else {
        return Err(StepError::Execution("expected OpenedTab outcome".into()));
    };
    world.p47.duplicate_open_tab = Some(obs);
    Ok(())
}

/// Pure read-only verifier ensuring re-opening an already-open path focuses the existing tab.
pub fn verify_duplicate_open_focuses_existing(
    expected_tab_id: u64,
    expected_tab_count: usize,
    obs: &P47OpenedTabObs,
) -> Result<(), StepError> {
    if obs.tab_count != expected_tab_count {
        return Err(StepError::Assertion(format!(
            "re-opening existing project created duplicate tab (expected {expected_tab_count}, got {})",
            obs.tab_count
        )));
    }
    if obs.active_tab_id != Some(expected_tab_id) {
        return Err(StepError::Assertion(format!(
            "re-opening existing project did not focus tab {expected_tab_id} (got {:?})",
            obs.active_tab_id
        )));
    }
    Ok(())
}

fn then_verify_duplicate_open_focuses_existing_tab(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .p47
        .duplicate_open_tab
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.duplicate_open_tab".into()))?;
    let first_id = *world
        .p47
        .opened_tab_ids
        .first()
        .ok_or_else(|| StepError::MissingState("first opened tab id".into()))?;
    verify_duplicate_open_focuses_existing(first_id, 2, obs)
}

fn given_clean_and_two_dirty_project_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    given_fresh_zero_tab_desktop_workspace(world)?;
    for (slug, name, dims) in [
        ("clean_tab", "Clean Job", [36.0, 26.0, 8.0]),
        ("dirty_tab_1", "Dirty Job One", [42.0, 30.0, 10.0]),
        ("dirty_tab_2", "Dirty Job Two", [46.0, 34.0, 10.0]),
    ] {
        let path = write_saved_project_on_disk(world, slug, name, dims)?;
        world.p47.saved_project_paths.push(path.clone());
        let P47GuiOutcome::OpenedTab(obs) =
            run_p47_gui(world, P47GuiRequest::OpenSavedProjectFile { path })?
        else {
            return Err(StepError::Execution("expected OpenedTab outcome".into()));
        };
        if let Some(tid) = obs.active_tab_id {
            world.p47.opened_tab_ids.push(tid);
        }
    }
    let dirty_1 = world.p47.opened_tab_ids[1];
    let dirty_2 = world.p47.opened_tab_ids[2];
    let _ = run_p47_gui(
        world,
        P47GuiRequest::MarkTabDirtyViaEdit {
            tab_id: dirty_1,
            new_name: "Dirty Job One Modified".to_string(),
        },
    )?;
    let _ = run_p47_gui(
        world,
        P47GuiRequest::MarkTabDirtyViaEdit {
            tab_id: dirty_2,
            new_name: "Dirty Job Two Modified".to_string(),
        },
    )?;
    Ok(())
}

fn when_close_clean_project_tab(world: &mut BddWorld) -> Result<(), StepError> {
    let clean_id = *world
        .p47
        .opened_tab_ids
        .first()
        .ok_or_else(|| StepError::MissingState("clean tab id".into()))?;
    let P47GuiOutcome::TabClosed(obs) = run_p47_gui(
        world,
        P47GuiRequest::CloseTabWithChoice {
            tab_id: clean_id,
            choice: P47DirtyCloseChoice::CleanImmediate,
        },
    )?
    else {
        return Err(StepError::Execution("expected TabClosed outcome".into()));
    };
    world.p47.close_clean_obs = Some(obs);
    Ok(())
}

fn when_close_dirty_tab_and_cancel(world: &mut BddWorld) -> Result<(), StepError> {
    let dirty_1 = world.p47.opened_tab_ids[1];
    let P47GuiOutcome::TabClosed(obs) = run_p47_gui(
        world,
        P47GuiRequest::CloseTabWithChoice {
            tab_id: dirty_1,
            choice: P47DirtyCloseChoice::Cancel,
        },
    )?
    else {
        return Err(StepError::Execution("expected TabClosed outcome".into()));
    };
    world.p47.close_cancel_obs = Some(obs);
    Ok(())
}

fn when_close_dirty_tab_and_discard(world: &mut BddWorld) -> Result<(), StepError> {
    let dirty_1 = world.p47.opened_tab_ids[1];
    let P47GuiOutcome::TabClosed(obs) = run_p47_gui(
        world,
        P47GuiRequest::CloseTabWithChoice {
            tab_id: dirty_1,
            choice: P47DirtyCloseChoice::Discard,
        },
    )?
    else {
        return Err(StepError::Execution("expected TabClosed outcome".into()));
    };
    world.p47.close_discard_obs = Some(obs);
    Ok(())
}

fn when_close_remaining_dirty_tab_and_save(world: &mut BddWorld) -> Result<(), StepError> {
    let dirty_2 = world.p47.opened_tab_ids[2];
    let P47GuiOutcome::TabClosed(obs) = run_p47_gui(
        world,
        P47GuiRequest::CloseTabWithChoice {
            tab_id: dirty_2,
            choice: P47DirtyCloseChoice::Save,
        },
    )?
    else {
        return Err(StepError::Execution("expected TabClosed outcome".into()));
    };
    world.p47.close_save_obs = Some(obs);
    Ok(())
}

/// Pure read-only verifier for closing a clean tab without prompting.
pub fn verify_clean_tab_closed_immediately(obs: &P47TabCloseObs) -> Result<(), StepError> {
    if obs.prompted_unsaved {
        return Err(StepError::Assertion(
            "closing a clean tab unexpectedly displayed unsaved-changes prompt".into(),
        ));
    }
    if obs.tab_still_open {
        return Err(StepError::Assertion(
            "clean tab remained open after close request".into(),
        ));
    }
    Ok(())
}

/// Pure read-only verifier for Cancel, Discard, and Save dirty-tab close outcomes.
pub fn verify_dirty_tab_close_outcomes(
    cancel: &P47TabCloseObs,
    discard: &P47TabCloseObs,
    save: &P47TabCloseObs,
) -> Result<(), StepError> {
    if !cancel.prompted_unsaved || !cancel.tab_still_open {
        return Err(StepError::Assertion(format!(
            "Cancel on dirty tab must prompt and preserve the tab: {cancel:?}"
        )));
    }
    if !discard.prompted_unsaved || discard.tab_still_open {
        return Err(StepError::Assertion(format!(
            "Discard on dirty tab must prompt and close the tab: {discard:?}"
        )));
    }
    if !save.prompted_unsaved || save.tab_still_open || !save.saved_to_disk_ok {
        return Err(StepError::Assertion(format!(
            "Save & Close on dirty tab must prompt, save, and close the tab: {save:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier ensuring closing the final tab returns to the zero-tab Welcome View.
pub fn verify_final_tab_close_returns_welcome(obs: &P47TabCloseObs) -> Result<(), StepError> {
    if obs.tab_count != 0 || !obs.is_welcome_view {
        return Err(StepError::Assertion(format!(
            "closing final tab did not return to zero-tab Welcome View: {obs:?}"
        )));
    }
    Ok(())
}

fn then_verify_clean_tab_closed_immediately(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .p47
        .close_clean_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.close_clean_obs".into()))?;
    verify_clean_tab_closed_immediately(obs)
}

fn then_verify_dirty_tab_close_outcomes(world: &mut BddWorld) -> Result<(), StepError> {
    let cancel = world
        .p47
        .close_cancel_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.close_cancel_obs".into()))?;
    let discard = world
        .p47
        .close_discard_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.close_discard_obs".into()))?;
    let save = world
        .p47
        .close_save_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.close_save_obs".into()))?;
    verify_dirty_tab_close_outcomes(cancel, discard, save)
}

fn then_verify_final_tab_close_returns_welcome(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .p47
        .close_save_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.close_save_obs".into()))?;
    verify_final_tab_close_returns_welcome(obs)
}

fn given_multiple_tabs_with_unsaved_changes(world: &mut BddWorld) -> Result<(), StepError> {
    given_clean_and_two_dirty_project_tabs(world)
}

fn when_inspect_tab_bar_in_theme(
    world: &mut BddWorld,
    theme: WorkspaceThemeKind,
) -> Result<(), StepError> {
    let app_theme = match theme {
        WorkspaceThemeKind::Light => AppTheme::Light,
        WorkspaceThemeKind::Dark => AppTheme::Dark,
    };
    let P47GuiOutcome::TabBarTheme(obs) = run_p47_gui(
        world,
        P47GuiRequest::InspectTabBarTheme { theme: app_theme },
    )?
    else {
        return Err(StepError::Execution("expected TabBarTheme outcome".into()));
    };
    world.p47.tab_bar_themes.push(obs);
    Ok(())
}

fn when_close_all_tabs_and_resolve(world: &mut BddWorld) -> Result<(), StepError> {
    let P47GuiOutcome::ClosedAllTabs(obs) =
        run_p47_gui(world, P47GuiRequest::CloseAllTabsAndResolve)?
    else {
        return Err(StepError::Execution(
            "expected ClosedAllTabs outcome".into(),
        ));
    };
    world.p47.close_all_obs = Some(obs);
    Ok(())
}

/// Pure read-only verifier ensuring top project tab bar height stays stable (`<= 1.0 px`) with zero
/// missing glyphs across both Light and Dark themes.
pub fn verify_tab_bar_theme_stability(obs_list: &[P47TabBarThemeObs]) -> Result<(), StepError> {
    if obs_list.len() < 2 {
        return Err(StepError::Assertion(format!(
            "expected tab bar inspected across both light and dark themes, got {}",
            obs_list.len()
        )));
    }
    for obs in obs_list {
        if !obs.tab_bar_rendered || obs.heights_px.len() < 8 {
            return Err(StepError::Assertion(format!(
                "tab bar did not render across multi-frame audit in '{}' theme",
                obs.theme_label
            )));
        }
        if obs.max_drift_px > 1.0 {
            return Err(StepError::Assertion(format!(
                "tab bar height drifted {:.2} px (> 1.0 px) in '{}' theme",
                obs.max_drift_px, obs.theme_label
            )));
        }
        if !obs.exotic_glyph_violations.is_empty() {
            return Err(StepError::Assertion(format!(
                "tab bar rendered exotic glyphs in '{}' theme: {:?}",
                obs.theme_label, obs.exotic_glyph_violations
            )));
        }
    }
    Ok(())
}

/// Pure read-only verifier for `Close All Tabs` returning cleanly to the zero-tab Welcome screen.
pub fn verify_close_all_tabs_outcome(obs: &P47CloseAllTabsObs) -> Result<(), StepError> {
    if !obs.prompted_unsaved {
        return Err(StepError::Assertion(
            "Close All Tabs with dirty tabs did not show unsaved-changes confirmation prompt"
                .into(),
        ));
    }
    if obs.final_tab_count != 0 || !obs.returned_to_welcome || !obs.tab_bar_hidden {
        return Err(StepError::Assertion(format!(
            "Close All Tabs did not return cleanly to zero-tab Welcome View: {obs:?}"
        )));
    }
    Ok(())
}

fn then_verify_tab_bar_stable_across_themes(world: &mut BddWorld) -> Result<(), StepError> {
    verify_tab_bar_theme_stability(&world.p47.tab_bar_themes)
}

fn then_verify_close_all_tabs_returns_welcome(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .p47
        .close_all_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.close_all_obs".into()))?;
    verify_close_all_tabs_outcome(obs)
}

// ── Setup Inspector Patterns, 2D Sheet Nesting, & Shared Holding Tabs UI ─────────────────────────

fn undo_p47_inspector_pattern(world: &mut BddWorld) -> Result<(), StepError> {
    let P47GuiOutcome::InspectorPatternUndone {
        placement_count_after_undo,
        undo_succeeded,
    } = run_p47_gui(world, P47GuiRequest::UndoInspectorPattern)?
    else {
        return Err(StepError::Execution(
            "expected InspectorPatternUndone outcome".into(),
        ));
    };
    world.p47.inspector_undo_count = Some(placement_count_after_undo);
    world.p47.inspector_undo_ok = undo_succeeded;
    Ok(())
}

fn when_apply_pattern_from_setup_inspector(
    world: &mut BddWorld,
    mode: PartPatternUiMode,
) -> Result<(), StepError> {
    let P47GuiOutcome::InspectorPattern(obs) =
        run_p47_gui(world, P47GuiRequest::ApplyInspectorPattern { mode })?
    else {
        return Err(StepError::Execution(
            "expected InspectorPattern outcome".into(),
        ));
    };
    world.p47.inspector_pattern_runs.push(obs);
    world.gui_state.inspectors_modals.undo_hook = Some(undo_p47_inspector_pattern);
    Ok(())
}

/// Pure read-only verifier for Setup Inspector pattern controls + undo reversion.
pub fn verify_inspector_patterns_and_undo(
    runs: &[P47InspectorPatternObs],
    undo_ok: bool,
    undo_count: Option<usize>,
) -> Result<(), StepError> {
    if runs.len() < 3 {
        return Err(StepError::Assertion(format!(
            "expected all 3 pattern modes (rectangular, polar, mirrored) applied from Setup Inspector, got {}",
            runs.len()
        )));
    }
    for run in runs {
        if run.placement_count_after <= 1 {
            return Err(StepError::Assertion(format!(
                "Setup Inspector pattern {:?} did not expand placed instances (count={})",
                run.mode, run.placement_count_after
            )));
        }
        if run.mode == PartPatternUiMode::Mirrored && !run.has_mirrored_placement {
            return Err(StepError::Assertion(
                "Setup Inspector mirrored pattern produced no mirrored placement".into(),
            ));
        }
    }
    let last_before = runs.last().map_or(0, |r| r.placement_count_before);
    let after_undo = undo_count.ok_or_else(|| {
        StepError::Assertion("missing undo placement count after Setup Inspector pattern".into())
    })?;
    if !undo_ok || after_undo != last_before {
        return Err(StepError::Assertion(format!(
            "undo after Setup Inspector pattern failed to restore placement count {last_before} (undo_ok={undo_ok}, after_undo={after_undo})"
        )));
    }
    Ok(())
}

fn then_verify_inspector_patterns_and_undo(world: &mut BddWorld) -> Result<(), StepError> {
    verify_inspector_patterns_and_undo(
        &world.p47.inspector_pattern_runs,
        world.p47.inspector_undo_ok,
        world.p47.inspector_undo_count,
    )
}

fn given_workspace_with_multiple_parts_and_contour(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = run_p47_gui(
        world,
        P47GuiRequest::SeedMultiPartWorkspace {
            with_contour_op: true,
        },
    )?;
    Ok(())
}

fn when_configure_inspector_nesting(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = run_p47_gui(
        world,
        P47GuiRequest::ConfigureInspectorNesting {
            sheet_width_mm: 110.0,
            sheet_height_mm: 85.0,
            spacing_mm: 6.0,
            overflow_qty: 6,
        },
    )?;
    world.p47.inspector_nesting_configured = true;
    Ok(())
}

fn when_run_inspector_nesting(world: &mut BddWorld) -> Result<(), StepError> {
    let P47GuiOutcome::InspectorNestingRun(obs) =
        run_p47_gui(world, P47GuiRequest::RunInspectorNesting)?
    else {
        return Err(StepError::Execution(
            "expected InspectorNestingRun outcome".into(),
        ));
    };
    world.p47.inspector_nesting_run = Some(obs);
    Ok(())
}

/// Pure read-only verifier for Setup Inspector 2D sheet nesting utilization & overflow feedback.
pub fn verify_inspector_nesting_feedback(obs: &P47InspectorNestingObs) -> Result<(), StepError> {
    let rep = obs.report.as_ref().ok_or_else(|| {
        StepError::Assertion("Setup Inspector nesting run did not store a SheetNestReport".into())
    })?;
    if rep.placed_count == 0 || rep.utilization_pct <= 0.0 {
        return Err(StepError::Assertion(format!(
            "Setup Inspector nesting reported invalid utilization/placement: placed={} util={:.2}%",
            rep.placed_count, rep.utilization_pct
        )));
    }
    if rep.unplaced_overflow.is_empty() {
        return Err(StepError::Assertion(
            "expected unplaced overflow parts on undersized sheet in Setup Inspector".into(),
        ));
    }
    if !obs.rendered_utilization_text || !obs.rendered_overflow_text {
        return Err(StepError::Assertion(format!(
            "Setup Inspector omitted rendered utilization/overflow feedback (util_rendered={}, overflow_rendered={}, status={:?})",
            obs.rendered_utilization_text, obs.rendered_overflow_text, obs.status_text
        )));
    }
    Ok(())
}

fn then_verify_inspector_nesting_utilization_and_overflow(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let obs = world
        .p47
        .inspector_nesting_run
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.inspector_nesting_run".into()))?;
    verify_inspector_nesting_feedback(obs)
}

fn when_enable_shared_tabs_in_contour_inspector(world: &mut BddWorld) -> Result<(), StepError> {
    let P47GuiOutcome::SharedTabsEnabled(obs) =
        run_p47_gui(world, P47GuiRequest::EnableSharedTabsInInspector)?
    else {
        return Err(StepError::Execution(
            "expected SharedTabsEnabled outcome".into(),
        ));
    };
    world.p47.shared_tabs_ui = Some(obs);
    Ok(())
}

fn when_inspect_nesting_and_shared_tabs_stability(world: &mut BddWorld) -> Result<(), StepError> {
    let P47GuiOutcome::InspectorStability(obs) =
        run_p47_gui(world, P47GuiRequest::InspectNestingAndSharedTabsStability)?
    else {
        return Err(StepError::Execution(
            "expected InspectorStability outcome".into(),
        ));
    };
    world.p47.inspector_stability = Some(obs);
    Ok(())
}

/// Pure read-only verifier ensuring shared holding tabs are enabled on the Contour2D operation.
pub fn verify_shared_tabs_ui_enabled(obs: &P47SharedTabsUiObs) -> Result<(), StepError> {
    if !obs.tabs_enabled || !obs.shared_tabs_enabled {
        return Err(StepError::Assertion(format!(
            "Contour2D shared holding tabs not enabled via Operation Inspector: {obs:?}"
        )));
    }
    if !obs.silhouettes_selected {
        return Err(StepError::Assertion(
            "PartOuterSilhouettes not selected via Contour2D Geometry tab".into(),
        ));
    }
    Ok(())
}

/// Pure read-only verifier ensuring pattern, nesting, and shared-tab inspectors maintain `<= 1.0 px`
/// multi-frame layout stability and zero exotic glyphs.
pub fn verify_inspector_ui_stability(obs: &P47InspectorStabilityObs) -> Result<(), StepError> {
    if obs.frames_checked < 8 {
        return Err(StepError::Assertion(format!(
            "expected >= 8 stability frames checked, got {}",
            obs.frames_checked
        )));
    }
    if obs.setup_pattern_max_drift_px > 1.0
        || obs.setup_nesting_max_drift_px > 1.0
        || obs.contour_passes_max_drift_px > 1.0
    {
        return Err(StepError::Assertion(format!(
            "inspector layout drift exceeded 1.0 px: pattern={:.2}, nesting={:.2}, contour_passes={:.2}",
            obs.setup_pattern_max_drift_px,
            obs.setup_nesting_max_drift_px,
            obs.contour_passes_max_drift_px
        )));
    }
    if !obs.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "inspector controls rendered banned exotic glyphs: {:?}",
            obs.exotic_glyph_violations
        )));
    }
    Ok(())
}

fn then_verify_shared_tabs_enabled_on_contour(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .p47
        .shared_tabs_ui
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.shared_tabs_ui".into()))?;
    verify_shared_tabs_ui_enabled(obs)
}

fn then_verify_nesting_and_shared_tabs_ui_stability(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .p47
        .inspector_stability
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.inspector_stability".into()))?;
    verify_inspector_ui_stability(obs)
}
