//! Shared headless `egui` widget, text-rect, DragValue, and modal-driving helpers for [`GuiDriver`].
//!
//! Consolidates the duplicated `shapes_texts`, `collect_text_entries`, `edit_drag_value_at`,
//! `find_text_rect_matching_near_row`, `pump_checked_frame`, `click_rendered_label`, and
//! `assert_modal_stability_and_ascii_glyphs` boilerplate across `driver/gui/`.

use chip_gui::{WorkspacePane, app::ChipCutterApp};
use egui::{Pos2, Rect, Vec2};

use crate::{
    builders::gui_harness::{
        ModalStabilityReport, assert_modal_stability_and_ascii_glyphs, click_primary,
        collect_texts, find_exotic_glyph_violations, find_text_rect, find_text_rect_containing,
        key_press, pump_ui_frame,
    },
    registry::StepError,
};

pub(crate) const WORKSPACE_SCREEN: Vec2 = egui::vec2(1440.0, 960.0);
pub(crate) const MODAL_SCREEN: Vec2 = egui::vec2(1280.0, 900.0);
pub(crate) const STABILITY_FRAMES: usize = 10;

/// Extracts all painted text strings from a slice of clipped egui shapes.
pub(crate) fn shapes_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    let mut out = Vec::new();
    for cs in shapes {
        collect_texts(&cs.shape, &mut out);
    }
    out
}

/// Extracts all `(text, visual_bounding_rect)` pairs from clipped egui shapes.
pub(crate) fn collect_text_entries(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, Rect)> {
    fn visit(shape: &egui::Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            egui::Shape::Text(ts) => {
                out.push((ts.galley.text().to_string(), ts.visual_bounding_rect()));
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    visit(s, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in shapes {
        visit(&cs.shape, &mut out);
    }
    out
}

/// Returns the last painted text rect whose string equals `exact`.
pub(crate) fn find_last_text_rect(
    shapes: &[egui::epaint::ClippedShape],
    exact: &str,
) -> Option<Rect> {
    collect_text_entries(shapes)
        .into_iter()
        .rev()
        .find(|(s, _)| s == exact)
        .map(|(_, r)| r)
}

/// Finds the first drawn text rect matching `pred` to the right of `min_x` and within `max_dy`
/// vertical pixels of `row_y`.
pub(crate) fn find_text_rect_matching_near_row(
    shapes: &[egui::epaint::ClippedShape],
    row_y: f32,
    min_x: f32,
    max_dy: f32,
    pred: &impl Fn(&str) -> bool,
) -> Option<Rect> {
    collect_text_entries(shapes)
        .into_iter()
        .find(|(s, r)| r.left() >= min_x && (r.center().y - row_y).abs() <= max_dy && pred(s))
        .map(|(_, r)| r)
}

/// Clicks an `egui::DragValue` at `pos` to enter inline text-edit mode, replaces its text with
/// `value_text`, presses Enter, and settles one frame.
pub(crate) fn edit_drag_value_at(
    ctx: &egui::Context,
    screen: Vec2,
    ft: &mut f64,
    pos: Pos2,
    value_text: String,
    mut render_fn: impl FnMut(&mut egui::Ui),
) -> Vec<egui::epaint::ClippedShape> {
    *ft += 0.016;
    let _ = pump_ui_frame(ctx, screen, *ft, click_primary(pos), &mut render_fn);
    *ft += 0.016;
    let events = vec![
        key_press(egui::Key::A, egui::Modifiers::COMMAND),
        egui::Event::Text(value_text),
        key_press(egui::Key::Enter, egui::Modifiers::NONE),
    ];
    let _ = pump_ui_frame(ctx, screen, *ft, events, &mut render_fn);
    *ft += 0.016;
    pump_ui_frame(ctx, screen, *ft, vec![], &mut render_fn)
}

/// Pumps one frame and returns `(shapes, all_texts, exotic_glyph_violations)`.
pub(crate) fn pump_checked_frame(
    ctx: &egui::Context,
    screen_size: Vec2,
    frame_time: &mut f64,
    events: Vec<egui::Event>,
    ui_fn: impl FnMut(&mut egui::Ui),
) -> (Vec<egui::epaint::ClippedShape>, Vec<String>, Vec<String>) {
    *frame_time += 0.016;
    let shapes = pump_ui_frame(ctx, screen_size, *frame_time, events, ui_fn);
    let texts = shapes_texts(&shapes);
    let violations = find_exotic_glyph_violations(&texts);
    (shapes, texts, violations)
}

/// Finds a button/label matching `needle` (exact first, then substring) and sends a primary click
/// on its center across a freshly pumped frame. Returns `true` if the target was found and clicked.
pub(crate) fn click_rendered_label(
    ctx: &egui::Context,
    screen_size: Vec2,
    frame_time: &mut f64,
    needle: &str,
    mut render_fn: impl FnMut(&mut egui::Ui),
    violations_out: &mut Vec<String>,
) -> bool {
    let (shapes, _, v1) =
        pump_checked_frame(ctx, screen_size, frame_time, Vec::new(), &mut render_fn);
    violations_out.extend(v1);
    let rect: Option<Rect> =
        find_text_rect(&shapes, needle).or_else(|| find_text_rect_containing(&shapes, needle));
    let Some(r) = rect else {
        return false;
    };
    let (_, _, v2) = pump_checked_frame(
        ctx,
        screen_size,
        frame_time,
        click_primary(r.center()),
        &mut render_fn,
    );
    violations_out.extend(v2);
    let (_, _, v3) = pump_checked_frame(ctx, screen_size, frame_time, Vec::new(), &mut render_fn);
    violations_out.extend(v3);
    true
}

/// Convenience wrapper for clicking a label inside open modals (`render_headless_modals_frame`).
pub(crate) fn click_modal_label(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    needle: &str,
    violations: &mut Vec<String>,
) -> bool {
    click_rendered_label(
        ctx,
        MODAL_SCREEN,
        ft,
        needle,
        |ui| app.render_headless_modals_frame(ui.ctx()),
        violations,
    )
}

/// Convenience wrapper for clicking a label inside a single tiled [`WorkspacePane`].
pub(crate) fn click_pane_label(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    pane: WorkspacePane,
    ft: &mut f64,
    needle: &str,
    violations: &mut Vec<String>,
) -> bool {
    click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        ft,
        needle,
        |ui| app.render_headless_single_pane(ui, pane),
        violations,
    )
}

/// Convenience wrapper for pumping one checked modals frame.
pub(crate) fn pump_modals_checked(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
) -> (Vec<egui::epaint::ClippedShape>, Vec<String>, Vec<String>) {
    pump_checked_frame(ctx, MODAL_SCREEN, ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    })
}

/// Convenience wrapper for pumping one checked single-pane frame.
pub(crate) fn pump_pane_checked(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    pane: WorkspacePane,
    ft: &mut f64,
) -> (Vec<egui::epaint::ClippedShape>, Vec<String>, Vec<String>) {
    pump_checked_frame(ctx, WORKSPACE_SCREEN, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, pane);
    })
}

/// Convenience wrapper for verifying 10-frame modal stability + ASCII glyph hygiene on
/// `render_headless_modals_frame`.
pub(crate) fn check_modal_stability(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    label: &str,
    window_id: &str,
    ft: &mut f64,
) -> Result<ModalStabilityReport, StepError> {
    assert_modal_stability_and_ascii_glyphs(
        ctx,
        label,
        window_id,
        MODAL_SCREEN,
        ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )
}

/// Locates the first numeric control rect to the right of `label` on the same visual row.
pub(crate) fn find_value_rect_on_row(
    shapes: &[egui::epaint::ClippedShape],
    label: &str,
) -> Result<Rect, StepError> {
    let lbl_rect = find_text_rect(shapes, label)
        .or_else(|| find_text_rect_containing(shapes, label))
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "UI missing field label '{label}' (rendered: {:?})",
                shapes_texts(shapes)
            ))
        })?;
    collect_text_entries(shapes)
        .into_iter()
        .filter(|(s, r)| {
            r.left() >= lbl_rect.right() - 2.0
                && (r.center().y - lbl_rect.center().y).abs() <= 14.0
                && s.chars().any(|c| c.is_ascii_digit())
        })
        .min_by(|(_, a), (_, b)| a.left().total_cmp(&b.left()))
        .map(|(_, r)| r)
        .ok_or_else(|| {
            StepError::Assertion(format!("UI missing numeric control next to '{label}'"))
        })
}

/// Finds the numeric DragValue next to `label`, clicks it, replaces its text, and commits Enter.
pub(crate) fn edit_drag_value_in_ui(
    ctx: &egui::Context,
    screen: Vec2,
    ft: &mut f64,
    label: &str,
    value_text: String,
    mut render_fn: impl FnMut(&mut egui::Ui),
) -> Result<Vec<egui::epaint::ClippedShape>, StepError> {
    *ft += 0.016;
    let shapes = pump_ui_frame(ctx, screen, *ft, vec![], &mut render_fn);
    let val_rect = find_value_rect_on_row(&shapes, label)?;
    Ok(edit_drag_value_at(
        ctx,
        screen,
        ft,
        val_rect.center(),
        value_text,
        render_fn,
    ))
}

/// Finds `label` (exact or substring, or last exact when `use_last` is true) and sends a primary click.
pub(crate) fn click_text_in_ui_opt(
    ctx: &egui::Context,
    screen: Vec2,
    ft: &mut f64,
    label: &str,
    use_last: bool,
    mut render_fn: impl FnMut(&mut egui::Ui),
) -> Result<Vec<egui::epaint::ClippedShape>, StepError> {
    *ft += 0.016;
    let shapes = pump_ui_frame(ctx, screen, *ft, vec![], &mut render_fn);
    let rect = if use_last {
        find_last_text_rect(&shapes, label)
    } else {
        find_text_rect(&shapes, label).or_else(|| find_text_rect_containing(&shapes, label))
    }
    .ok_or_else(|| {
        StepError::Assertion(format!(
            "UI missing clickable label '{label}' (rendered: {:?})",
            shapes_texts(&shapes)
        ))
    })?;
    *ft += 0.016;
    let _ = pump_ui_frame(
        ctx,
        screen,
        *ft,
        click_primary(rect.center()),
        &mut render_fn,
    );
    *ft += 0.016;
    Ok(pump_ui_frame(ctx, screen, *ft, vec![], &mut render_fn))
}

/// Finds `label` (exact or substring) and sends a primary click.
pub(crate) fn click_text_in_ui(
    ctx: &egui::Context,
    screen: Vec2,
    ft: &mut f64,
    label: &str,
    render_fn: impl FnMut(&mut egui::Ui),
) -> Result<Vec<egui::epaint::ClippedShape>, StepError> {
    click_text_in_ui_opt(ctx, screen, ft, label, false, render_fn)
}

/// Opens the ComboBox next to `row_label` (scrolling if needed) and selects `option_label`.
pub(crate) fn select_combo_option_in_ui(
    ctx: &egui::Context,
    screen: Vec2,
    ft: &mut f64,
    row_label: &str,
    option_label: &str,
    mut render_fn: impl FnMut(&mut egui::Ui),
) -> Result<Vec<egui::epaint::ClippedShape>, StepError> {
    *ft += 0.016;
    let shapes = pump_ui_frame(ctx, screen, *ft, vec![], &mut render_fn);
    let lbl_rect = find_text_rect(&shapes, row_label)
        .or_else(|| find_text_rect_containing(&shapes, row_label))
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "UI missing combo row label '{row_label}' (rendered: {:?})",
                shapes_texts(&shapes)
            ))
        })?;
    let combo_rect = collect_text_entries(&shapes)
        .into_iter()
        .filter(|(s, r)| {
            r.left() >= lbl_rect.right() - 2.0
                && (r.center().y - lbl_rect.center().y).abs() <= 14.0
                && !s.trim().is_empty()
        })
        .min_by(|(_, a), (_, b)| a.left().total_cmp(&b.left()))
        .map(|(_, r)| r)
        .ok_or_else(|| {
            StepError::Assertion(format!("UI missing combo button next to '{row_label}'"))
        })?;
    *ft += 0.016;
    let _ = pump_ui_frame(
        ctx,
        screen,
        *ft,
        click_primary(combo_rect.center()),
        &mut render_fn,
    );
    *ft += 0.016;
    let mut opened_shapes = pump_ui_frame(ctx, screen, *ft, vec![], &mut render_fn);
    let mut opt_rect = find_text_rect(&opened_shapes, option_label)
        .or_else(|| find_text_rect_containing(&opened_shapes, option_label));
    if opt_rect.is_none() {
        let scroll_pt = egui::pos2(combo_rect.center().x, combo_rect.bottom() + 40.0);
        for _ in 0..4 {
            *ft += 0.016;
            opened_shapes = pump_ui_frame(
                ctx,
                screen,
                *ft,
                vec![
                    egui::Event::PointerMoved(scroll_pt),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, -180.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                &mut render_fn,
            );
            opt_rect = find_text_rect(&opened_shapes, option_label)
                .or_else(|| find_text_rect_containing(&opened_shapes, option_label));
            if opt_rect.is_some() {
                break;
            }
        }
    }
    let opt_rect = opt_rect.ok_or_else(|| {
        StepError::Assertion(format!(
            "UI combo '{row_label}' missing option '{option_label}' (rendered: {:?})",
            shapes_texts(&opened_shapes)
        ))
    })?;
    *ft += 0.016;
    let _ = pump_ui_frame(
        ctx,
        screen,
        *ft,
        click_primary(opt_rect.center()),
        &mut render_fn,
    );
    *ft += 0.016;
    Ok(pump_ui_frame(ctx, screen, *ft, vec![], &mut render_fn))
}
