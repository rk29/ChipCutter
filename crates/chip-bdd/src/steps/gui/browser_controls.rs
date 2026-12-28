//! BDD steps for `behavior/gui/browser_controls_and_menus.feature` (S1–S4).

use chip_cam::{OperationStatus, Setup, WorkOffsetSlot};
use egui::{Pos2, Rect};

use super::{
    browser_and_undo::{
        given_project_with_multiple_reorderable_sections, given_rich_project_in_browser,
    },
    state::{
        ContextMenuCapture, ContextMenuUndoTarget, InlineRenameCapture, KeepOutSetupHoverCapture,
        MAX_CONTROL_HOVER_SHIFT_PX, OpHoverCapture,
    },
    viewport_and_hover::{
        given_open_project_with_sketch_in_browser,
        then_clicking_toggles_visibility_without_deleting,
        then_sketch_hover_stationary_and_no_overlap, when_move_pointer_over_sketch_visibility_icon,
    },
};
use crate::{
    builders::gui_harness::{
        BrowserProjectSpec, HeadlessBrowser, build_browser_project, click_btn, find_text_rect,
        find_text_rect_containing, key_press, trailing_widget_clusters,
    },
    registry::{StepError, StepRegistry},
    steps::params::{
        BrowserCtxUndoAction, BrowserDupTarget, BrowserHoverTarget, BrowserProjectFixture,
        BrowserRowKind, BrowserRowToggleControl, InlineRenameAction, InlineRenameOutcome,
    },
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── Unified Project Browser fixtures, hover stationarity, click-toggle safety, & inline rename
    reg.given_param(
        "an open project with {fixture:BrowserProjectFixture} in the Project Browser",
        given_project_with_browser_fixture,
    );
    reg.when_param(
        "I hover over the {target:BrowserHoverTarget} in the Project Browser",
        when_hover_browser_target,
    );
    reg.when_param(
        "I click the {control:BrowserRowToggleControl} in the Project Browser",
        when_click_browser_toggle_control,
    );
    reg.then_param(
        "the {row:BrowserRowKind} hover controls remain stationary with Delete positioned strictly to the left",
        then_browser_row_hover_controls_stationary,
    );
    reg.then_param(
        "clicking the {control:BrowserRowToggleControl} toggles state without deleting the item",
        then_clicking_browser_toggle_control_safely,
    );

    reg.given(
        "the operation has been renamed inline in the Project Browser",
        given_operation_renamed_inline,
    );
    reg.when(
        "I start inline renaming on the operation in the Project Browser",
        when_start_inline_rename_on_operation,
    );
    reg.when_param(
        "I finish inline renaming on the operation by {action:InlineRenameAction}",
        when_finish_inline_rename_on_operation,
    );
    reg.then_param(
        "inline renaming {outcome:InlineRenameOutcome} operation name",
        then_verify_inline_rename_outcome,
    );
    reg.then(
        "undo restores the original operation name in the Project Browser",
        then_undo_restores_original_operation_name,
    );

    reg.given_param(
        "a Project Browser {action:BrowserCtxUndoAction} context menu action has been applied",
        given_browser_context_menu_action_applied,
    );
    reg.given(
        "the keep-out region has been applied to active setup operations in the Project Browser",
        when_context_menu_apply_keepout,
    );
    reg.given(
        "all nested tree children are collapsed in the Project Browser",
        when_context_menu_collapse_all,
    );
    reg.when(
        "I apply the keep-out region to active setup operations from its Project Browser context menu",
        when_context_menu_apply_keepout,
    );
    reg.when(
        "I suppress the keep-out region from its Project Browser context menu",
        when_context_menu_suppress_keepout,
    );
    reg.when_param(
        "I duplicate the {target:BrowserDupTarget} from its Project Browser context menu",
        when_context_menu_duplicate_target,
    );
    reg.when(
        "I sync the embedded tool from the machine library via the Project Browser context menu",
        when_context_menu_sync_tool_from_machine_library,
    );
    reg.when(
        "I collapse all tree children from the project root context menu",
        when_context_menu_collapse_all,
    );
    reg.when(
        "I expand all tree children from the project root context menu",
        when_context_menu_expand_all,
    );
    reg.then(
        "the keep-out region is linked to active setup operations",
        then_verify_keepout_linked_to_active_ops,
    );
    reg.then(
        "the keep-out region is suppressed in the Project Browser",
        then_verify_keepout_suppressed,
    );
    reg.then(
        "active setup operations are marked out of date",
        then_verify_active_ops_marked_out_of_date,
    );
    reg.then_param(
        "duplicating the {target:BrowserDupTarget} increments its Project Browser count to 2",
        then_verify_duplicate_target_count,
    );
    reg.then(
        "syncing the embedded tool marks affected operations as out of date",
        then_verify_tool_sync_dirty_only,
    );
    reg.then(
        "nested operation rows are hidden in the Project Browser",
        then_verify_nested_ops_hidden_after_collapse,
    );
    reg.then(
        "nested sketch entity rows are visible in the Project Browser",
        then_verify_nested_entities_visible_after_expand,
    );
    reg.then_param(
        "undo restores the prior state for the {action:BrowserCtxUndoAction} context menu action",
        then_verify_context_menu_action_undone,
    );
}

fn given_project_with_browser_fixture(
    world: &mut BddWorld,
    fixture: BrowserProjectFixture,
) -> Result<(), StepError> {
    match fixture {
        BrowserProjectFixture::HiddenOperation => given_project_with_hidden_op_in_browser(world),
        BrowserProjectFixture::NamedOperation => given_project_with_named_op_for_rename(world),
        BrowserProjectFixture::KeepOutAndSetups => {
            given_project_with_keepout_and_setups_in_browser(world)
        }
        BrowserProjectFixture::Sketch => given_open_project_with_sketch_in_browser(world),
        BrowserProjectFixture::ContextMenuItems => given_rich_project_for_context_menus(world),
        BrowserProjectFixture::InspectorSelectionHierarchy => given_rich_project_in_browser(world),
        BrowserProjectFixture::MultipleReorderableSections => {
            given_project_with_multiple_reorderable_sections(world)
        }
    }
}

fn when_hover_browser_target(
    world: &mut BddWorld,
    target: BrowserHoverTarget,
) -> Result<(), StepError> {
    match target {
        BrowserHoverTarget::HiddenOpVisibility => when_hover_hidden_op_visibility(world),
        BrowserHoverTarget::KeepOutSuppression => when_hover_keepout_suppression(world),
        BrowserHoverTarget::SingleSetupRow => when_hover_single_setup_row(world),
        BrowserHoverTarget::FirstSetupRowAfterAddingSecond => {
            when_add_second_setup_and_hover_first_setup_row(world)
        }
        BrowserHoverTarget::SketchVisibility => {
            when_move_pointer_over_sketch_visibility_icon(world)
        }
    }
}

fn when_click_browser_toggle_control(
    world: &mut BddWorld,
    control: BrowserRowToggleControl,
) -> Result<(), StepError> {
    match control {
        BrowserRowToggleControl::OperationVisibility => when_click_hidden_op_visibility(world),
        BrowserRowToggleControl::KeepOutSuppression => when_click_keepout_suppression(world),
        BrowserRowToggleControl::SketchVisibility => Ok(()),
    }
}

fn then_browser_row_hover_controls_stationary(
    world: &mut BddWorld,
    row: BrowserRowKind,
) -> Result<(), StepError> {
    match row {
        BrowserRowKind::Operation => then_op_hover_controls_stationary_and_ordered(world),
        BrowserRowKind::KeepOutRegion => {
            let cap = world
                .gui_state
                .keepout_setup_hover
                .as_ref()
                .ok_or_else(|| {
                    StepError::Execution("missing keepout_setup_hover capture".to_string())
                })?;
            verify_keepout_hover_controls(cap)
        }
        BrowserRowKind::Setup => then_setup_hover_controls_stationary_with_trash_leftmost(world),
        BrowserRowKind::Sketch => then_sketch_hover_stationary_and_no_overlap(world),
    }
}

fn then_clicking_browser_toggle_control_safely(
    world: &mut BddWorld,
    control: BrowserRowToggleControl,
) -> Result<(), StepError> {
    match control {
        BrowserRowToggleControl::OperationVisibility => {
            then_clicking_op_visibility_toggles_safely(world)
        }
        BrowserRowToggleControl::KeepOutSuppression => {
            then_keepout_suppression_toggled_without_delete(world)
        }
        BrowserRowToggleControl::SketchVisibility => {
            then_clicking_toggles_visibility_without_deleting(world)
        }
    }
}

fn when_finish_inline_rename_on_operation(
    world: &mut BddWorld,
    action: InlineRenameAction,
) -> Result<(), StepError> {
    match action {
        InlineRenameAction::CancelWithEscape => when_cancel_inline_rename_with_escape(world),
        InlineRenameAction::CommitWithEnter => when_commit_inline_rename_with_enter(world),
    }
}

fn then_verify_inline_rename_outcome(
    world: &mut BddWorld,
    outcome: InlineRenameOutcome,
) -> Result<(), StepError> {
    match outcome {
        InlineRenameOutcome::CancelsAndPreservesOriginal => {
            then_cancel_inline_rename_preserves_original_name(world)
        }
        InlineRenameOutcome::CommitsAndAppliesNew => {
            then_commit_inline_rename_applies_new_name(world)
        }
    }
}

fn when_context_menu_duplicate_target(
    world: &mut BddWorld,
    target: BrowserDupTarget,
) -> Result<(), StepError> {
    match target {
        BrowserDupTarget::Fixture => when_context_menu_duplicate_fixture(world),
        BrowserDupTarget::Setup => when_context_menu_duplicate_setup(world),
    }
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

/// Verifies keep-out checkbox stays stationary on hover with Trash and Duplicate leftmost.
pub fn verify_keepout_hover_controls(cap: &KeepOutSetupHoverCapture) -> Result<(), StepError> {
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
    Ok(())
}

/// Verifies setup hover controls stay stationary when adding a second setup with Trash leftmost.
pub fn verify_setup_hover_controls(cap: &KeepOutSetupHoverCapture) -> Result<(), StepError> {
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

/// Verifies keep-out checkbox and setup hover controls stay stationary with Trash leftmost.
#[cfg(test)]
pub fn verify_keepout_and_setup_hover_controls(
    cap: &KeepOutSetupHoverCapture,
) -> Result<(), StepError> {
    verify_keepout_hover_controls(cap)?;
    verify_setup_hover_controls(cap)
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
    world.install_project(project);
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

fn when_hover_hidden_op_visibility(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .cloned()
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

    world.gui_state.browser = Some(h);
    Ok(())
}

fn when_click_hidden_op_visibility(world: &mut BddWorld) -> Result<(), StepError> {
    let eye_pos = world
        .gui_state
        .op_hover
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing op_hover state".to_string()))?
        .unhovered_eye
        .center();
    let op_id = world
        .gui_state
        .op_hover
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing op_hover state".to_string()))?
        .op_id
        .clone();
    let h = world
        .gui_state
        .browser
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing live headless browser".to_string()))?;

    let _ = h.step(click_btn(eye_pos, egui::PointerButton::Primary));
    let count_first = h.project.setups.first().map_or(0, |s| s.operations.len());
    let hidden_first = h.hidden.contains(&op_id);

    let _ = h.step(click_btn(eye_pos, egui::PointerButton::Primary));
    let count_second = h.project.setups.first().map_or(0, |s| s.operations.len());
    let hidden_second = h.hidden.contains(&op_id);

    let cap = world
        .gui_state
        .op_hover
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing op_hover state".to_string()))?;
    cap.count_after_first_click = count_first;
    cap.hidden_after_first_click = hidden_first;
    cap.count_after_second_click = count_second;
    cap.hidden_after_second_click = hidden_second;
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
    world.install_project(project);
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

fn when_hover_keepout_suppression(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .cloned()
        .ok_or_else(|| StepError::Execution("missing project".to_string()))?;
    let cap = world
        .gui_state
        .keepout_setup_hover
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing keepout_setup_hover state".to_string()))?;

    let mut h = HeadlessBrowser::new(project);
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

    world.gui_state.browser = Some(h);
    Ok(())
}

fn when_click_keepout_suppression(world: &mut BddWorld) -> Result<(), StepError> {
    let chk_pos = world
        .gui_state
        .keepout_setup_hover
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing keepout_setup_hover state".to_string()))?
        .unhovered_avoid_chk
        .center();
    let h = world
        .gui_state
        .browser
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing live headless browser".to_string()))?;
    let _ = h.step(click_btn(chk_pos, egui::PointerButton::Primary));
    let count_after = h.project.avoid_regions.len();
    let suppressed_after = h
        .project
        .avoid_regions
        .first()
        .is_some_and(|r| r.suppressed);

    let cap = world
        .gui_state
        .keepout_setup_hover
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing keepout_setup_hover state".to_string()))?;
    cap.avoid_count_after_click = count_after;
    cap.avoid_suppressed_after_click = suppressed_after;
    Ok(())
}

fn when_hover_single_setup_row(world: &mut BddWorld) -> Result<(), StepError> {
    ensure_context_menu_browser(world)?;
    let setup1_name = world
        .gui_state
        .keepout_setup_hover
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing keepout_setup_hover state".to_string()))?
        .setup1_name
        .clone();
    let h = world
        .gui_state
        .browser
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing live headless browser".to_string()))?;

    let shapes_s1_base = h.step(vec![egui::Event::PointerMoved(Pos2::new(5.0, 5.0))]);
    let setup_label = find_text_rect(&shapes_s1_base, &setup1_name)
        .ok_or_else(|| StepError::Execution(format!("setup label '{setup1_name}' not found")))?;
    let shapes_s1_hov = h.step(vec![egui::Event::PointerMoved(setup_label.center())]);
    let s1_btns =
        trailing_widget_clusters(&shapes_s1_hov, setup_label.center().y, setup_label.right());
    if s1_btns.len() != 2 {
        return Err(StepError::Assertion(format!(
            "single-setup hover should show 2 buttons [TopView, Generate]; got {s1_btns:?}"
        )));
    }

    let cap = world
        .gui_state
        .keepout_setup_hover
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing keepout_setup_hover state".to_string()))?;
    cap.s1_top_view = s1_btns[0];
    cap.s1_generate = s1_btns[1];
    Ok(())
}

fn when_add_second_setup_and_hover_first_setup_row(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .project_doc()
        .cloned()
        .ok_or_else(|| StepError::Execution("missing project".to_string()))?;
    let cap = world
        .gui_state
        .keepout_setup_hover
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing keepout_setup_hover state".to_string()))?;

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
    world.gui_state.browser = Some(h2);
    Ok(())
}

fn then_keepout_suppression_toggled_without_delete(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .keepout_setup_hover
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing keepout_setup_hover capture".to_string()))?;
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
    verify_setup_hover_controls(cap)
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
    world.install_project(project);
    world.gui_state.rename_capture = Some(InlineRenameCapture {
        original_name,
        cancelled_name,
        committed_name,
        name_after_escape: String::new(),
        name_after_enter: String::new(),
        undo_label: None,
        name_after_undo: String::new(),
    });
    world.cam_2d.expected_undo_check = Some(then_undo_restores_original_operation_name);
    Ok(())
}

fn when_start_inline_rename_on_operation(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .cloned()
        .ok_or_else(|| StepError::Execution("missing project".to_string()))?;
    let original_name = world
        .gui_state
        .rename_capture
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing rename_capture".to_string()))?
        .original_name
        .clone();

    let mut h = HeadlessBrowser::new(project);
    let shapes = h.step(Vec::new());
    let op_row = format!("1. {original_name}");
    let op_pos = find_text_rect(&shapes, &op_row)
        .ok_or_else(|| StepError::Execution(format!("operation row '{op_row}' not found")))?
        .center();
    let _ = h.step(click_btn(op_pos, egui::PointerButton::Primary));
    let _ = h.step(vec![key_press(egui::Key::F2, egui::Modifiers::NONE)]);
    world.gui_state.browser = Some(h);
    Ok(())
}

fn when_cancel_inline_rename_with_escape(world: &mut BddWorld) -> Result<(), StepError> {
    let cancelled_name = world
        .gui_state
        .rename_capture
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing rename_capture".to_string()))?
        .cancelled_name
        .clone();
    let h = world
        .gui_state
        .browser
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing live headless browser".to_string()))?;

    let _ = h.step(vec![
        egui::Event::Text(cancelled_name),
        key_press(egui::Key::Escape, egui::Modifiers::NONE),
    ]);
    let name_after_escape = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .map_or_else(String::new, |o| o.name.clone());

    let cap = world
        .gui_state
        .rename_capture
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing rename_capture".to_string()))?;
    cap.name_after_escape = name_after_escape;
    Ok(())
}

fn when_commit_inline_rename_with_enter(world: &mut BddWorld) -> Result<(), StepError> {
    let committed_name = world
        .gui_state
        .rename_capture
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing rename_capture".to_string()))?
        .committed_name
        .clone();
    let h = world
        .gui_state
        .browser
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing live headless browser".to_string()))?;

    let _ = h.step(Vec::new());
    let _ = h.step(vec![key_press(egui::Key::F2, egui::Modifiers::NONE)]);
    let _ = h.step(Vec::new());
    let _ = h.step(vec![
        key_press(egui::Key::A, egui::Modifiers::COMMAND),
        egui::Event::Text(committed_name),
        key_press(egui::Key::Enter, egui::Modifiers::NONE),
    ]);
    let name_after_enter = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .map_or_else(String::new, |o| o.name.clone());

    let cap = world
        .gui_state
        .rename_capture
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing rename_capture".to_string()))?;
    cap.name_after_enter = name_after_enter;
    Ok(())
}

pub(super) fn when_invoke_undo_in_browser(world: &mut BddWorld) -> Result<(), StepError> {
    let h = world
        .gui_state
        .browser
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing live headless browser".to_string()))?;
    let label = h.undo();

    if let Some(cap) = world.gui_state.rename_capture.as_mut() {
        cap.undo_label = label;
        cap.name_after_undo = h
            .project
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .map_or_else(String::new, |o| o.name.clone());
        return Ok(());
    }
    if let Some(cap) = world.gui_state.menu_capture.as_mut() {
        let target = cap.last_action.take().ok_or_else(|| {
            StepError::Execution(
                "no preceding Project Browser context menu action to undo".to_string(),
            )
        })?;
        match target {
            ContextMenuUndoTarget::KeepOutSuppress => {
                cap.suppress_undo_label = label;
                cap.suppressed_after_undo = h
                    .project
                    .avoid_regions
                    .first()
                    .is_some_and(|r| r.suppressed);
            }
            ContextMenuUndoTarget::DuplicateSetup => {
                cap.dup_setup_undo_label = label;
                cap.setups_after_undo = h.project.setups.len();
            }
            ContextMenuUndoTarget::ToolSync => {
                cap.tool_sync_undo_label = label;
            }
            ContextMenuUndoTarget::DuplicateFixture => {
                cap.dup_fixture_undo_label = label;
                cap.fixtures_after_undo = h.project.setups.first().map_or(0, |s| s.fixtures.len());
            }
        }
        return Ok(());
    }
    Err(StepError::Execution(
        "no active rename or context-menu browser capture for Undo".to_string(),
    ))
}

fn then_cancel_inline_rename_preserves_original_name(
    world: &mut BddWorld,
) -> Result<(), StepError> {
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
    Ok(())
}

fn then_commit_inline_rename_applies_new_name(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .rename_capture
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing rename_capture".to_string()))?;
    if cap.name_after_enter != cap.committed_name {
        return Err(StepError::Assertion(format!(
            "Enter must commit inline rename: expected '{}', got '{}'",
            cap.committed_name, cap.name_after_enter
        )));
    }
    Ok(())
}

fn then_undo_restores_original_operation_name(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .rename_capture
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing rename_capture".to_string()))?;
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
    world.install_project(project);
    world.gui_state.menu_capture = Some(ContextMenuCapture {
        project_name,
        avoid_id,
        avoid_name,
        setup_name,
        fixture_name,
        sketch_name,
        entity_name,
        op_name,
        last_action: None,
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

fn given_operation_renamed_inline(world: &mut BddWorld) -> Result<(), StepError> {
    when_start_inline_rename_on_operation(world)?;
    when_commit_inline_rename_with_enter(world)
}

fn given_browser_context_menu_action_applied(
    world: &mut BddWorld,
    action: BrowserCtxUndoAction,
) -> Result<(), StepError> {
    match action {
        BrowserCtxUndoAction::KeepOutSuppress => {
            when_context_menu_apply_keepout(world)?;
            when_context_menu_suppress_keepout(world)
        }
        BrowserCtxUndoAction::DuplicateSetup => when_context_menu_duplicate_setup(world),
        BrowserCtxUndoAction::DuplicateFixture => when_context_menu_duplicate_fixture(world),
        BrowserCtxUndoAction::ToolSync => when_context_menu_sync_tool_from_machine_library(world),
    }
}

fn ensure_context_menu_browser(world: &mut BddWorld) -> Result<(), StepError> {
    if world.gui_state.browser.is_none() {
        let project = world
            .project_doc()
            .cloned()
            .ok_or_else(|| StepError::Execution("missing project".to_string()))?;
        let mut h = HeadlessBrowser::new(project);
        // Simulate an updated machine-library revision of T1 so "Sync from Machine Library"
        // performs a real non-no-op overwrite under idempotent `SyncProjectTools`.
        if let Some(gt) = h.global_tools.tools.first_mut()
            && let Some(p) = gt.presets.first_mut()
        {
            p.spindle_rpm += 500.0;
        }
        let _ = h.step(Vec::new());
        world.gui_state.browser = Some(h);
    }
    Ok(())
}

fn when_context_menu_apply_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    ensure_context_menu_browser(world)?;
    let (avoid_name, avoid_id) = {
        let cap = world
            .gui_state
            .menu_capture
            .as_ref()
            .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?;
        (cap.avoid_name.clone(), cap.avoid_id.clone())
    };
    let h = world
        .gui_state
        .browser
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing live headless browser".to_string()))?;

    click_context_item(h, &avoid_name, false, "Apply to Active Setup Ops")?;
    let linked_after_apply = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .is_some_and(|op| op.avoid.shared_region_ids.contains(&avoid_id));
    let dirty_after_apply = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .is_some_and(|op| op.runtime_status == OperationStatus::Dirty);

    let cap = world
        .gui_state
        .menu_capture
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?;
    cap.linked_after_apply = linked_after_apply;
    cap.dirty_after_apply = dirty_after_apply;
    Ok(())
}

fn when_context_menu_suppress_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    ensure_context_menu_browser(world)?;
    let avoid_name = world
        .gui_state
        .menu_capture
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?
        .avoid_name
        .clone();
    let h = world
        .gui_state
        .browser
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing live headless browser".to_string()))?;

    if let Some(op) = h
        .project
        .setups
        .first_mut()
        .and_then(|s| s.operations.first_mut())
    {
        op.runtime_status = OperationStatus::Clean;
    }
    click_context_item(h, &avoid_name, false, "Suppress")?;
    let suppressed_after_ctx = h
        .project
        .avoid_regions
        .first()
        .is_some_and(|r| r.suppressed);
    let dirty_after_suppress = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .is_some_and(|op| op.runtime_status == OperationStatus::Dirty);

    let cap = world
        .gui_state
        .menu_capture
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?;
    cap.suppressed_after_ctx = suppressed_after_ctx;
    cap.dirty_after_suppress = dirty_after_suppress;
    cap.last_action = Some(ContextMenuUndoTarget::KeepOutSuppress);
    Ok(())
}

fn when_context_menu_duplicate_setup(world: &mut BddWorld) -> Result<(), StepError> {
    ensure_context_menu_browser(world)?;
    let setup_name = world
        .gui_state
        .menu_capture
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?
        .setup_name
        .clone();
    let h = world
        .gui_state
        .browser
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing live headless browser".to_string()))?;

    click_context_item(h, &setup_name, false, "Duplicate Setup")?;
    let setups_after_dup = h.project.setups.len();

    let cap = world
        .gui_state
        .menu_capture
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?;
    cap.setups_after_dup = setups_after_dup;
    cap.last_action = Some(ContextMenuUndoTarget::DuplicateSetup);
    Ok(())
}

fn when_context_menu_sync_tool_from_machine_library(world: &mut BddWorld) -> Result<(), StepError> {
    ensure_context_menu_browser(world)?;
    let h = world
        .gui_state
        .browser
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing live headless browser".to_string()))?;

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
    click_context_item(h, "T1 -", true, "Sync from Machine Library")?;
    let dirty_after_tool_sync = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .is_some_and(|op| op.runtime_status == OperationStatus::Dirty);

    let cap = world
        .gui_state
        .menu_capture
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?;
    cap.dirty_after_tool_sync = dirty_after_tool_sync;
    cap.last_action = Some(ContextMenuUndoTarget::ToolSync);
    Ok(())
}

fn when_context_menu_duplicate_fixture(world: &mut BddWorld) -> Result<(), StepError> {
    ensure_context_menu_browser(world)?;
    let fixture_name = world
        .gui_state
        .menu_capture
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?
        .fixture_name
        .clone();
    let h = world
        .gui_state
        .browser
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing live headless browser".to_string()))?;

    if let Some(op) = h
        .project
        .setups
        .first_mut()
        .and_then(|s| s.operations.first_mut())
    {
        op.runtime_status = OperationStatus::Clean;
    }
    click_context_item(h, &fixture_name, false, "Duplicate")?;
    let fixtures_after_dup = h.project.setups.first().map_or(0, |s| s.fixtures.len());
    let dirty_after_fixture_dup = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .is_some_and(|op| op.runtime_status == OperationStatus::Dirty);

    let cap = world
        .gui_state
        .menu_capture
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?;
    cap.fixtures_after_dup = fixtures_after_dup;
    cap.dirty_after_fixture_dup = dirty_after_fixture_dup;
    cap.last_action = Some(ContextMenuUndoTarget::DuplicateFixture);
    Ok(())
}

fn when_context_menu_collapse_all(world: &mut BddWorld) -> Result<(), StepError> {
    ensure_context_menu_browser(world)?;
    let (project_name, op_name) = {
        let cap = world
            .gui_state
            .menu_capture
            .as_ref()
            .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?;
        (cap.project_name.clone(), cap.op_name.clone())
    };
    let h = world
        .gui_state
        .browser
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing live headless browser".to_string()))?;

    click_context_item(h, &project_name, false, "Collapse All")?;
    let collapsed_shapes = h.step(Vec::new());
    let op_row = format!("1. {op_name}");
    let op_hidden_after_collapse = find_text_rect(&collapsed_shapes, &op_row).is_none();

    let cap = world
        .gui_state
        .menu_capture
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?;
    cap.op_hidden_after_collapse = op_hidden_after_collapse;
    Ok(())
}

fn when_context_menu_expand_all(world: &mut BddWorld) -> Result<(), StepError> {
    ensure_context_menu_browser(world)?;
    let (project_name, entity_name) = {
        let cap = world
            .gui_state
            .menu_capture
            .as_ref()
            .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?;
        (cap.project_name.clone(), cap.entity_name.clone())
    };
    let h = world
        .gui_state
        .browser
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing live headless browser".to_string()))?;

    click_context_item(h, &project_name, false, "Expand All")?;
    let expanded_shapes = h.step(Vec::new());
    let entity_visible_after_expand = find_text_rect(&expanded_shapes, &entity_name).is_some();

    let cap = world
        .gui_state
        .menu_capture
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?;
    cap.entity_visible_after_expand = entity_visible_after_expand;
    Ok(())
}

/// Pure read-only verifier for keep-out region link on active setup operations.
pub fn verify_keepout_linked_to_active_ops(cap: &ContextMenuCapture) -> Result<(), StepError> {
    if !cap.linked_after_apply {
        return Err(StepError::Assertion(
            "Apply to Active Setup Ops did not link keep-out region to active operations"
                .to_string(),
        ));
    }
    Ok(())
}

/// Pure read-only verifier for keep-out region suppression state.
pub fn verify_keepout_suppressed(cap: &ContextMenuCapture) -> Result<(), StepError> {
    if !cap.suppressed_after_ctx {
        return Err(StepError::Assertion(
            "Keep-Out Suppress did not mark keep-out region suppressed".to_string(),
        ));
    }
    Ok(())
}

/// Pure read-only verifier that active setup operations are currently marked out of date.
pub fn verify_active_ops_marked_out_of_date(is_dirty: bool) -> Result<(), StepError> {
    if !is_dirty {
        return Err(StepError::Assertion(
            "active setup operation was not marked out of date (Dirty)".to_string(),
        ));
    }
    Ok(())
}

/// Pure read-only verifier for Project Browser Collapse All current state.
pub fn verify_browser_tree_collapsed(cap: &ContextMenuCapture) -> Result<(), StepError> {
    if !cap.op_hidden_after_collapse {
        return Err(StepError::Assertion(
            "Collapse All did not hide nested operation rows in the Project Browser".to_string(),
        ));
    }
    Ok(())
}

/// Pure read-only verifier for Project Browser Expand All current state.
pub fn verify_browser_tree_expanded(cap: &ContextMenuCapture) -> Result<(), StepError> {
    if !cap.entity_visible_after_expand {
        return Err(StepError::Assertion(
            "Expand All did not reveal nested sketch entity rows in the Project Browser"
                .to_string(),
        ));
    }
    Ok(())
}

/// Pure read-only verifier for duplicating a setup or fixture via browser context menu.
pub fn verify_browser_duplicate_target_count(
    cap: &ContextMenuCapture,
    target: BrowserDupTarget,
) -> Result<(), StepError> {
    match target {
        BrowserDupTarget::Setup => {
            if cap.setups_after_dup != 2 {
                return Err(StepError::Assertion(format!(
                    "Duplicate Setup expected 2 setups, got {}",
                    cap.setups_after_dup
                )));
            }
        }
        BrowserDupTarget::Fixture => {
            if cap.fixtures_after_dup != 2 || !cap.dirty_after_fixture_dup {
                return Err(StepError::Assertion(format!(
                    "Duplicate Fixture expected 2 fixtures and dirty op, got count={} dirty={}",
                    cap.fixtures_after_dup, cap.dirty_after_fixture_dup
                )));
            }
        }
    }
    Ok(())
}

/// Pure read-only verifier for syncing embedded tool from machine library.
pub fn verify_tool_sync_marked_dirty(cap: &ContextMenuCapture) -> Result<(), StepError> {
    if !cap.dirty_after_tool_sync {
        return Err(StepError::Assertion(
            "Sync from Machine Library did not mark affected operation out of date".to_string(),
        ));
    }
    Ok(())
}

/// Pure read-only verifier for standalone Undo of a browser context menu action.
pub fn verify_context_menu_action_undone(
    cap: &ContextMenuCapture,
    action: BrowserCtxUndoAction,
) -> Result<(), StepError> {
    match action {
        BrowserCtxUndoAction::KeepOutSuppress => {
            if cap.suppress_undo_label.as_deref() != Some("Toggle Shared Keep-Out Suppress")
                || cap.suppressed_after_undo
            {
                return Err(StepError::Assertion(format!(
                    "Keep-Out Suppress Undo failed: label={:?} suppressed_after={}",
                    cap.suppress_undo_label, cap.suppressed_after_undo
                )));
            }
        }
        BrowserCtxUndoAction::DuplicateSetup => {
            if cap.dup_setup_undo_label.as_deref() != Some("Duplicate Setup")
                || cap.setups_after_undo != 1
            {
                return Err(StepError::Assertion(format!(
                    "Duplicate Setup Undo failed: label={:?} setups_after={}",
                    cap.dup_setup_undo_label, cap.setups_after_undo
                )));
            }
        }
        BrowserCtxUndoAction::DuplicateFixture => {
            if cap.dup_fixture_undo_label.as_deref() != Some("Duplicate Fixture")
                || cap.fixtures_after_undo != 1
            {
                return Err(StepError::Assertion(format!(
                    "Duplicate Fixture Undo failed: label={:?} fixtures_after={}",
                    cap.dup_fixture_undo_label, cap.fixtures_after_undo
                )));
            }
        }
        BrowserCtxUndoAction::ToolSync => {
            if cap.tool_sync_undo_label.as_deref() != Some("Sync Tool from Machine Library") {
                return Err(StepError::Assertion(format!(
                    "Sync Tool Undo failed: label={:?}",
                    cap.tool_sync_undo_label
                )));
            }
        }
    }
    Ok(())
}

fn then_verify_keepout_linked_to_active_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .menu_capture
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?;
    verify_keepout_linked_to_active_ops(cap)
}

fn then_verify_keepout_suppressed(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .menu_capture
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?;
    verify_keepout_suppressed(cap)
}

fn then_verify_active_ops_marked_out_of_date(world: &mut BddWorld) -> Result<(), StepError> {
    let h = world
        .gui_state
        .browser
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing live headless browser".to_string()))?;
    let is_dirty = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .is_some_and(|op| op.runtime_status == OperationStatus::Dirty);
    verify_active_ops_marked_out_of_date(is_dirty)
}

fn then_verify_duplicate_target_count(
    world: &mut BddWorld,
    target: BrowserDupTarget,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .menu_capture
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?;
    verify_browser_duplicate_target_count(cap, target)
}

fn then_verify_tool_sync_dirty_only(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .menu_capture
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?;
    verify_tool_sync_marked_dirty(cap)
}

fn then_verify_context_menu_action_undone(
    world: &mut BddWorld,
    action: BrowserCtxUndoAction,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .menu_capture
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?;
    verify_context_menu_action_undone(cap, action)
}

fn then_verify_nested_ops_hidden_after_collapse(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .menu_capture
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?;
    verify_browser_tree_collapsed(cap)
}

fn then_verify_nested_entities_visible_after_expand(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .menu_capture
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?;
    verify_browser_tree_expanded(cap)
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
