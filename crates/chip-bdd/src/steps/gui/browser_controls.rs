//! BDD steps for `behavior/gui/browser_controls_and_menus.feature` (S1–S4).

use chip_cam::{OperationStatus, Setup, WorkOffsetSlot};
use egui::{Pos2, Rect};

use super::{
    browser_harness::{
        BrowserProjectSpec, HeadlessBrowser, build_browser_project, click_btn, find_text_rect,
        find_text_rect_containing, key_press, trailing_widget_clusters,
    },
    state::{
        ContextMenuCapture, InlineRenameCapture, KeepOutSetupHoverCapture,
        MAX_CONTROL_HOVER_SHIFT_PX, OpHoverCapture,
    },
};
use crate::{
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── behavior/gui/browser_controls_and_menus.feature ──────────────────────────────────────
    reg.given(
        "an open project containing a hidden operation in the Project Browser",
        given_project_with_hidden_op_in_browser,
    );
    reg.when(
        "I move the pointer directly over the hidden operation's visibility control and click to toggle visibility",
        when_hover_and_click_hidden_op_visibility,
    );
    reg.then(
        "the operation's visibility and suppression controls remain stationary on hover with Delete and Duplicate positioned strictly to the left",
        then_op_hover_controls_stationary_and_ordered,
    );
    reg.then(
        "clicking the visibility slot toggles the operation's visibility without deleting or duplicating it",
        then_clicking_op_visibility_toggles_safely,
    );

    reg.given(
        "an open project containing a keep-out region and setups in the Project Browser",
        given_project_with_keepout_and_setups_in_browser,
    );
    reg.when(
        "I hover over the keep-out region's suppression control and compare single-setup versus multi-setup hover actions",
        when_hover_keepout_and_compare_setup_hover_actions,
    );
    reg.then(
        "the keep-out suppression control stays stationary on hover with Delete leftmost and toggles suppression without deleting the keep-out region",
        then_keepout_hover_stationary_and_toggles,
    );
    reg.then(
        "adding a second setup keeps the setup action controls stationary while placing the Delete control leftmost",
        then_setup_hover_controls_stationary_with_trash_leftmost,
    );

    reg.given(
        "an open project containing a named operation in the Project Browser",
        given_project_with_named_op_for_rename,
    );
    reg.when(
        "I start inline renaming on the operation, cancel with Escape, and then commit a new name with Enter and invoke Undo",
        when_inline_rename_escape_enter_undo,
    );
    reg.then(
        "canceling inline rename preserves the original operation name, committing with Enter applies the new name, and Undo restores the original name",
        then_verify_inline_rename_lifecycle,
    );

    reg.given(
        "an open project in the Project Browser with a keep-out region, embedded tool, setup, fixture, sketch, and up-to-date operation",
        given_rich_project_for_context_menus,
    );
    reg.when(
        "I run the Project Browser context menu actions for keep-out regions, setups, fixtures, tools, and tree expansion",
        when_run_browser_context_menu_actions,
    );
    reg.then(
        "each context menu action updates the project, marks affected operations as out of date, collapses and expands tree children, and reverts cleanly on Undo",
        then_verify_browser_context_menu_actions,
    );
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// S1 & S2: Project Browser Hover Controls Safety
// ════════════════════════════════════════════════════════════════════════════════════════════════

/// Verifies hidden operation EyeOff and Checkbox stay stationary on hover with Trash and
/// Duplicate strictly to the left.
pub fn verify_operation_hover_controls(cap: &OpHoverCapture) -> Result<(), StepError> {
    let chk_shift = (cap.hovered_chk.center().x - cap.unhovered_chk.center().x).abs();
    if chk_shift >= MAX_CONTROL_HOVER_SHIFT_PX {
        return Err(StepError::Assertion(format!(
            "operation suppression checkbox shifted by {chk_shift:.2} px on hover (limit {MAX_CONTROL_HOVER_SHIFT_PX} px)"
        )));
    }
    let eye_shift = (cap.hovered_eye.center().x - cap.unhovered_eye.center().x).abs();
    if eye_shift >= MAX_CONTROL_HOVER_SHIFT_PX {
        return Err(StepError::Assertion(format!(
            "hidden operation visibility icon shifted by {eye_shift:.2} px on hover (limit {MAX_CONTROL_HOVER_SHIFT_PX} px)"
        )));
    }
    if !(cap.hovered_trash.right() < cap.hovered_dup.left()
        && cap.hovered_dup.right() < cap.unhovered_eye.left())
    {
        return Err(StepError::Assertion(format!(
            "Trash and Duplicate must sit strictly left of visibility control: trash={:?}, dup={:?}, eye={:?}",
            cap.hovered_trash, cap.hovered_dup, cap.unhovered_eye
        )));
    }
    Ok(())
}

/// Verifies keep-out checkbox and setup hover controls stay stationary with Trash leftmost.
pub fn verify_keepout_and_setup_hover_controls(
    cap: &KeepOutSetupHoverCapture,
) -> Result<(), StepError> {
    let chk_shift = (cap.hovered_avoid_chk.center().x - cap.unhovered_avoid_chk.center().x).abs();
    if chk_shift >= MAX_CONTROL_HOVER_SHIFT_PX {
        return Err(StepError::Assertion(format!(
            "keep-out checkbox shifted by {chk_shift:.2} px on hover"
        )));
    }
    if !(cap.hovered_avoid_trash.right() < cap.hovered_avoid_dup.left()
        && cap.hovered_avoid_dup.right() < cap.unhovered_avoid_chk.left())
    {
        return Err(StepError::Assertion(format!(
            "keep-out Trash and Duplicate must sit strictly left of Checkbox: trash={:?}, dup={:?}, chk={:?}",
            cap.hovered_avoid_trash, cap.hovered_avoid_dup, cap.unhovered_avoid_chk
        )));
    }
    let gen_shift = (cap.s2_generate.center().x - cap.s1_generate.center().x).abs();
    if gen_shift >= MAX_CONTROL_HOVER_SHIFT_PX {
        return Err(StepError::Assertion(format!(
            "setup Generate button shifted by {gen_shift:.2} px when a second setup was added"
        )));
    }
    let top_shift = (cap.s2_top_view.center().x - cap.s1_top_view.center().x).abs();
    if top_shift >= MAX_CONTROL_HOVER_SHIFT_PX {
        return Err(StepError::Assertion(format!(
            "setup TopView button shifted by {top_shift:.2} px when a second setup was added"
        )));
    }
    if cap.s2_trash.right() >= cap.s2_top_view.left() {
        return Err(StepError::Assertion(format!(
            "setup Trash must sit strictly left of TopView: trash={:?}, top_view={:?}",
            cap.s2_trash, cap.s2_top_view
        )));
    }
    Ok(())
}

fn given_project_with_hidden_op_in_browser(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_project_with_hidden_op_in_browser")?;
    let suffix = world.rng.u32_range("hidden_op_suffix", 10, 99);
    let op_id = format!("op_{suffix}");
    let op_name = format!("Adaptive Rough {suffix}");
    let project = build_browser_project(&BrowserProjectSpec {
        project_name: &format!("Job {suffix}"),
        sketch_name: &format!("Sketch {suffix}"),
        entity_name: &format!("Pocket {suffix}"),
        avoid_id: &format!("avoid_{suffix}"),
        avoid_name: &format!("Clamps {suffix}"),
        setup_name: &format!("Setup 1 - Top {suffix}"),
        fixture_name: &format!("Vise {suffix}"),
        op_id: &op_id,
        op_name: &op_name,
    })?;
    world.project = Some(project);
    world.gui_state.op_hover = Some(OpHoverCapture {
        op_id,
        op_name,
        unhovered_eye: Rect::NOTHING,
        unhovered_chk: Rect::NOTHING,
        hovered_trash: Rect::NOTHING,
        hovered_dup: Rect::NOTHING,
        hovered_eye: Rect::NOTHING,
        hovered_chk: Rect::NOTHING,
        count_after_first_click: 0,
        hidden_after_first_click: true,
        count_after_second_click: 0,
        hidden_after_second_click: false,
    });
    Ok(())
}

fn when_hover_and_click_hidden_op_visibility(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .clone()
        .ok_or_else(|| StepError::Execution("missing project".to_string()))?;
    let cap = world
        .gui_state
        .op_hover
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing op_hover state".to_string()))?;

    let mut h = HeadlessBrowser::new(project);
    h.hidden.insert(cap.op_id.clone());

    let shapes_unhovered = h.step(Vec::new());
    let op_row_text = format!("1. {}", cap.op_name);
    let op_label = find_text_rect(&shapes_unhovered, &op_row_text)
        .ok_or_else(|| StepError::Execution(format!("op label '{op_row_text}' not found")))?;
    let badge_rect = find_text_rect(&shapes_unhovered, "T1")
        .ok_or_else(|| StepError::Execution("tool badge 'T1' not found".to_string()))?;
    let row_y = op_label.center().y;

    let unhovered_right =
        trailing_widget_clusters(&shapes_unhovered, row_y, badge_rect.right() + 4.0);
    if unhovered_right.len() != 2 {
        return Err(StepError::Assertion(format!(
            "unhovered hidden operation right of badge should have 2 controls [EyeOff, Checkbox]; got {unhovered_right:?}"
        )));
    }
    cap.unhovered_eye = unhovered_right[0];
    cap.unhovered_chk = unhovered_right[1];

    let eye_pos = cap.unhovered_eye.center();
    let shapes_hovered = h.step(vec![egui::Event::PointerMoved(eye_pos)]);
    let hovered_all = trailing_widget_clusters(&shapes_hovered, row_y, op_label.right());
    if hovered_all.len() != 5 {
        return Err(StepError::Assertion(format!(
            "hovered operation trailing controls should have 5 clusters [Status, Trash, Duplicate, EyeOff, Checkbox]; got {hovered_all:?}"
        )));
    }
    cap.hovered_trash = hovered_all[1];
    cap.hovered_dup = hovered_all[2];
    cap.hovered_eye = hovered_all[3];
    cap.hovered_chk = hovered_all[4];

    let _ = h.step(click_btn(eye_pos, egui::PointerButton::Primary));
    cap.count_after_first_click = h.project.setups.first().map_or(0, |s| s.operations.len());
    cap.hidden_after_first_click = h.hidden.contains(&cap.op_id);

    let _ = h.step(click_btn(eye_pos, egui::PointerButton::Primary));
    cap.count_after_second_click = h.project.setups.first().map_or(0, |s| s.operations.len());
    cap.hidden_after_second_click = h.hidden.contains(&cap.op_id);
    Ok(())
}

fn then_op_hover_controls_stationary_and_ordered(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .op_hover
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing op_hover capture".to_string()))?;
    verify_operation_hover_controls(cap)
}

fn then_clicking_op_visibility_toggles_safely(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .op_hover
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing op_hover capture".to_string()))?;
    if cap.count_after_first_click != 1 || cap.hidden_after_first_click {
        return Err(StepError::Assertion(format!(
            "first click on EyeOff must un-hide op without deleting/duplicating: count={}, hidden={}",
            cap.count_after_first_click, cap.hidden_after_first_click
        )));
    }
    if cap.count_after_second_click != 1 || !cap.hidden_after_second_click {
        return Err(StepError::Assertion(format!(
            "second click on visibility slot must re-hide op cleanly: count={}, hidden={}",
            cap.count_after_second_click, cap.hidden_after_second_click
        )));
    }
    Ok(())
}

fn given_project_with_keepout_and_setups_in_browser(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_project_with_keepout_and_setups_in_browser")?;
    let suffix = world.rng.u32_range("keepout_hover_suffix", 10, 99);
    let avoid_name = format!("Clamp Zone {suffix}");
    let setup1_name = format!("Setup 1 - Top {suffix}");
    let setup2_name = format!("Setup 2 - Flip {suffix}");
    let project = build_browser_project(&BrowserProjectSpec {
        project_name: &format!("Hover Job {suffix}"),
        sketch_name: &format!("Sketch {suffix}"),
        entity_name: &format!("Feature {suffix}"),
        avoid_id: &format!("avoid_{suffix}"),
        avoid_name: &avoid_name,
        setup_name: &setup1_name,
        fixture_name: &format!("Vise {suffix}"),
        op_id: &format!("op_{suffix}"),
        op_name: &format!("Rough {suffix}"),
    })?;
    world.project = Some(project);
    world.gui_state.keepout_setup_hover = Some(KeepOutSetupHoverCapture {
        avoid_name,
        setup1_name,
        setup2_name,
        unhovered_avoid_chk: Rect::NOTHING,
        hovered_avoid_trash: Rect::NOTHING,
        hovered_avoid_dup: Rect::NOTHING,
        hovered_avoid_chk: Rect::NOTHING,
        avoid_count_after_click: 0,
        avoid_suppressed_after_click: false,
        s1_top_view: Rect::NOTHING,
        s1_generate: Rect::NOTHING,
        s2_trash: Rect::NOTHING,
        s2_top_view: Rect::NOTHING,
        s2_generate: Rect::NOTHING,
    });
    Ok(())
}

fn when_hover_keepout_and_compare_setup_hover_actions(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let mut project = world
        .project
        .clone()
        .ok_or_else(|| StepError::Execution("missing project".to_string()))?;
    let cap = world
        .gui_state
        .keepout_setup_hover
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing keepout_setup_hover state".to_string()))?;

    let mut h = HeadlessBrowser::new(project.clone());
    let shapes_unhovered = h.step(Vec::new());
    let avoid_label = find_text_rect(&shapes_unhovered, &cap.avoid_name).ok_or_else(|| {
        StepError::Execution(format!("keep-out label '{}' not found", cap.avoid_name))
    })?;
    let usage_pill = find_text_rect(&shapes_unhovered, "used by 0 ops")
        .ok_or_else(|| StepError::Execution("keep-out usage pill not found".to_string()))?;
    let avoid_y = avoid_label.center().y;
    let unhovered_chk =
        trailing_widget_clusters(&shapes_unhovered, avoid_y, usage_pill.right() + 4.0);
    if unhovered_chk.len() != 1 {
        return Err(StepError::Assertion(format!(
            "unhovered keep-out row right of usage pill should have 1 checkbox; got {unhovered_chk:?}"
        )));
    }
    cap.unhovered_avoid_chk = unhovered_chk[0];

    let chk_pos = cap.unhovered_avoid_chk.center();
    let shapes_hovered = h.step(vec![egui::Event::PointerMoved(chk_pos)]);
    let hovered_avoid = trailing_widget_clusters(&shapes_hovered, avoid_y, avoid_label.right());
    if hovered_avoid.len() != 3 {
        return Err(StepError::Assertion(format!(
            "hovered keep-out row should have 3 clusters [Trash, Duplicate, Checkbox]; got {hovered_avoid:?}"
        )));
    }
    cap.hovered_avoid_trash = hovered_avoid[0];
    cap.hovered_avoid_dup = hovered_avoid[1];
    cap.hovered_avoid_chk = hovered_avoid[2];

    let _ = h.step(click_btn(chk_pos, egui::PointerButton::Primary));
    cap.avoid_count_after_click = h.project.avoid_regions.len();
    cap.avoid_suppressed_after_click = h
        .project
        .avoid_regions
        .first()
        .is_some_and(|r| r.suppressed);

    // Single-setup hover actions
    let shapes_s1_base = h.step(vec![egui::Event::PointerMoved(Pos2::new(5.0, 5.0))]);
    let setup_label = find_text_rect(&shapes_s1_base, &cap.setup1_name).ok_or_else(|| {
        StepError::Execution(format!("setup label '{}' not found", cap.setup1_name))
    })?;
    let shapes_s1_hov = h.step(vec![egui::Event::PointerMoved(setup_label.center())]);
    let s1_btns =
        trailing_widget_clusters(&shapes_s1_hov, setup_label.center().y, setup_label.right());
    if s1_btns.len() != 2 {
        return Err(StepError::Assertion(format!(
            "single-setup hover should show 2 buttons [TopView, Generate]; got {s1_btns:?}"
        )));
    }
    cap.s1_top_view = s1_btns[0];
    cap.s1_generate = s1_btns[1];

    // Multi-setup hover actions
    project
        .setups
        .push(Setup::new("setup_2", &cap.setup2_name, WorkOffsetSlot::G55));
    let mut h2 = HeadlessBrowser::new(project);
    let shapes_s2_base = h2.step(Vec::new());
    let setup_label2 = find_text_rect(&shapes_s2_base, &cap.setup1_name).ok_or_else(|| {
        StepError::Execution(format!("setup label '{}' not found in h2", cap.setup1_name))
    })?;
    let shapes_s2_hov = h2.step(vec![egui::Event::PointerMoved(setup_label2.center())]);
    let s2_btns = trailing_widget_clusters(
        &shapes_s2_hov,
        setup_label2.center().y,
        setup_label2.right(),
    );
    if s2_btns.len() != 3 {
        return Err(StepError::Assertion(format!(
            "multi-setup hover should show 3 buttons [Trash, TopView, Generate]; got {s2_btns:?}"
        )));
    }
    cap.s2_trash = s2_btns[0];
    cap.s2_top_view = s2_btns[1];
    cap.s2_generate = s2_btns[2];
    Ok(())
}

fn then_keepout_hover_stationary_and_toggles(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .keepout_setup_hover
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing keepout_setup_hover capture".to_string()))?;
    verify_keepout_and_setup_hover_controls(cap)?;
    if cap.avoid_count_after_click != 1 || !cap.avoid_suppressed_after_click {
        return Err(StepError::Assertion(format!(
            "clicking keep-out checkbox must suppress without deleting: count={}, suppressed={}",
            cap.avoid_count_after_click, cap.avoid_suppressed_after_click
        )));
    }
    Ok(())
}

fn then_setup_hover_controls_stationary_with_trash_leftmost(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .keepout_setup_hover
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing keepout_setup_hover capture".to_string()))?;
    verify_keepout_and_setup_hover_controls(cap)
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// S3 & S4: Project Browser Inline Rename & Context Menus
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn given_project_with_named_op_for_rename(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_project_with_named_op_for_rename")?;
    let suffix = world.rng.u32_range("rename_suffix", 10, 99);
    let original_name = format!("Adaptive Pass {suffix}");
    let cancelled_name = format!("Cancelled {suffix}");
    let committed_name = format!("Pocket Finish {suffix}");
    let project = build_browser_project(&BrowserProjectSpec {
        project_name: &format!("Rename Job {suffix}"),
        sketch_name: &format!("Sketch {suffix}"),
        entity_name: &format!("Contour {suffix}"),
        avoid_id: &format!("avoid_{suffix}"),
        avoid_name: &format!("Clamps {suffix}"),
        setup_name: &format!("Setup 1 - {suffix}"),
        fixture_name: &format!("Vise {suffix}"),
        op_id: "op_1",
        op_name: &original_name,
    })?;
    world.project = Some(project);
    world.gui_state.rename_capture = Some(InlineRenameCapture {
        original_name,
        cancelled_name,
        committed_name,
        name_after_escape: String::new(),
        name_after_enter: String::new(),
        undo_label: None,
        name_after_undo: String::new(),
    });
    Ok(())
}

fn when_inline_rename_escape_enter_undo(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .clone()
        .ok_or_else(|| StepError::Execution("missing project".to_string()))?;
    let cap = world
        .gui_state
        .rename_capture
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing rename_capture".to_string()))?;

    let mut h = HeadlessBrowser::new(project);
    let shapes = h.step(Vec::new());
    let op_row = format!("1. {}", cap.original_name);
    let op_pos = find_text_rect(&shapes, &op_row)
        .ok_or_else(|| StepError::Execution(format!("operation row '{op_row}' not found")))?
        .center();
    let _ = h.step(click_btn(op_pos, egui::PointerButton::Primary));

    // Start F2 rename and cancel with Escape
    let _ = h.step(vec![key_press(egui::Key::F2, egui::Modifiers::NONE)]);
    let _ = h.step(vec![
        egui::Event::Text(cap.cancelled_name.clone()),
        key_press(egui::Key::Escape, egui::Modifiers::NONE),
    ]);
    cap.name_after_escape = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .map_or_else(String::new, |o| o.name.clone());

    // Start F2 rename, select all, type committed name, press Enter
    let _ = h.step(Vec::new());
    let _ = h.step(vec![key_press(egui::Key::F2, egui::Modifiers::NONE)]);
    let _ = h.step(Vec::new());
    let _ = h.step(vec![
        key_press(egui::Key::A, egui::Modifiers::COMMAND),
        egui::Event::Text(cap.committed_name.clone()),
        key_press(egui::Key::Enter, egui::Modifiers::NONE),
    ]);
    cap.name_after_enter = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .map_or_else(String::new, |o| o.name.clone());

    cap.undo_label = h.history.undo(&mut h.project);
    cap.name_after_undo = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .map_or_else(String::new, |o| o.name.clone());
    Ok(())
}

fn then_verify_inline_rename_lifecycle(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .rename_capture
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing rename_capture".to_string()))?;
    if cap.name_after_escape != cap.original_name {
        return Err(StepError::Assertion(format!(
            "Escape must cancel inline rename without modifying name: expected '{}', got '{}'",
            cap.original_name, cap.name_after_escape
        )));
    }
    if cap.name_after_enter != cap.committed_name {
        return Err(StepError::Assertion(format!(
            "Enter must commit inline rename: expected '{}', got '{}'",
            cap.committed_name, cap.name_after_enter
        )));
    }
    if cap.undo_label.as_deref() != Some("Rename Operation")
        || cap.name_after_undo != cap.original_name
    {
        return Err(StepError::Assertion(format!(
            "Undo after inline rename must restore '{}': label={:?}, restored='{}'",
            cap.original_name, cap.undo_label, cap.name_after_undo
        )));
    }
    Ok(())
}

fn given_rich_project_for_context_menus(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_rich_project_for_context_menus")?;
    let suffix = world.rng.u32_range("ctx_menu_suffix", 10, 99);
    let project_name = format!("Manifold Job {suffix}");
    let sketch_name = format!("Mounting Sketch {suffix}");
    let entity_name = format!("Outer Profile {suffix}");
    let avoid_id = format!("avoid_{suffix}");
    let avoid_name = format!("Strap Clamps {suffix}");
    let setup_name = format!("Setup 1 - Top {suffix}");
    let fixture_name = format!("Shop Vise {suffix}");
    let op_name = format!("Adaptive Rough {suffix}");

    let project = build_browser_project(&BrowserProjectSpec {
        project_name: &project_name,
        sketch_name: &sketch_name,
        entity_name: &entity_name,
        avoid_id: &avoid_id,
        avoid_name: &avoid_name,
        setup_name: &setup_name,
        fixture_name: &fixture_name,
        op_id: "op_1",
        op_name: &op_name,
    })?;
    world.project = Some(project);
    world.gui_state.menu_capture = Some(ContextMenuCapture {
        project_name,
        avoid_id,
        avoid_name,
        setup_name,
        fixture_name,
        sketch_name,
        entity_name,
        op_name,
        linked_after_apply: false,
        dirty_after_apply: false,
        suppressed_after_ctx: false,
        dirty_after_suppress: false,
        suppress_undo_label: None,
        suppressed_after_undo: true,
        setups_after_dup: 0,
        dup_setup_undo_label: None,
        setups_after_undo: 0,
        dirty_after_tool_sync: false,
        tool_sync_undo_label: None,
        fixtures_after_dup: 0,
        dirty_after_fixture_dup: false,
        dup_fixture_undo_label: None,
        fixtures_after_undo: 0,
        op_hidden_after_collapse: false,
        entity_visible_after_expand: false,
    });
    Ok(())
}

fn click_context_item(
    h: &mut HeadlessBrowser,
    row_label: &str,
    row_contains: bool,
    menu_item: &str,
) -> Result<(), StepError> {
    let shapes = h.step(Vec::new());
    let row_rect = if row_contains {
        find_text_rect_containing(&shapes, row_label)
    } else {
        find_text_rect(&shapes, row_label)
    }
    .ok_or_else(|| StepError::Execution(format!("browser row '{row_label}' not found")))?;
    let _ = h.step(click_btn(row_rect.center(), egui::PointerButton::Secondary));
    let menu_shapes = h.step(Vec::new());
    let item_rect = find_text_rect(&menu_shapes, menu_item).ok_or_else(|| {
        StepError::Execution(format!("context menu item '{menu_item}' not found"))
    })?;
    let _ = h.step(click_btn(item_rect.center(), egui::PointerButton::Primary));
    Ok(())
}

fn when_run_browser_context_menu_actions(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .clone()
        .ok_or_else(|| StepError::Execution("missing project".to_string()))?;
    let cap = world
        .gui_state
        .menu_capture
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?;

    let mut h = HeadlessBrowser::new(project);
    let _ = h.step(Vec::new());

    // 1. Keep-Out -> Apply to Active Setup Ops
    click_context_item(&mut h, &cap.avoid_name, false, "Apply to Active Setup Ops")?;
    cap.linked_after_apply = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .is_some_and(|op| op.avoid.shared_region_ids.contains(&cap.avoid_id));
    cap.dirty_after_apply = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .is_some_and(|op| op.runtime_status == OperationStatus::Dirty);

    // 2. Keep-Out -> Suppress + atomic Undo
    if let Some(op) = h
        .project
        .setups
        .first_mut()
        .and_then(|s| s.operations.first_mut())
    {
        op.runtime_status = OperationStatus::Clean;
    }
    click_context_item(&mut h, &cap.avoid_name, false, "Suppress")?;
    cap.suppressed_after_ctx = h
        .project
        .avoid_regions
        .first()
        .is_some_and(|r| r.suppressed);
    cap.dirty_after_suppress = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .is_some_and(|op| op.runtime_status == OperationStatus::Dirty);
    cap.suppress_undo_label = h.history.undo(&mut h.project);
    cap.suppressed_after_undo = h
        .project
        .avoid_regions
        .first()
        .is_some_and(|r| r.suppressed);

    // 3. Setup -> Duplicate Setup + Undo
    click_context_item(&mut h, &cap.setup_name, false, "Duplicate Setup")?;
    cap.setups_after_dup = h.project.setups.len();
    cap.dup_setup_undo_label = h.history.undo(&mut h.project);
    cap.setups_after_undo = h.project.setups.len();

    // 4. Expand Project Tools -> Sync from Machine Library + Undo
    if let Some(op) = h
        .project
        .setups
        .first_mut()
        .and_then(|s| s.operations.first_mut())
    {
        op.runtime_status = OperationStatus::Clean;
    }
    let shapes = h.step(Vec::new());
    let tools_rect = find_text_rect_containing(&shapes, "Project Tools (")
        .ok_or_else(|| StepError::Execution("Project Tools folder row not found".to_string()))?;
    let _ = h.step(click_btn(
        Pos2::new(tools_rect.left() - 26.5, tools_rect.center().y),
        egui::PointerButton::Primary,
    ));
    click_context_item(&mut h, "T1 -", true, "Sync from Machine Library")?;
    cap.dirty_after_tool_sync = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .is_some_and(|op| op.runtime_status == OperationStatus::Dirty);
    cap.tool_sync_undo_label = h.history.undo(&mut h.project);

    // 5. Fixture -> Duplicate + Undo
    if let Some(op) = h
        .project
        .setups
        .first_mut()
        .and_then(|s| s.operations.first_mut())
    {
        op.runtime_status = OperationStatus::Clean;
    }
    click_context_item(&mut h, &cap.fixture_name, false, "Duplicate")?;
    cap.fixtures_after_dup = h.project.setups.first().map_or(0, |s| s.fixtures.len());
    cap.dirty_after_fixture_dup = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .is_some_and(|op| op.runtime_status == OperationStatus::Dirty);
    cap.dup_fixture_undo_label = h.history.undo(&mut h.project);
    cap.fixtures_after_undo = h.project.setups.first().map_or(0, |s| s.fixtures.len());

    // 6. Project Root -> Collapse All / Expand All
    click_context_item(&mut h, &cap.project_name, false, "Collapse All")?;
    let collapsed_shapes = h.step(Vec::new());
    let op_row = format!("1. {}", cap.op_name);
    cap.op_hidden_after_collapse = find_text_rect(&collapsed_shapes, &op_row).is_none();

    click_context_item(&mut h, &cap.project_name, false, "Expand All")?;
    let expanded_shapes = h.step(Vec::new());
    cap.entity_visible_after_expand = find_text_rect(&expanded_shapes, &cap.entity_name).is_some();

    Ok(())
}

fn then_verify_browser_context_menu_actions(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .menu_capture
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?;

    if !cap.linked_after_apply || !cap.dirty_after_apply {
        return Err(StepError::Assertion(format!(
            "Apply to Active Setup Ops failed: linked={}, dirty={}",
            cap.linked_after_apply, cap.dirty_after_apply
        )));
    }
    if !cap.suppressed_after_ctx
        || !cap.dirty_after_suppress
        || cap.suppress_undo_label.as_deref() != Some("Toggle Shared Keep-Out Suppress")
        || cap.suppressed_after_undo
    {
        return Err(StepError::Assertion(format!(
            "Keep-Out Suppress + Undo failed: {cap:?}"
        )));
    }
    if cap.setups_after_dup != 2
        || cap.dup_setup_undo_label.as_deref() != Some("Duplicate Setup")
        || cap.setups_after_undo != 1
    {
        return Err(StepError::Assertion(format!(
            "Duplicate Setup + Undo failed: {cap:?}"
        )));
    }
    if !cap.dirty_after_tool_sync
        || cap.tool_sync_undo_label.as_deref() != Some("Sync Tool from Machine Library")
    {
        return Err(StepError::Assertion(format!(
            "Sync from Machine Library + Undo failed: {cap:?}"
        )));
    }
    if cap.fixtures_after_dup != 2
        || !cap.dirty_after_fixture_dup
        || cap.dup_fixture_undo_label.as_deref() != Some("Duplicate Fixture")
        || cap.fixtures_after_undo != 1
    {
        return Err(StepError::Assertion(format!(
            "Duplicate Fixture + Undo failed: {cap:?}"
        )));
    }
    if !cap.op_hidden_after_collapse || !cap.entity_visible_after_expand {
        return Err(StepError::Assertion(format!(
            "Collapse All / Expand All failed: op_hidden={}, entity_visible={}",
            cap.op_hidden_after_collapse, cap.entity_visible_after_expand
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use egui::{Pos2, Rect};

    use super::*;

    #[test]
    fn negative_hover_control_verifiers_reject_shifted_or_misordered_buttons() {
        let base_op = OpHoverCapture {
            op_id: "op_1".to_string(),
            op_name: "Rough".to_string(),
            unhovered_eye: Rect::from_min_size(Pos2::new(300.0, 100.0), egui::vec2(16.0, 16.0)),
            unhovered_chk: Rect::from_min_size(Pos2::new(324.0, 100.0), egui::vec2(16.0, 16.0)),
            hovered_trash: Rect::from_min_size(Pos2::new(252.0, 100.0), egui::vec2(16.0, 16.0)),
            hovered_dup: Rect::from_min_size(Pos2::new(276.0, 100.0), egui::vec2(16.0, 16.0)),
            hovered_eye: Rect::from_min_size(Pos2::new(300.0, 100.0), egui::vec2(16.0, 16.0)),
            hovered_chk: Rect::from_min_size(Pos2::new(324.0, 100.0), egui::vec2(16.0, 16.0)),
            count_after_first_click: 1,
            hidden_after_first_click: false,
            count_after_second_click: 1,
            hidden_after_second_click: true,
        };
        assert!(verify_operation_hover_controls(&base_op).is_ok());

        let mut shifted_eye = base_op.clone();
        shifted_eye.hovered_eye =
            Rect::from_min_size(Pos2::new(290.0, 100.0), egui::vec2(16.0, 16.0));
        assert!(matches!(
            verify_operation_hover_controls(&shifted_eye),
            Err(StepError::Assertion(_))
        ));

        let mut trash_overlaps_eye = base_op;
        trash_overlaps_eye.hovered_trash =
            Rect::from_min_size(Pos2::new(302.0, 100.0), egui::vec2(16.0, 16.0));
        assert!(matches!(
            verify_operation_hover_controls(&trash_overlaps_eye),
            Err(StepError::Assertion(_))
        ));

        let base_ks = KeepOutSetupHoverCapture {
            avoid_name: "Clamps".to_string(),
            setup1_name: "S1".to_string(),
            setup2_name: "S2".to_string(),
            unhovered_avoid_chk: Rect::from_min_size(
                Pos2::new(320.0, 50.0),
                egui::vec2(16.0, 16.0),
            ),
            hovered_avoid_trash: Rect::from_min_size(
                Pos2::new(270.0, 50.0),
                egui::vec2(16.0, 16.0),
            ),
            hovered_avoid_dup: Rect::from_min_size(Pos2::new(295.0, 50.0), egui::vec2(16.0, 16.0)),
            hovered_avoid_chk: Rect::from_min_size(Pos2::new(320.0, 50.0), egui::vec2(16.0, 16.0)),
            avoid_count_after_click: 1,
            avoid_suppressed_after_click: true,
            s1_top_view: Rect::from_min_size(Pos2::new(295.0, 80.0), egui::vec2(16.0, 16.0)),
            s1_generate: Rect::from_min_size(Pos2::new(320.0, 80.0), egui::vec2(16.0, 16.0)),
            s2_trash: Rect::from_min_size(Pos2::new(270.0, 80.0), egui::vec2(16.0, 16.0)),
            s2_top_view: Rect::from_min_size(Pos2::new(295.0, 80.0), egui::vec2(16.0, 16.0)),
            s2_generate: Rect::from_min_size(Pos2::new(320.0, 80.0), egui::vec2(16.0, 16.0)),
        };
        assert!(verify_keepout_and_setup_hover_controls(&base_ks).is_ok());

        let mut shifted_setup_gen = base_ks;
        shifted_setup_gen.s2_generate =
            Rect::from_min_size(Pos2::new(305.0, 80.0), egui::vec2(16.0, 16.0));
        assert!(matches!(
            verify_keepout_and_setup_hover_controls(&shifted_setup_gen),
            Err(StepError::Assertion(_))
        ));
    }
}
