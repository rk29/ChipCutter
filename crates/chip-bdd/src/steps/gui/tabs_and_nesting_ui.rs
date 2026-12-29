//! Phase 47 (`p47-m6`) `@gui` BDD steps for:
//! - `behavior/gui/tabbed_multi_project_workspace.feature` (5 scenarios)
//! - `behavior/gui/nesting_patterns_and_shared_tabs_ui.feature` (3 scenarios)
//!
//! Routes 100% through `world.driver.open_welcome_desktop_session(...)` and
//! `world.driver.nesting_patterns_gui_execute(...)` (returns `NotApplicableToDriver` on non-GUI drivers).

use std::path::PathBuf;

use chip_gui::theme::AppTheme;
use chip_project::{
    ModelEntry, ProjectDocument, compute_sha256_hex, create_private_temp_extract_dir,
};

use crate::{
    builders::geometry::build_parametric_plate_step,
    driver::nesting_patterns_types::{
        NestingPatternsGuiOutcome, NestingPatternsGuiRequest, P47CloseAllTabsObs,
        P47DirtyCloseChoice, P47InspectorNestingObs, P47InspectorStabilityObs, P47OpenedTabObs,
        P47PatternMeasureObs, P47PatternUndoObs, P47SharedTabsUiObs, P47TabBarThemeObs,
        P47TabCloseObs, P47TabIsolationObs, P47TabUndoIsolationObs, P47ZeroTabWelcomeObs,
    },
    registry::{StepError, StepRegistry},
    steps::params::{PartPatternUiMode, WorkspaceThemeKind},
    template::StepArgs,
    world::BddWorld,
};

#[cfg(test)]
use crate::driver::nesting_patterns_types::P47InspectorPatternObs;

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

    reg.given(
        "distinct edits and selections have been made in each open project tab",
        given_distinct_edits_in_each_tab,
    );
    reg.when(
        "I switch tabs after editing distinct items in each project tab",
        when_edit_select_and_switch_tabs,
    );
    reg.then(
        "each open project appears in its own workspace tab",
        then_verify_distinct_workspace_tabs,
    );
    reg.then(
        "switching between open workspace tabs isolates each tab's active selection and 3D viewport geometry",
        then_verify_tab_isolation,
    );
    reg.then(
        "the active tab reflects the undone state",
        then_verify_active_tab_undone,
    );
    reg.then(
        "the other open tab preserves its edit history",
        then_verify_other_tab_edit_history_preserved,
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
    reg.given(
        "an open desktop workspace with a single edited project tab with unsaved changes",
        given_single_dirty_project_tab,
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
        "canceling the confirmation prompt preserves the edited project tab open",
        then_verify_cancel_preserves_dirty_tab,
    );
    reg.then(
        "choosing discard prompts for unsaved changes and closes the edited project tab",
        then_verify_discard_closes_dirty_tab,
    );
    reg.then(
        "choosing save prompts, writes the edited project to disk, and closes the tab",
        then_verify_save_closes_dirty_tab,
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
        "the workspace project tab bar maintains height drift within 1 px and zero missing glyphs",
        then_verify_single_theme_tab_bar_stable,
    );
    reg.then(
        "closing all open project tabs closes every tab and returns the main window to the Welcome screen with 0 open tabs",
        then_verify_close_all_tabs_returns_welcome,
    );

    // ── nesting_patterns_and_shared_tabs_ui.feature ─────────────────────────────────────────────
    reg.given_template(
        "a {cols:usize} by {rows:usize} rectangular-array pattern with X spacing {dx:VarNum} mm and Y spacing {dy:VarNum} mm has been applied in the Setup Inspector",
        given_rect_pattern_applied,
    );
    reg.when_template(
        "I apply a {cols:usize} by {rows:usize} rectangular-array pattern with X spacing {dx:VarNum} mm and Y spacing {dy:VarNum} mm in the Setup Inspector",
        when_apply_rect_pattern_in_inspector,
    );
    reg.when_template(
        "I apply a {count:usize}-instance rotating polar-array pattern with orbit radius {radius:VarNum} mm in the Setup Inspector",
        when_apply_polar_pattern_in_inspector,
    );
    reg.when_template(
        "I apply an X-axis mirrored pattern at line offset {offset:VarNum} mm in the Setup Inspector",
        when_apply_mirror_x_pattern_in_inspector,
    );
    reg.then_template(
        "the active setup contains {count:usize} placed instance(s)",
        then_verify_active_setup_instance_count,
    );
    reg.then_template(
        "the Measure tool reports {dx:VarNum} mm horizontal and 0 mm vertical spacing along rows",
        then_verify_rect_pattern_row_gaps,
    );
    reg.then_template(
        "the Measure tool reports {dy:VarNum} mm vertical spacing between rows",
        then_verify_rect_pattern_col_gap,
    );
    reg.then_template(
        "the Measure tool reports radial distance {radius:VarNum} mm from pattern center to all {count:usize} instances spaced 60 degrees apart with matching rotation",
        then_verify_polar_pattern_measured_radius,
    );
    reg.then(
        "the Measure tool reports the mirrored twin flagged mirrored across X",
        then_verify_mirror_x_flagged,
    );
    reg.then_template(
        "the mirrored twin is equidistant from X equals {offset:VarNum} mm with matching Y and Z",
        then_verify_mirror_x_equidistant,
    );
    reg.then(
        "the active setup contains 1 placed instance at the original pre-pattern position and orientation",
        then_verify_pattern_undo_restored_pose,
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
        "the Setup Inspector reports utilization in 0 to 100 percent, placed parts within sheet bounds, and exact unplaced overflow count",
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
        "I inspect the Setup Inspector pattern and nesting controls",
        when_inspect_setup_pattern_nesting_stability,
    );
    reg.then(
        "shared holding tabs are enabled on the contour operation",
        then_verify_shared_tabs_enabled_on_contour,
    );
    reg.then(
        "the Contour Operation Inspector shared-tab controls maintain layout drift within 1 px and zero exotic glyphs",
        then_verify_contour_shared_tabs_stability,
    );
    reg.then(
        "the Setup Inspector pattern and nesting controls maintain layout drift within 1 px",
        then_verify_setup_pattern_nesting_drift,
    );
    reg.then(
        "the Setup Inspector pattern and nesting controls render with zero exotic glyphs",
        then_verify_setup_pattern_nesting_glyphs,
    );
}

fn run_p47_gui(
    world: &mut BddWorld,
    req: NestingPatternsGuiRequest,
) -> Result<NestingPatternsGuiOutcome, StepError> {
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
    let out = world.driver.nesting_patterns_gui_execute(app, &ctx, req)?;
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

    world.nesting_patterns.temp_dir_paths.push(dir);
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
    let NestingPatternsGuiOutcome::ZeroTabWelcome(obs) =
        run_p47_gui(world, NestingPatternsGuiRequest::InspectZeroTabWelcome)?
    else {
        return Err(StepError::Execution(
            "expected ZeroTabWelcome outcome".into(),
        ));
    };
    world.nesting_patterns.zero_tab_welcome = Some(obs);
    Ok(())
}

fn when_open_first_saved_project(world: &mut BddWorld) -> Result<(), StepError> {
    let path =
        write_saved_project_on_disk(world, "alpha_job", "Alpha Bracket", [48.0, 32.0, 10.0])?;
    world
        .nesting_patterns
        .saved_project_paths
        .push(path.clone());
    let NestingPatternsGuiOutcome::OpenedTab(obs) = run_p47_gui(
        world,
        NestingPatternsGuiRequest::OpenSavedProjectFile { path },
    )?
    else {
        return Err(StepError::Execution("expected OpenedTab outcome".into()));
    };
    if let Some(tid) = obs.active_tab_id {
        world.nesting_patterns.opened_tab_ids.push(tid);
    }
    world.nesting_patterns.first_open_tab = Some(obs);
    Ok(())
}

fn when_open_second_saved_project(world: &mut BddWorld) -> Result<(), StepError> {
    let path = write_saved_project_on_disk(world, "beta_job", "Beta Housing", [54.0, 38.0, 12.0])?;
    world
        .nesting_patterns
        .saved_project_paths
        .push(path.clone());
    let NestingPatternsGuiOutcome::OpenedTab(obs) = run_p47_gui(
        world,
        NestingPatternsGuiRequest::OpenSavedProjectFile { path },
    )?
    else {
        return Err(StepError::Execution("expected OpenedTab outcome".into()));
    };
    if let Some(tid) = obs.active_tab_id {
        world.nesting_patterns.opened_tab_ids.push(tid);
    }
    world.nesting_patterns.second_open_tab = Some(obs);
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
        .nesting_patterns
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
        .nesting_patterns
        .first_open_tab
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.first_open_tab".into()))?;
    verify_first_workspace_tab_opened(obs)
}

fn undo_active_tab_isolation(world: &mut BddWorld) -> Result<(), StepError> {
    if world.nesting_patterns.opened_tab_ids.len() < 2 {
        return Err(StepError::MissingState("two opened tab IDs".into()));
    }
    let tab_a_id = world.nesting_patterns.opened_tab_ids[0];
    let tab_b_id = world.nesting_patterns.opened_tab_ids[1];
    let NestingPatternsGuiOutcome::TabUndoIsolation(obs) = run_p47_gui(
        world,
        NestingPatternsGuiRequest::UndoActiveTabIsolation {
            tab_a_id,
            tab_b_id,
            expected_tab_a_original: "Alpha Bracket".to_string(),
            expected_tab_b_edited: "Beta Housing Edited".to_string(),
        },
    )?
    else {
        return Err(StepError::Execution(
            "expected TabUndoIsolation outcome".into(),
        ));
    };
    world.nesting_patterns.tab_undo_isolation = Some(obs);
    Ok(())
}

fn given_distinct_edits_in_each_tab(world: &mut BddWorld) -> Result<(), StepError> {
    when_edit_select_and_switch_tabs(world)?;
    world.gui_state.inspectors_modals.undo_hook = Some(undo_active_tab_isolation);
    Ok(())
}

/// Pure read-only verifier proving undoing in the active tab restores only that tab.
pub fn verify_active_tab_undone(obs: &P47TabUndoIsolationObs) -> Result<(), StepError> {
    if !obs.undo_succeeded {
        return Err(StepError::Assertion(
            "undo in active tab A reported failure".into(),
        ));
    }
    if obs.tab_a_name_after_undo != obs.expected_tab_a_original {
        return Err(StepError::Assertion(format!(
            "undo did not restore tab A original name '{}' (got '{}')",
            obs.expected_tab_a_original, obs.tab_a_name_after_undo
        )));
    }
    Ok(())
}

pub fn verify_other_tab_edit_history_preserved(
    obs: &P47TabUndoIsolationObs,
) -> Result<(), StepError> {
    if obs.tab_b_name_after_undo != obs.expected_tab_b_edited || obs.tab_b_undo_len_after == 0 {
        return Err(StepError::Assertion(format!(
            "undo in tab A leaked into tab B (got name='{}', expected='{}', undo_len={})",
            obs.tab_b_name_after_undo, obs.expected_tab_b_edited, obs.tab_b_undo_len_after
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_tab_undo_isolation(obs: &P47TabUndoIsolationObs) -> Result<(), StepError> {
    verify_active_tab_undone(obs)?;
    verify_other_tab_edit_history_preserved(obs)
}

fn then_verify_active_tab_undone(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .nesting_patterns
        .tab_undo_isolation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.tab_undo_isolation".into()))?;
    verify_active_tab_undone(obs)
}

fn then_verify_other_tab_edit_history_preserved(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .nesting_patterns
        .tab_undo_isolation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.tab_undo_isolation".into()))?;
    verify_other_tab_edit_history_preserved(obs)
}

fn given_single_dirty_project_tab(world: &mut BddWorld) -> Result<(), StepError> {
    given_fresh_zero_tab_desktop_workspace(world)?;
    let path = write_saved_project_on_disk(
        world,
        "dirty_single",
        "Dirty Single Job",
        [46.0, 34.0, 10.0],
    )?;
    world
        .nesting_patterns
        .saved_project_paths
        .push(path.clone());
    let NestingPatternsGuiOutcome::OpenedTab(obs) = run_p47_gui(
        world,
        NestingPatternsGuiRequest::OpenSavedProjectFile { path },
    )?
    else {
        return Err(StepError::Execution("expected OpenedTab outcome".into()));
    };
    let tid = obs
        .active_tab_id
        .ok_or_else(|| StepError::MissingState("active tab id".into()))?;
    world.nesting_patterns.opened_tab_ids.push(tid);
    let _ = run_p47_gui(
        world,
        NestingPatternsGuiRequest::MarkTabDirtyViaEdit {
            tab_id: tid,
            new_name: "Dirty Single Job Modified".to_string(),
        },
    )?;
    Ok(())
}

fn when_edit_select_and_switch_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    if world.nesting_patterns.opened_tab_ids.len() < 2 {
        return Err(StepError::MissingState("two opened tab IDs".into()));
    }
    let tab_a_id = world.nesting_patterns.opened_tab_ids[0];
    let tab_b_id = world.nesting_patterns.opened_tab_ids[1];
    let NestingPatternsGuiOutcome::TabIsolation(obs) = run_p47_gui(
        world,
        NestingPatternsGuiRequest::EditSelectAndSwitchTabs {
            tab_a_id,
            tab_b_id,
            rename_a: "Alpha Bracket Edited".to_string(),
            rename_b: "Beta Housing Edited".to_string(),
        },
    )?
    else {
        return Err(StepError::Execution("expected TabIsolation outcome".into()));
    };
    world.nesting_patterns.tab_isolation = Some(obs);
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
        .nesting_patterns
        .tab_isolation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.tab_isolation".into()))?;
    verify_distinct_workspace_tabs(obs)
}

fn then_verify_tab_isolation(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .nesting_patterns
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
        .nesting_patterns
        .saved_project_paths
        .first()
        .cloned()
        .ok_or_else(|| StepError::MissingState("first saved project path".into()))?;
    // Open via non-normalized canonical equivalent (`parent/./file`).
    let non_norm = first_path
        .parent()
        .map(|p| p.join(".").join(first_path.file_name().unwrap_or_default()))
        .unwrap_or(first_path);
    let NestingPatternsGuiOutcome::OpenedTab(obs) = run_p47_gui(
        world,
        NestingPatternsGuiRequest::OpenSavedProjectFile { path: non_norm },
    )?
    else {
        return Err(StepError::Execution("expected OpenedTab outcome".into()));
    };
    world.nesting_patterns.duplicate_open_tab = Some(obs);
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
        .nesting_patterns
        .duplicate_open_tab
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.duplicate_open_tab".into()))?;
    let first_id = *world
        .nesting_patterns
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
        world
            .nesting_patterns
            .saved_project_paths
            .push(path.clone());
        let NestingPatternsGuiOutcome::OpenedTab(obs) = run_p47_gui(
            world,
            NestingPatternsGuiRequest::OpenSavedProjectFile { path },
        )?
        else {
            return Err(StepError::Execution("expected OpenedTab outcome".into()));
        };
        if let Some(tid) = obs.active_tab_id {
            world.nesting_patterns.opened_tab_ids.push(tid);
        }
    }
    let dirty_1 = world.nesting_patterns.opened_tab_ids[1];
    let dirty_2 = world.nesting_patterns.opened_tab_ids[2];
    let _ = run_p47_gui(
        world,
        NestingPatternsGuiRequest::MarkTabDirtyViaEdit {
            tab_id: dirty_1,
            new_name: "Dirty Job One Modified".to_string(),
        },
    )?;
    let _ = run_p47_gui(
        world,
        NestingPatternsGuiRequest::MarkTabDirtyViaEdit {
            tab_id: dirty_2,
            new_name: "Dirty Job Two Modified".to_string(),
        },
    )?;
    Ok(())
}

fn when_close_clean_project_tab(world: &mut BddWorld) -> Result<(), StepError> {
    let clean_id = *world
        .nesting_patterns
        .opened_tab_ids
        .first()
        .ok_or_else(|| StepError::MissingState("clean tab id".into()))?;
    let NestingPatternsGuiOutcome::TabClosed(obs) = run_p47_gui(
        world,
        NestingPatternsGuiRequest::CloseTabWithChoice {
            tab_id: clean_id,
            choice: P47DirtyCloseChoice::CleanImmediate,
        },
    )?
    else {
        return Err(StepError::Execution("expected TabClosed outcome".into()));
    };
    world.nesting_patterns.close_clean_obs = Some(obs);
    Ok(())
}

fn when_close_dirty_tab_and_cancel(world: &mut BddWorld) -> Result<(), StepError> {
    let dirty_1 = world.nesting_patterns.opened_tab_ids[1];
    let NestingPatternsGuiOutcome::TabClosed(obs) = run_p47_gui(
        world,
        NestingPatternsGuiRequest::CloseTabWithChoice {
            tab_id: dirty_1,
            choice: P47DirtyCloseChoice::Cancel,
        },
    )?
    else {
        return Err(StepError::Execution("expected TabClosed outcome".into()));
    };
    world.nesting_patterns.close_cancel_obs = Some(obs);
    Ok(())
}

fn when_close_dirty_tab_and_discard(world: &mut BddWorld) -> Result<(), StepError> {
    let dirty_1 = world.nesting_patterns.opened_tab_ids[1];
    let NestingPatternsGuiOutcome::TabClosed(obs) = run_p47_gui(
        world,
        NestingPatternsGuiRequest::CloseTabWithChoice {
            tab_id: dirty_1,
            choice: P47DirtyCloseChoice::Discard,
        },
    )?
    else {
        return Err(StepError::Execution("expected TabClosed outcome".into()));
    };
    world.nesting_patterns.close_discard_obs = Some(obs);
    Ok(())
}

fn when_close_remaining_dirty_tab_and_save(world: &mut BddWorld) -> Result<(), StepError> {
    let dirty_id = *world
        .nesting_patterns
        .opened_tab_ids
        .last()
        .ok_or_else(|| StepError::MissingState("dirty tab id".into()))?;
    let NestingPatternsGuiOutcome::TabClosed(obs) = run_p47_gui(
        world,
        NestingPatternsGuiRequest::CloseTabWithChoice {
            tab_id: dirty_id,
            choice: P47DirtyCloseChoice::Save,
        },
    )?
    else {
        return Err(StepError::Execution("expected TabClosed outcome".into()));
    };
    world.nesting_patterns.close_save_obs = Some(obs);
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

/// Pure read-only verifier for canceling a dirty-tab close prompt.
pub fn verify_cancel_dirty_tab_close(cancel: &P47TabCloseObs) -> Result<(), StepError> {
    if !cancel.prompted_unsaved || !cancel.tab_still_open {
        return Err(StepError::Assertion(format!(
            "Cancel on dirty tab must prompt and preserve the tab: {cancel:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for discarding a dirty tab.
pub fn verify_discard_dirty_tab_close(discard: &P47TabCloseObs) -> Result<(), StepError> {
    if !discard.prompted_unsaved || discard.tab_still_open {
        return Err(StepError::Assertion(format!(
            "Discard on dirty tab must prompt and close the tab: {discard:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for saving and closing a dirty tab.
pub fn verify_save_dirty_tab_close(save: &P47TabCloseObs) -> Result<(), StepError> {
    if !save.prompted_unsaved || save.tab_still_open || !save.saved_to_disk_ok {
        return Err(StepError::Assertion(format!(
            "Save & Close on dirty tab must prompt, save, and close the tab: {save:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Cancel, Discard, and Save dirty-tab close outcomes.
#[cfg(test)]
pub fn verify_dirty_tab_close_outcomes(
    cancel: &P47TabCloseObs,
    discard: &P47TabCloseObs,
    save: &P47TabCloseObs,
) -> Result<(), StepError> {
    verify_cancel_dirty_tab_close(cancel)?;
    verify_discard_dirty_tab_close(discard)?;
    verify_save_dirty_tab_close(save)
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
        .nesting_patterns
        .close_clean_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.close_clean_obs".into()))?;
    verify_clean_tab_closed_immediately(obs)
}

fn then_verify_cancel_preserves_dirty_tab(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .nesting_patterns
        .close_cancel_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.close_cancel_obs".into()))?;
    verify_cancel_dirty_tab_close(obs)
}

fn then_verify_discard_closes_dirty_tab(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .nesting_patterns
        .close_discard_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.close_discard_obs".into()))?;
    verify_discard_dirty_tab_close(obs)
}

fn then_verify_save_closes_dirty_tab(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .nesting_patterns
        .close_save_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.close_save_obs".into()))?;
    verify_save_dirty_tab_close(obs)
}

fn then_verify_final_tab_close_returns_welcome(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .nesting_patterns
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
    let NestingPatternsGuiOutcome::TabBarTheme(obs) = run_p47_gui(
        world,
        NestingPatternsGuiRequest::InspectTabBarTheme { theme: app_theme },
    )?
    else {
        return Err(StepError::Execution("expected TabBarTheme outcome".into()));
    };
    world.nesting_patterns.tab_bar_themes.push(obs);
    Ok(())
}

fn when_close_all_tabs_and_resolve(world: &mut BddWorld) -> Result<(), StepError> {
    let NestingPatternsGuiOutcome::ClosedAllTabs(obs) =
        run_p47_gui(world, NestingPatternsGuiRequest::CloseAllTabsAndResolve)?
    else {
        return Err(StepError::Execution(
            "expected ClosedAllTabs outcome".into(),
        ));
    };
    world.nesting_patterns.close_all_obs = Some(obs);
    Ok(())
}

/// Pure read-only verifier ensuring top project tab bar height stays stable (`<= 1.0 px`) with zero
/// missing glyphs in a single theme.
pub fn verify_single_theme_tab_bar_stability(obs: &P47TabBarThemeObs) -> Result<(), StepError> {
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
    Ok(())
}

/// Pure read-only verifier ensuring top project tab bar height stays stable (`<= 1.0 px`) with zero
/// missing glyphs across both Light and Dark themes.
#[cfg(test)]
pub fn verify_tab_bar_theme_stability(obs_list: &[P47TabBarThemeObs]) -> Result<(), StepError> {
    if obs_list.len() < 2 {
        return Err(StepError::Assertion(format!(
            "expected tab bar inspected across both light and dark themes, got {}",
            obs_list.len()
        )));
    }
    for obs in obs_list {
        verify_single_theme_tab_bar_stability(obs)?;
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

fn then_verify_single_theme_tab_bar_stable(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .nesting_patterns
        .tab_bar_themes
        .last()
        .ok_or_else(|| StepError::MissingState("p47.tab_bar_themes".into()))?;
    verify_single_theme_tab_bar_stability(obs)
}

fn then_verify_close_all_tabs_returns_welcome(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .nesting_patterns
        .close_all_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.close_all_obs".into()))?;
    verify_close_all_tabs_outcome(obs)
}

// ── Setup Inspector Patterns, 2D Sheet Nesting, & Shared Holding Tabs UI ─────────────────────────

fn undo_p47_inspector_pattern(world: &mut BddWorld) -> Result<(), StepError> {
    let NestingPatternsGuiOutcome::InspectorPatternUndone(obs) =
        run_p47_gui(world, NestingPatternsGuiRequest::UndoInspectorPattern)?
    else {
        return Err(StepError::Execution(
            "expected InspectorPatternUndone outcome".into(),
        ));
    };
    world.record_observation(
        "pattern_undo_placement_count",
        obs.placement_count_after_undo.to_string(),
    );
    world.nesting_patterns.pattern_undo_obs = Some(obs);
    Ok(())
}

fn apply_rect_pattern_step(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let cols = args.usize("cols")? as u32;
    let rows = args.usize("rows")? as u32;
    let dx = args.var_num("dx")?;
    let dy = args.var_num("dy")?;
    let NestingPatternsGuiOutcome::PatternMeasured(obs) = run_p47_gui(
        world,
        NestingPatternsGuiRequest::ApplyRectPatternWithMeasure {
            count_x: cols,
            count_y: rows,
            spacing_x_mm: dx,
            spacing_y_mm: dy,
        },
    )?
    else {
        return Err(StepError::Execution(
            "expected PatternMeasured outcome".into(),
        ));
    };
    world.record_observation(
        "rect_placement_count",
        obs.placement_count_after.to_string(),
    );
    for pair in &obs.pairs {
        world.record_observation(
            format!("measure_{}", pair.label),
            format!("dx={:.3}mm dy={:.3}mm", pair.delta_x_mm, pair.delta_y_mm),
        );
    }
    world.nesting_patterns.pattern_measure_obs = Some(obs);
    world.gui_state.inspectors_modals.undo_hook = Some(undo_p47_inspector_pattern);
    Ok(())
}

fn given_rect_pattern_applied(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    apply_rect_pattern_step(world, args)
}

fn when_apply_rect_pattern_in_inspector(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    apply_rect_pattern_step(world, args)
}

fn when_apply_polar_pattern_in_inspector(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let count = args.usize("count")? as u32;
    let radius = args.var_num("radius")?;
    let NestingPatternsGuiOutcome::PatternMeasured(obs) = run_p47_gui(
        world,
        NestingPatternsGuiRequest::ApplyPolarPatternWithMeasure {
            count,
            radius_mm: radius,
        },
    )?
    else {
        return Err(StepError::Execution(
            "expected PatternMeasured outcome".into(),
        ));
    };
    world.record_observation(
        "polar_placement_count",
        obs.placement_count_after.to_string(),
    );
    for pair in &obs.pairs {
        world.record_observation(
            format!("measure_{}", pair.label),
            format!("r_xy={:.3}mm", pair.distance_xy_mm),
        );
    }
    world.nesting_patterns.pattern_measure_obs = Some(obs);
    world.gui_state.inspectors_modals.undo_hook = Some(undo_p47_inspector_pattern);
    Ok(())
}

fn when_apply_mirror_x_pattern_in_inspector(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let offset = args.var_num("offset")?;
    let NestingPatternsGuiOutcome::PatternMeasured(obs) = run_p47_gui(
        world,
        NestingPatternsGuiRequest::ApplyMirrorXPatternWithMeasure { offset_mm: offset },
    )?
    else {
        return Err(StepError::Execution(
            "expected PatternMeasured outcome".into(),
        ));
    };
    world.record_observation(
        "mirror_placement_count",
        obs.placement_count_after.to_string(),
    );
    for pair in &obs.pairs {
        world.record_observation(
            format!("measure_{}", pair.label),
            format!(
                "dist_xy={:.3}mm dy={:.3}mm dz={:.3}mm",
                pair.distance_xy_mm, pair.delta_y_mm, pair.delta_z_mm
            ),
        );
    }
    world.nesting_patterns.pattern_measure_obs = Some(obs);
    world.gui_state.inspectors_modals.undo_hook = Some(undo_p47_inspector_pattern);
    Ok(())
}

/// Pure read-only verifier checking exact active setup placed-instance count.
pub fn verify_pattern_instance_count(
    obs: &P47PatternMeasureObs,
    expected_count: usize,
) -> Result<(), StepError> {
    if obs.placement_count_after != expected_count {
        return Err(StepError::Assertion(format!(
            "expected {expected_count} placed instances for {:?} pattern, got {}",
            obs.mode, obs.placement_count_after
        )));
    }
    Ok(())
}

/// Pure read-only verifier checking Measure-tool horizontal/vertical gaps on a 3x2 rectangular array.
/// Pure read-only verifier checking rectangular array Measure-tool horizontal row pitch.
pub fn verify_rect_pattern_row_gaps(
    obs: &P47PatternMeasureObs,
    expected_dx_mm: f64,
) -> Result<(), StepError> {
    const TOL: f64 = 0.05;
    if obs.mode != PartPatternUiMode::RectangularArray || obs.pairs.len() < 5 {
        return Err(StepError::Assertion(format!(
            "expected 5 rectangular Measure-tool pairs, got mode={:?} pairs={}",
            obs.mode,
            obs.pairs.len()
        )));
    }
    for row_pair in &obs.pairs[0..4] {
        if (row_pair.delta_x_mm - expected_dx_mm).abs() > TOL || row_pair.delta_y_mm.abs() > TOL {
            return Err(StepError::Assertion(format!(
                "Measure pair '{}' reported dx={:.3} dy={:.3}, expected dx={:.3} dy=0.0",
                row_pair.label, row_pair.delta_x_mm, row_pair.delta_y_mm, expected_dx_mm
            )));
        }
    }
    Ok(())
}

/// Pure read-only verifier checking rectangular array Measure-tool vertical spacing between rows.
pub fn verify_rect_pattern_col_gap(
    obs: &P47PatternMeasureObs,
    expected_dy_mm: f64,
) -> Result<(), StepError> {
    const TOL: f64 = 0.05;
    if obs.mode != PartPatternUiMode::RectangularArray || obs.pairs.len() < 5 {
        return Err(StepError::Assertion(format!(
            "expected 5 rectangular Measure-tool pairs, got mode={:?} pairs={}",
            obs.mode,
            obs.pairs.len()
        )));
    }
    let col_pair = &obs.pairs[4];
    if col_pair.delta_x_mm.abs() > TOL || (col_pair.delta_y_mm - expected_dy_mm).abs() > TOL {
        return Err(StepError::Assertion(format!(
            "Measure pair '{}' reported dx={:.3} dy={:.3}, expected dx=0.0 dy={:.3}",
            col_pair.label, col_pair.delta_x_mm, col_pair.delta_y_mm, expected_dy_mm
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_rect_pattern_measure_gaps(
    obs: &P47PatternMeasureObs,
    expected_dx_mm: f64,
    expected_dy_mm: f64,
) -> Result<(), StepError> {
    verify_rect_pattern_row_gaps(obs, expected_dx_mm)?;
    verify_rect_pattern_col_gap(obs, expected_dy_mm)
}

/// Pure read-only verifier checking Measure-tool radial distance, 60-degree spacing, and Z rotation.
pub fn verify_polar_pattern_measure_radius(
    obs: &P47PatternMeasureObs,
    expected_count: usize,
    expected_radius_mm: f64,
) -> Result<(), StepError> {
    const DIST_TOL: f64 = 0.08;
    const ANG_TOL_DEG: f64 = 0.5;
    if obs.mode != PartPatternUiMode::PolarArray
        || obs.pairs.len() != expected_count
        || obs.instance_angles_deg.len() != expected_count
        || obs.instance_rot_z_deg.len() != expected_count
    {
        return Err(StepError::Assertion(format!(
            "expected {expected_count} polar Measure-tool observations, got mode={:?} pairs={}",
            obs.mode,
            obs.pairs.len()
        )));
    }
    let step_deg = 360.0 / (expected_count as f64);
    for (idx, pair) in obs.pairs.iter().enumerate() {
        if (pair.distance_xy_mm - expected_radius_mm).abs() > DIST_TOL {
            return Err(StepError::Assertion(format!(
                "Measure pair '{}' reported radial distance {:.3} mm != expected {:.3} mm",
                pair.label, pair.distance_xy_mm, expected_radius_mm
            )));
        }
        let expected_ang = (idx as f64 * step_deg).rem_euclid(360.0);
        let ang_err =
            (obs.instance_angles_deg[idx] - expected_ang + 540.0).rem_euclid(360.0) - 180.0;
        if ang_err.abs() > ANG_TOL_DEG {
            return Err(StepError::Assertion(format!(
                "polar instance {} orbital angle {:.2} deg != expected {:.2} deg",
                idx + 1,
                obs.instance_angles_deg[idx],
                expected_ang
            )));
        }
        let rot_err =
            (obs.instance_rot_z_deg[idx] - expected_ang + 540.0).rem_euclid(360.0) - 180.0;
        if rot_err.abs() > ANG_TOL_DEG {
            return Err(StepError::Assertion(format!(
                "polar instance {} Z-rotation {:.2} deg != expected {:.2} deg",
                idx + 1,
                obs.instance_rot_z_deg[idx],
                expected_ang
            )));
        }
    }
    Ok(())
}

/// Pure read-only verifier checking Measure-tool X-mirror equidistance, identical Y/Z, and mirror flag.
/// Pure read-only verifier checking X-mirror mirrored flag on part 2.
pub fn verify_mirror_x_flagged(obs: &P47PatternMeasureObs) -> Result<(), StepError> {
    if obs.mode != PartPatternUiMode::Mirrored
        || obs.pairs.len() < 3
        || obs.mirrored_flags.len() < 2
        || obs.instance_centers_wcs.len() < 2
    {
        return Err(StepError::Assertion(format!(
            "expected X-mirror observations for 2 instances, got mode={:?} pairs={}",
            obs.mode,
            obs.pairs.len()
        )));
    }
    if obs.mirrored_flags[0] || !obs.mirrored_flags[1] {
        return Err(StepError::Assertion(format!(
            "expected part 1 unmirrored and part 2 flagged mirrored across X, got {:?}",
            obs.mirrored_flags
        )));
    }
    Ok(())
}

/// Pure read-only verifier checking X-mirror equidistance from X=$offset with matching Y and Z.
pub fn verify_mirror_x_equidistant(
    obs: &P47PatternMeasureObs,
    expected_offset_mm: f64,
) -> Result<(), StepError> {
    const TOL: f64 = 0.08;
    if obs.mode != PartPatternUiMode::Mirrored
        || obs.pairs.len() < 3
        || obs.instance_centers_wcs.len() < 2
    {
        return Err(StepError::Assertion(format!(
            "expected X-mirror observations for 2 instances, got mode={:?} pairs={}",
            obs.mode,
            obs.pairs.len()
        )));
    }
    let d1 = obs.pairs[0].distance_xy_mm;
    let d2 = obs.pairs[1].distance_xy_mm;
    let c1 = obs.instance_centers_wcs[0];
    let c2 = obs.instance_centers_wcs[1];
    let mid_x = 0.5 * (c1[0] + c2[0]);
    if d1 <= 1.0 || d2 <= 1.0 || (d1 - d2).abs() > TOL || (mid_x - expected_offset_mm).abs() > TOL {
        return Err(StepError::Assertion(format!(
            "mirrored parts not distinctly equidistant from X={expected_offset_mm:.3}: d1={d1:.3}, d2={d2:.3}, mid_x={mid_x:.3}"
        )));
    }
    let between = &obs.pairs[2];
    if between.delta_y_mm.abs() > TOL || between.delta_z_mm.abs() > TOL {
        return Err(StepError::Assertion(format!(
            "mirrored twin Y/Z drifted: dy={:.3} mm, dz={:.3} mm",
            between.delta_y_mm, between.delta_z_mm
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_mirror_x_measure_symmetry(
    obs: &P47PatternMeasureObs,
    expected_offset_mm: f64,
) -> Result<(), StepError> {
    verify_mirror_x_flagged(obs)?;
    verify_mirror_x_equidistant(obs, expected_offset_mm)
}

/// Pure read-only verifier checking pattern Undo restored 1 instance at pre-pattern pose.
pub fn verify_pattern_undo_restored_pose(
    pre: &P47PatternMeasureObs,
    undo: &P47PatternUndoObs,
) -> Result<(), StepError> {
    const TOL: f64 = 1e-4;
    if !undo.undo_succeeded || undo.placement_count_after_undo != 1 {
        return Err(StepError::Assertion(format!(
            "undo must restore 1 placed instance (undo_ok={}, count={})",
            undo.undo_succeeded, undo.placement_count_after_undo
        )));
    }
    let Some(t) = undo.translate_after_undo else {
        return Err(StepError::Assertion("missing restored translate_mm".into()));
    };
    let Some(r) = undo.rotate_after_undo else {
        return Err(StepError::Assertion("missing restored rotate_deg".into()));
    };
    for k in 0..3 {
        if (t[k] - pre.pre_pattern_translate_mm[k]).abs() > TOL
            || (r[k] - pre.pre_pattern_rotate_deg[k]).abs() > TOL
        {
            return Err(StepError::Assertion(format!(
                "undo did not restore pre-pattern pose on axis {k}: expected t={:?} r={:?}, got t={t:?} r={r:?}",
                pre.pre_pattern_translate_mm, pre.pre_pattern_rotate_deg
            )));
        }
    }
    Ok(())
}

fn then_verify_active_setup_instance_count(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected = args.usize("count")?;
    let obs = world
        .nesting_patterns
        .pattern_measure_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.pattern_measure_obs".into()))?;
    verify_pattern_instance_count(obs, expected)
}

fn then_verify_rect_pattern_row_gaps(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let dx = args.var_num("dx")?;
    let obs = world
        .nesting_patterns
        .pattern_measure_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.pattern_measure_obs".into()))?;
    verify_rect_pattern_row_gaps(obs, dx)
}

fn then_verify_rect_pattern_col_gap(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let dy = args.var_num("dy")?;
    let obs = world
        .nesting_patterns
        .pattern_measure_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.pattern_measure_obs".into()))?;
    verify_rect_pattern_col_gap(obs, dy)
}

fn then_verify_polar_pattern_measured_radius(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let radius = args.var_num("radius")?;
    let count = args.usize("count")?;
    let obs = world
        .nesting_patterns
        .pattern_measure_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.pattern_measure_obs".into()))?;
    verify_polar_pattern_measure_radius(obs, count, radius)
}

fn then_verify_mirror_x_flagged(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .nesting_patterns
        .pattern_measure_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.pattern_measure_obs".into()))?;
    verify_mirror_x_flagged(obs)
}

fn then_verify_mirror_x_equidistant(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let offset = args.var_num("offset")?;
    let obs = world
        .nesting_patterns
        .pattern_measure_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.pattern_measure_obs".into()))?;
    verify_mirror_x_equidistant(obs, offset)
}

fn then_verify_pattern_undo_restored_pose(world: &mut BddWorld) -> Result<(), StepError> {
    let pre = world
        .nesting_patterns
        .pattern_measure_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.pattern_measure_obs".into()))?;
    let undo = world
        .nesting_patterns
        .pattern_undo_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.pattern_undo_obs".into()))?;
    verify_pattern_undo_restored_pose(pre, undo)
}

/// Pure read-only verifier for legacy multi-pattern test helper.
#[cfg(test)]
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
        if run.placement_count_after <= 1 || run.undo_len_after == 0 {
            return Err(StepError::Assertion(format!(
                "Setup Inspector pattern {:?} did not expand placed instances or push undo (count={}, undo_len={})",
                run.mode, run.placement_count_after, run.undo_len_after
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

fn given_workspace_with_multiple_parts_and_contour(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = run_p47_gui(
        world,
        NestingPatternsGuiRequest::SeedMultiPartWorkspace {
            with_contour_op: true,
        },
    )?;
    Ok(())
}

fn when_configure_inspector_nesting(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = run_p47_gui(
        world,
        NestingPatternsGuiRequest::ConfigureInspectorNesting {
            sheet_width_mm: 110.0,
            sheet_height_mm: 85.0,
            spacing_mm: 6.0,
            overflow_qty: 6,
        },
    )?;
    world.nesting_patterns.inspector_nesting_configured = true;
    world.nesting_patterns.inspector_nesting_sheet_dims = (110.0, 85.0);
    world.nesting_patterns.inspector_nesting_requested_total = 7;
    Ok(())
}

fn when_run_inspector_nesting(world: &mut BddWorld) -> Result<(), StepError> {
    let NestingPatternsGuiOutcome::InspectorNestingRun(obs) =
        run_p47_gui(world, NestingPatternsGuiRequest::RunInspectorNesting)?
    else {
        return Err(StepError::Execution(
            "expected InspectorNestingRun outcome".into(),
        ));
    };
    if let Some(rep) = &obs.report {
        world.record_observation("nest_placed_count", rep.placed_count.to_string());
        world.record_observation(
            "nest_utilization_pct",
            format!("{:.2}", rep.utilization_pct),
        );
        let overflow_total: usize = rep
            .unplaced_overflow
            .iter()
            .map(|o| o.unplaced_count as usize)
            .sum();
        world.record_observation("nest_overflow_count", overflow_total.to_string());
    }
    world.nesting_patterns.inspector_nesting_run = Some(obs);
    Ok(())
}

/// Pure read-only verifier for Setup Inspector 2D sheet nesting utilization, bounds & overflow count.
pub fn verify_inspector_nesting_feedback(obs: &P47InspectorNestingObs) -> Result<(), StepError> {
    let rep = obs.report.as_ref().ok_or_else(|| {
        StepError::Assertion("Setup Inspector nesting run did not store a SheetNestReport".into())
    })?;
    if rep.placed_count == 0
        || !rep.utilization_pct.is_finite()
        || rep.utilization_pct <= 0.0
        || rep.utilization_pct > 100.0
    {
        return Err(StepError::Assertion(format!(
            "Setup Inspector nesting reported invalid utilization/placement: placed={} util={:.2}%",
            rep.placed_count, rep.utilization_pct
        )));
    }
    if !obs.placed_within_sheet_bounds {
        return Err(StepError::Assertion(format!(
            "placed nested instances exceeded sheet bounds ({:.1}x{:.1} mm)",
            obs.sheet_width_mm, obs.sheet_height_mm
        )));
    }
    let overflow_total: usize = rep
        .unplaced_overflow
        .iter()
        .map(|o| o.unplaced_count as usize)
        .sum();
    let expected_overflow = rep.requested_count.saturating_sub(rep.placed_count);
    if overflow_total == 0 || overflow_total != expected_overflow {
        return Err(StepError::Assertion(format!(
            "expected exact unplaced overflow count {expected_overflow} (> 0), got {overflow_total}"
        )));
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
        .nesting_patterns
        .inspector_nesting_run
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.inspector_nesting_run".into()))?;
    verify_inspector_nesting_feedback(obs)
}

fn when_enable_shared_tabs_in_contour_inspector(world: &mut BddWorld) -> Result<(), StepError> {
    let NestingPatternsGuiOutcome::SharedTabsEnabled(obs) = run_p47_gui(
        world,
        NestingPatternsGuiRequest::EnableSharedTabsInInspector,
    )?
    else {
        return Err(StepError::Execution(
            "expected SharedTabsEnabled outcome".into(),
        ));
    };
    world.nesting_patterns.shared_tabs_ui = Some(obs);
    Ok(())
}

fn when_inspect_setup_pattern_nesting_stability(world: &mut BddWorld) -> Result<(), StepError> {
    let NestingPatternsGuiOutcome::InspectorStability(obs) = run_p47_gui(
        world,
        NestingPatternsGuiRequest::InspectSetupPatternNestingStability,
    )?
    else {
        return Err(StepError::Execution(
            "expected InspectorStability outcome".into(),
        ));
    };
    world.nesting_patterns.inspector_stability = Some(obs);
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

/// Pure read-only verifier ensuring Contour shared-tab inspector maintains `<= 1.0 px` drift & 0 exotic glyphs.
pub fn verify_contour_shared_tabs_stability(obs: &P47SharedTabsUiObs) -> Result<(), StepError> {
    if obs.frames_checked < 8 {
        return Err(StepError::Assertion(format!(
            "expected >= 8 stability frames checked on Contour Passes tab, got {}",
            obs.frames_checked
        )));
    }
    if obs.contour_passes_max_drift_px > 1.0 {
        return Err(StepError::Assertion(format!(
            "Contour Passes tab layout drift exceeded 1.0 px: {:.2} px",
            obs.contour_passes_max_drift_px
        )));
    }
    if !obs.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "Contour Passes tab rendered banned exotic glyphs: {:?}",
            obs.exotic_glyph_violations
        )));
    }
    Ok(())
}

/// Pure read-only verifier ensuring pattern & nesting Setup Inspector controls maintain `<= 1.0 px`
/// multi-frame layout stability and zero exotic glyphs.
pub fn verify_inspector_ui_drift_only(obs: &P47InspectorStabilityObs) -> Result<(), StepError> {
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
    Ok(())
}

pub fn verify_inspector_ui_glyphs_only(obs: &P47InspectorStabilityObs) -> Result<(), StepError> {
    if !obs.exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "inspector controls rendered banned exotic glyphs: {:?}",
            obs.exotic_glyph_violations
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_inspector_ui_stability(obs: &P47InspectorStabilityObs) -> Result<(), StepError> {
    verify_inspector_ui_drift_only(obs)?;
    verify_inspector_ui_glyphs_only(obs)
}

fn then_verify_shared_tabs_enabled_on_contour(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .nesting_patterns
        .shared_tabs_ui
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.shared_tabs_ui".into()))?;
    verify_shared_tabs_ui_enabled(obs)
}

fn then_verify_contour_shared_tabs_stability(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .nesting_patterns
        .shared_tabs_ui
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.shared_tabs_ui".into()))?;
    verify_contour_shared_tabs_stability(obs)
}

fn then_verify_setup_pattern_nesting_drift(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .nesting_patterns
        .inspector_stability
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.inspector_stability".into()))?;
    verify_inspector_ui_drift_only(obs)
}

fn then_verify_setup_pattern_nesting_glyphs(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .nesting_patterns
        .inspector_stability
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.inspector_stability".into()))?;
    verify_inspector_ui_glyphs_only(obs)
}
