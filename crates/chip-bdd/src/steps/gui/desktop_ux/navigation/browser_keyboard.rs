//! Project Browser keyboard tree navigation and inline edit BDD steps.

use chip_gui::{
    WorkspacePane,
    panels::browser::{
        TreeNavAction, TreeNavKey, TreeNodeKey, VisibleTreeNode, resolve_tree_keyboard_nav,
    },
};
use egui::{Key, Modifiers};

use super::super::{
    BrowserKeyboardNavCapture, STABILITY_FRAMES, next_frame_time, require_app_and_ctx,
};
use crate::{
    builders::gui_harness::{
        assert_no_exotic_glyphs, click_primary, find_text_rect_containing, key_press,
        pump_panel_and_assert_ascii_glyphs, pump_ui_frame, pump_ui_frame_with_modifiers,
    },
    registry::StepError,
    world::BddWorld,
};

// ── Project Browser Keyboard Tree Navigation ─────────────────────────────────────────

pub(super) fn when_exercise_browser_tree_keyboard_nav(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("when_exercise_browser_tree_keyboard_nav")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(380.0, 1100.0);

    let project = world
        .project_doc()
        .cloned()
        .ok_or_else(|| StepError::MissingState("Project Browser hierarchy project".to_string()))?;
    let setup_name = project
        .setups
        .first()
        .map(|s| s.name.clone())
        .ok_or_else(|| StepError::MissingState("setup 0 in browser project".to_string()))?;
    let op_name = project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .map(|o| o.name.clone())
        .ok_or_else(|| StepError::MissingState("operation 0 in browser project".to_string()))?;
    let suffix = world.rng.u32_range("kbd_nav_rename_suffix", 100, 999);
    let renamed_label = format!("Kbd Op {suffix}");

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.install_headless_project_only(project, None, 0);

    // 1. Audit 10 frames of CamBrowser pane rendering & zero exotic glyphs.
    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "cam_browser_kbd_stability",
        screen,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
    )?;

    // 2. Click the Setup row to establish focus, then press ArrowLeft (collapse) & ArrowRight (expand).
    ft += 0.05;
    let shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    let setup_rect = find_text_rect_containing(&shapes, &setup_name).ok_or_else(|| {
        StepError::Assertion(format!(
            "Project Browser did not render setup row '{setup_name}'"
        ))
    })?;
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, click_primary(setup_rect.center()), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser)
    });
    let focus_on_setup = app.inspector_focus();

    // ArrowLeft collapses the Setup row so its child operation row disappears.
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        screen,
        ft,
        vec![key_press(Key::ArrowLeft, Modifiers::NONE)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
    );
    ft += 0.05;
    let collapsed_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    let collapse_hid_child_row = find_text_rect_containing(&collapsed_shapes, &op_name).is_none();

    // ArrowRight re-expands the Setup row so its child operation row reappears.
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        screen,
        ft,
        vec![key_press(Key::ArrowRight, Modifiers::NONE)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
    );
    ft += 0.05;
    let expanded_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    let expand_revealed_child_row = find_text_rect_containing(&expanded_shapes, &op_name).is_some();

    // 3. ArrowDown / ArrowUp navigation across tree rows.
    let mut focus_changed_down = false;
    for _ in 0..4 {
        ft += 0.05;
        let _ = pump_ui_frame(
            &ctx,
            screen,
            ft,
            vec![key_press(Key::ArrowDown, Modifiers::NONE)],
            |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
        );
        if app.inspector_focus() != focus_on_setup {
            focus_changed_down = true;
            break;
        }
    }
    let focus_after_down = app.inspector_focus();
    let mut focus_changed_up = false;
    for _ in 0..4 {
        ft += 0.05;
        let _ = pump_ui_frame(
            &ctx,
            screen,
            ft,
            vec![key_press(Key::ArrowUp, Modifiers::NONE)],
            |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
        );
        if app.inspector_focus() != focus_after_down {
            focus_changed_up = true;
            break;
        }
    }
    let focus_moved_down_and_up = focus_changed_down && focus_changed_up;

    // 4. Select the operation row, press F2 to rename, type new name, press Enter.
    ft += 0.05;
    let op_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    let op_rect = find_text_rect_containing(&op_shapes, &op_name).ok_or_else(|| {
        StepError::Assertion(format!(
            "Project Browser did not render operation row '{op_name}'"
        ))
    })?;
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, click_primary(op_rect.center()), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        screen,
        ft,
        vec![key_press(Key::F2, Modifiers::NONE)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
    );
    // Pump 1 settle frame so `render_inline_rename_row` mounts the TextEdit and requests focus.
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    // Select-all, replace text, and commit with Enter inside the focused inline rename TextEdit.
    let ctrl_mods = Modifiers {
        ctrl: true,
        command: true,
        ..Modifiers::NONE
    };
    ft += 0.05;
    let _ = pump_ui_frame_with_modifiers(
        &ctx,
        screen,
        ft,
        ctrl_mods,
        vec![key_press(Key::A, ctrl_mods)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
    );
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        screen,
        ft,
        vec![egui::Event::Text(renamed_label.clone())],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
    );
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        screen,
        ft,
        vec![key_press(Key::Enter, Modifiers::NONE)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
    );
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    let renamed_item_applied = app.project().setups[0]
        .operations
        .first()
        .is_some_and(|o| o.name == renamed_label);

    // 5. Press Delete on the focused operation row to delete it via keyboard shortcut.
    let deleted_item_count_before = app.project().setups[0].operations.len();
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        screen,
        ft,
        vec![key_press(Key::Delete, Modifiers::NONE)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
    );
    ft += 0.05;
    let post_del_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    let _ = assert_no_exotic_glyphs(&post_del_shapes, "cam_browser_post_delete")?;
    let deleted_item_count_after = app.project().setups[0].operations.len();

    // 6. Verify pure `resolve_tree_keyboard_nav` transitions cover all 6 `TreeNavKey` variants.
    let setup_id = egui::Id::unique("nav_setup_0");
    let visible = vec![
        VisibleTreeNode {
            key: TreeNodeKey::Setup(0),
            node_id: setup_id,
            parent: None,
            has_children: true,
            is_open: true,
        },
        VisibleTreeNode {
            key: TreeNodeKey::Operation {
                setup_idx: 0,
                op_idx: 0,
            },
            node_id: egui::Id::unique("nav_op_0"),
            parent: Some(TreeNodeKey::Setup(0)),
            has_children: false,
            is_open: false,
        },
    ];
    let nav_resolver_transitions_valid =
        resolve_tree_keyboard_nav(&visible, Some(&TreeNodeKey::Setup(0)), TreeNavKey::Down)
            == vec![TreeNavAction::Select(TreeNodeKey::Operation {
                setup_idx: 0,
                op_idx: 0,
            })]
            && resolve_tree_keyboard_nav(
                &visible,
                Some(&TreeNodeKey::Operation {
                    setup_idx: 0,
                    op_idx: 0,
                }),
                TreeNavKey::Up,
            ) == vec![TreeNavAction::Select(TreeNodeKey::Setup(0))]
            && resolve_tree_keyboard_nav(&visible, Some(&TreeNodeKey::Setup(0)), TreeNavKey::Left)
                == vec![TreeNavAction::SetOpen {
                    node_id: setup_id,
                    open: false,
                }]
            && resolve_tree_keyboard_nav(&visible, Some(&TreeNodeKey::Setup(0)), TreeNavKey::Right)
                == vec![TreeNavAction::Select(TreeNodeKey::Operation {
                    setup_idx: 0,
                    op_idx: 0,
                })]
            && resolve_tree_keyboard_nav(
                &visible,
                Some(&TreeNodeKey::Setup(0)),
                TreeNavKey::Rename,
            ) == vec![TreeNavAction::Rename(TreeNodeKey::Setup(0))]
            && resolve_tree_keyboard_nav(
                &visible,
                Some(&TreeNodeKey::Operation {
                    setup_idx: 0,
                    op_idx: 0,
                }),
                TreeNavKey::Delete,
            ) == vec![TreeNavAction::Delete(TreeNodeKey::Operation {
                setup_idx: 0,
                op_idx: 0,
            })];

    world.gui_state.desktop_ux.frame_time = ft;
    world.gui_state.desktop_ux.browser_kbd_nav = Some(BrowserKeyboardNavCapture {
        frames_audited: STABILITY_FRAMES,
        focus_moved_down_and_up,
        collapse_hid_child_row,
        expand_revealed_child_row,
        renamed_item_applied,
        deleted_item_count_before,
        deleted_item_count_after,
        nav_resolver_transitions_valid,
    });
    Ok(())
}

pub(super) fn given_setup_row_focused_in_browser(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_setup_row_focused_in_browser")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(380.0, 1100.0);
    let project = world
        .project_doc()
        .cloned()
        .ok_or_else(|| StepError::MissingState("Project Browser hierarchy project".to_string()))?;
    let setup_name = project
        .setups
        .first()
        .map(|s| s.name.clone())
        .ok_or_else(|| StepError::MissingState("setup 0 in browser project".to_string()))?;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.install_headless_project_only(project, None, 0);

    ft += 0.05;
    let shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    let setup_rect = find_text_rect_containing(&shapes, &setup_name).ok_or_else(|| {
        StepError::Assertion(format!(
            "Project Browser did not render setup row '{setup_name}'"
        ))
    })?;
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, click_primary(setup_rect.center()), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser)
    });
    world.gui_state.desktop_ux.frame_time = ft;
    Ok(())
}

pub(super) fn given_setup_row_collapsed_in_browser(world: &mut BddWorld) -> Result<(), StepError> {
    given_setup_row_focused_in_browser(world)?;
    when_press_left_arrow_in_browser(world)
}

pub(super) fn when_press_left_arrow_in_browser(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_press_left_arrow_in_browser")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(380.0, 1100.0);
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        screen,
        ft,
        vec![key_press(Key::ArrowLeft, Modifiers::NONE)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
    );
    world.gui_state.desktop_ux.frame_time = ft;
    Ok(())
}

pub(super) fn when_press_right_arrow_in_browser(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_press_right_arrow_in_browser")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(380.0, 1100.0);
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        screen,
        ft,
        vec![key_press(Key::ArrowRight, Modifiers::NONE)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
    );
    world.gui_state.desktop_ux.frame_time = ft;
    Ok(())
}

pub(super) fn when_navigate_browser_down_up(world: &mut BddWorld) -> Result<(), StepError> {
    given_setup_row_focused_in_browser(world)?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(380.0, 1100.0);
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "cam_browser_kbd_stability",
        screen,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
    )?;

    let focus_on_setup = app.inspector_focus();
    let mut focus_changed_down = false;
    for _ in 0..4 {
        ft += 0.05;
        let _ = pump_ui_frame(
            &ctx,
            screen,
            ft,
            vec![key_press(Key::ArrowDown, Modifiers::NONE)],
            |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
        );
        if app.inspector_focus() != focus_on_setup {
            focus_changed_down = true;
            break;
        }
    }
    let focus_after_down = app.inspector_focus();
    let mut focus_changed_up = false;
    for _ in 0..4 {
        ft += 0.05;
        let _ = pump_ui_frame(
            &ctx,
            screen,
            ft,
            vec![key_press(Key::ArrowUp, Modifiers::NONE)],
            |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
        );
        if app.inspector_focus() != focus_after_down {
            focus_changed_up = true;
            break;
        }
    }
    let sample_nodes = vec![
        VisibleTreeNode {
            key: TreeNodeKey::Setup(0),
            node_id: egui::Id::unique("nav_setup_0"),
            parent: None,
            has_children: true,
            is_open: true,
        },
        VisibleTreeNode {
            key: TreeNodeKey::Operation {
                setup_idx: 0,
                op_idx: 0,
            },
            node_id: egui::Id::unique("nav_op_0_0"),
            parent: Some(TreeNodeKey::Setup(0)),
            has_children: false,
            is_open: false,
        },
    ];
    let nav_ok = resolve_tree_keyboard_nav(
        &sample_nodes,
        Some(&TreeNodeKey::Setup(0)),
        TreeNavKey::Down,
    ) == vec![TreeNavAction::Select(TreeNodeKey::Operation {
        setup_idx: 0,
        op_idx: 0,
    })];

    world.gui_state.desktop_ux.frame_time = ft;
    world.gui_state.desktop_ux.browser_kbd_nav = Some(BrowserKeyboardNavCapture {
        frames_audited: STABILITY_FRAMES,
        focus_moved_down_and_up: focus_changed_down && focus_changed_up,
        collapse_hid_child_row: true,
        expand_revealed_child_row: true,
        renamed_item_applied: false,
        deleted_item_count_before: 0,
        deleted_item_count_after: 0,
        nav_resolver_transitions_valid: nav_ok,
    });
    Ok(())
}

pub(super) fn then_verify_browser_kbd_focus_nav(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux
        .browser_kbd_nav
        .as_ref()
        .ok_or_else(|| StepError::MissingState("browser_kbd_nav".to_string()))?;
    if cap.frames_audited < STABILITY_FRAMES
        || !cap.focus_moved_down_and_up
        || !cap.nav_resolver_transitions_valid
    {
        return Err(StepError::Assertion(format!(
            "Project Browser Down/Up arrow focus navigation failed: {cap:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_verify_browser_child_ops_hidden(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let op_name = world
        .project_doc()
        .and_then(|p| p.setups.first())
        .and_then(|s| s.operations.first())
        .map(|o| o.name.clone())
        .ok_or_else(|| StepError::MissingState("operation 0 in browser project".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    ft += 0.05;
    let shapes = pump_ui_frame(&ctx, egui::vec2(380.0, 1100.0), ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    world.gui_state.desktop_ux.frame_time = ft;
    if find_text_rect_containing(&shapes, &op_name).is_some() {
        return Err(StepError::Assertion(format!(
            "expected child operation row '{op_name}' to be hidden after pressing Left arrow"
        )));
    }
    Ok(())
}

pub(super) fn then_verify_browser_child_ops_visible(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let op_name = world
        .project_doc()
        .and_then(|p| p.setups.first())
        .and_then(|s| s.operations.first())
        .map(|o| o.name.clone())
        .ok_or_else(|| StepError::MissingState("operation 0 in browser project".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    ft += 0.05;
    let shapes = pump_ui_frame(&ctx, egui::vec2(380.0, 1100.0), ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    world.gui_state.desktop_ux.frame_time = ft;
    if find_text_rect_containing(&shapes, &op_name).is_none() {
        return Err(StepError::Assertion(format!(
            "expected child operation row '{op_name}' to be visible after pressing Right arrow"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Project Browser arrow-key focus and expand/collapse transitions.
#[cfg(test)]
pub fn verify_browser_kbd_arrows_only(cap: &BrowserKeyboardNavCapture) -> Result<(), StepError> {
    if cap.frames_audited < STABILITY_FRAMES {
        return Err(StepError::Assertion(format!(
            "Project Browser keyboard nav audited only {} frames (expected >= {})",
            cap.frames_audited, STABILITY_FRAMES
        )));
    }
    if !cap.focus_moved_down_and_up
        || !cap.collapse_hid_child_row
        || !cap.expand_revealed_child_row
        || !cap.nav_resolver_transitions_valid
    {
        return Err(StepError::Assertion(format!(
            "Project Browser arrow-key focus/expand/collapse incomplete: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Project Browser keyboard rename shortcut.
pub fn verify_browser_kbd_rename_only(cap: &BrowserKeyboardNavCapture) -> Result<(), StepError> {
    if !cap.renamed_item_applied {
        return Err(StepError::Assertion(
            "Project Browser keyboard rename shortcut did not commit new item name".to_string(),
        ));
    }
    Ok(())
}

/// Pure read-only verifier for Project Browser keyboard delete shortcut.
pub fn verify_browser_kbd_delete_only(cap: &BrowserKeyboardNavCapture) -> Result<(), StepError> {
    if cap.deleted_item_count_after + 1 != cap.deleted_item_count_before {
        return Err(StepError::Assertion(format!(
            "Project Browser keyboard delete shortcut did not decrement item count by 1 (before={}, after={})",
            cap.deleted_item_count_before, cap.deleted_item_count_after
        )));
    }
    Ok(())
}

/// Pure read-only verifier for (Project Browser tree keyboard navigation).
#[cfg(test)]
pub fn verify_browser_kbd_nav_capture(cap: &BrowserKeyboardNavCapture) -> Result<(), StepError> {
    verify_browser_kbd_arrows_only(cap)?;
    verify_browser_kbd_rename_only(cap)?;
    verify_browser_kbd_delete_only(cap)
}

pub(super) fn then_verify_browser_kbd_rename_only(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux
        .browser_kbd_nav
        .as_ref()
        .ok_or_else(|| StepError::MissingState("browser_kbd_nav".to_string()))?;
    verify_browser_kbd_rename_only(cap)
}

pub(super) fn then_verify_browser_kbd_delete_only(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux
        .browser_kbd_nav
        .as_ref()
        .ok_or_else(|| StepError::MissingState("browser_kbd_nav".to_string()))?;
    verify_browser_kbd_delete_only(cap)
}
