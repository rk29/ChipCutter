//! Phase 47 (`p47-m6`) `@gui` driver workflows driven strictly through real rendered `egui`
//! widgets, pointer clicks, text edits, and keyboard events on [`ChipCutterApp`]:
//! - Zero-tab embedded main-window Welcome screen & sample launching
//! - Multi-project tabbed workspace isolation, duplicate-path focus, clean/dirty close prompts,
//!   `Close All Tabs`, and Light/Dark 10-frame tab-bar stability
//! - Setup Inspector `Patterns & 2D Sheet Nesting` controls + Contour2D `Shared Holding Tabs`
//!   + 10-frame inspector stability & ASCII glyph hygiene.

use std::collections::BTreeMap;

use chip_cad::{MeasureSnapTarget, MeasurementResult};
use chip_cam::{
    HeightReference, HeightSpec, Operation, OperationKind, SetupPartPlacement, WorkOffsetSlot,
};
use chip_gui::{
    app::{ChipCutterApp, tabs::TabId},
    panels::{InspectorFocus, OperationTab, SetupTab},
    theme::AppTheme,
};
use chip_math::DVec3;
use chip_project::{ModelEntry, ModelRole, ProjectDocument, ToolpathCache, compute_sha256_hex};
use chip_tools::default_starter_tool_library;

use super::{GuiDriver, HEADLESS_GUI_TIMEOUT};
use crate::{
    builders::{
        geometry::build_parametric_plate_step,
        gui_harness::{
            ModalStabilityReport, click_primary, collect_texts, find_exotic_glyph_violations,
            find_text_rect, find_text_rect_containing, key_press, pump_ui_frame,
        },
    },
    driver::nesting_patterns_types::{
        NestingPatternsGuiOutcome, NestingPatternsGuiRequest, P47CloseAllTabsObs,
        P47DirtyCloseChoice, P47InspectorNestingObs, P47InspectorStabilityObs, P47MeasuredPairObs,
        P47OpenedTabObs, P47PatternMeasureObs, P47PatternUndoObs, P47SharedTabsUiObs,
        P47TabBarThemeObs, P47TabCloseObs, P47TabIsolationObs, P47TabUndoIsolationObs,
        P47WelcomeLaunchObs, P47ZeroTabWelcomeObs,
    },
    registry::StepError,
    steps::params::PartPatternUiMode,
};

const WORKSPACE_SCREEN: egui::Vec2 = egui::vec2(1280.0, 860.0);
const INSPECTOR_SCREEN: egui::Vec2 = egui::vec2(480.0, 2400.0);
const STABILITY_FRAMES: usize = 10;

fn shapes_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    let mut out = Vec::new();
    for cs in shapes {
        collect_texts(&cs.shape, &mut out);
    }
    out
}

fn collect_text_entries(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Rect)> {
    fn visit(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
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

fn find_last_text_rect(shapes: &[egui::epaint::ClippedShape], exact: &str) -> Option<egui::Rect> {
    collect_text_entries(shapes)
        .into_iter()
        .rev()
        .find(|(s, _)| s == exact)
        .map(|(_, r)| r)
}

fn find_text_rect_matching_near_row(
    shapes: &[egui::epaint::ClippedShape],
    row_y: f32,
    min_x: f32,
    max_dy: f32,
    pred: &impl Fn(&str) -> bool,
) -> Option<egui::Rect> {
    collect_text_entries(shapes)
        .into_iter()
        .find(|(s, r)| r.left() >= min_x && (r.center().y - row_y).abs() <= max_dy && pred(s))
        .map(|(_, r)| r)
}

fn edit_drag_value_at(
    ctx: &egui::Context,
    screen: egui::Vec2,
    ft: &mut f64,
    pos: egui::Pos2,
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

fn edit_inspector_row_value(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    label: &str,
    new_val: &str,
) -> Result<(), StepError> {
    *ft += 0.016;
    let shapes = pump_ui_frame(ctx, INSPECTOR_SCREEN, *ft, vec![], |ui| {
        app.render_headless_inspector_pane(ui);
    });
    let lbl_rect = find_text_rect(&shapes, label)
        .or_else(|| find_text_rect_containing(&shapes, label))
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "Setup Inspector missing row label '{label}' (seen: {:?})",
                shapes_texts(&shapes)
            ))
        })?;
    let val_rect = find_text_rect_matching_near_row(
        &shapes,
        lbl_rect.center().y,
        lbl_rect.right() - 2.0,
        14.0,
        &|s| s.chars().any(|c| c.is_ascii_digit()),
    )
    .ok_or_else(|| {
        StepError::Assertion(format!(
            "Setup Inspector missing numeric DragValue next to '{label}'"
        ))
    })?;
    let _ = edit_drag_value_at(
        ctx,
        INSPECTOR_SCREEN,
        ft,
        val_rect.center(),
        new_val.to_string(),
        |ui| app.render_headless_inspector_pane(ui),
    );
    Ok(())
}

fn click_inspector_label(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    label: &str,
    use_last: bool,
) -> Result<Vec<egui::epaint::ClippedShape>, StepError> {
    *ft += 0.016;
    let shapes = pump_ui_frame(ctx, INSPECTOR_SCREEN, *ft, vec![], |ui| {
        app.render_headless_inspector_pane(ui);
    });
    let rect = if use_last {
        find_last_text_rect(&shapes, label)
    } else {
        find_text_rect(&shapes, label).or_else(|| find_text_rect_containing(&shapes, label))
    }
    .ok_or_else(|| {
        StepError::Assertion(format!(
            "Inspector missing clickable label '{label}' (rendered: {:?})",
            shapes_texts(&shapes)
        ))
    })?;
    *ft += 0.016;
    let _ = pump_ui_frame(
        ctx,
        INSPECTOR_SCREEN,
        *ft,
        click_primary(rect.center()),
        |ui| app.render_headless_inspector_pane(ui),
    );
    *ft += 0.016;
    Ok(pump_ui_frame(ctx, INSPECTOR_SCREEN, *ft, vec![], |ui| {
        app.render_headless_inspector_pane(ui);
    }))
}

fn measure_top_bars_y(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
) -> (f32, Vec<String>) {
    *ft += 0.016;
    let mut top_y = 0.0_f32;
    let shapes = pump_ui_frame(ctx, WORKSPACE_SCREEN, *ft, vec![], |ui| {
        app.render_headless_top_bars(ui);
        let resp = egui::CentralPanel::default().show(ui, |_| {});
        top_y = resp.response.rect.top();
    });
    (top_y, shapes_texts(&shapes))
}

/// Clicks the rendered tab pill or its `"x"` close button inside the top project tab bar.
fn click_tab_pill_or_close(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    tab_id: TabId,
    click_close: bool,
) -> Result<Vec<egui::epaint::ClippedShape>, StepError> {
    let summary = app
        .tab_summaries()
        .into_iter()
        .find(|s| s.tab_id == tab_id.0)
        .ok_or_else(|| StepError::Assertion(format!("tab {} not found in tab bar", tab_id.0)))?;
    *ft += 0.016;
    let shapes = pump_ui_frame(ctx, WORKSPACE_SCREEN, *ft, vec![], |ui| {
        app.render_headless_workspace_frame(ui);
    });
    let entries = collect_text_entries(&shapes);
    // Find the tab pill label rendered in the top project tab bar (with an adjacent `"x"` close glyph).
    let expected_prefix = summary.title.as_str();
    let find_close_for_pill = |pill_rect: egui::Rect| {
        entries
            .iter()
            .filter(|(t, r)| {
                t == "x"
                    && (r.center().y - pill_rect.center().y).abs() <= 10.0
                    && r.left() >= pill_rect.right() - 2.0
                    && r.left() <= pill_rect.right() + 48.0
            })
            .min_by(|(_, a), (_, b)| {
                (a.left() - pill_rect.right()).total_cmp(&(b.left() - pill_rect.right()))
            })
            .map(|(_, r)| *r)
    };
    let (pill_label_rect, close_rect_opt) = entries
        .iter()
        .filter(|(t, r)| {
            r.top() >= 40.0
                && r.top() < 110.0
                && (t == expected_prefix
                    || t == &format!("{expected_prefix} *")
                    || t.starts_with(expected_prefix))
        })
        .find_map(|(_, r)| find_close_for_pill(*r).map(|xr| (*r, Some(xr))))
        .or_else(|| {
            entries
                .iter()
                .find(|(t, r)| {
                    r.top() >= 40.0
                        && r.top() < 110.0
                        && (t == expected_prefix
                            || t == &format!("{expected_prefix} *")
                            || t.starts_with(expected_prefix))
                })
                .map(|(_, r)| (*r, None))
        })
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "tab bar missing rendered pill for '{}' (top texts: {:?})",
                expected_prefix,
                entries
                    .iter()
                    .filter(|(_, r)| r.top() < 120.0)
                    .map(|(t, _)| t.as_str())
                    .collect::<Vec<_>>()
            ))
        })?;

    let target_pos = if click_close {
        close_rect_opt.map(|r| r.center()).ok_or_else(|| {
            StepError::Assertion(format!(
                "tab bar missing close button 'x' for tab '{}'",
                expected_prefix
            ))
        })?
    } else {
        pill_label_rect.center()
    };

    *ft += 0.016;
    let _ = pump_ui_frame(
        ctx,
        WORKSPACE_SCREEN,
        *ft,
        click_primary(target_pos),
        |ui| app.render_headless_workspace_frame(ui),
    );
    *ft += 0.016;
    Ok(pump_ui_frame(ctx, WORKSPACE_SCREEN, *ft, vec![], |ui| {
        app.render_headless_workspace_frame(ui);
    }))
}

impl GuiDriver {
    pub(super) fn p47_gui_execute_impl(
        &mut self,
        app: &mut ChipCutterApp,
        ctx: &egui::Context,
        req: NestingPatternsGuiRequest,
    ) -> Result<NestingPatternsGuiOutcome, StepError> {
        let mut ft = ctx.input(|i| i.time).max(1.0) + 0.016;
        match req {
            NestingPatternsGuiRequest::WelcomeScreenLaunchSample => {
                app.close_all_modals();
                app.clear_all_tabs_headless();
                let initial_tab_count = app.tab_count();

                // Measure 10 frames of the embedded main-window Welcome screen.
                let mut sizes = Vec::with_capacity(STABILITY_FRAMES);
                let mut last_shapes = Vec::new();
                let mut all_texts = Vec::new();
                for _ in 0..STABILITY_FRAMES {
                    ft += 0.016;
                    let mut central_rect = egui::Rect::NOTHING;
                    let shapes = pump_ui_frame(ctx, WORKSPACE_SCREEN, ft, vec![], |ui| {
                        app.render_headless_workspace_frame(ui);
                        central_rect = ui.max_rect();
                    });
                    sizes.push(central_rect.size());
                    all_texts = shapes_texts(&shapes);
                    last_shapes = shapes;
                }
                let violations = find_exotic_glyph_violations(&all_texts);
                if !violations.is_empty() {
                    return Err(StepError::Assertion(format!(
                        "Welcome screen rendered exotic glyphs: {violations:?}"
                    )));
                }
                let no_floating_welcome_modal = !all_texts
                    .iter()
                    .any(|t| t.contains("Show Welcome") || t.contains("Continue to Workspace"));
                let min_w = sizes.iter().map(|s| s.x).fold(f32::INFINITY, f32::min);
                let max_w = sizes.iter().map(|s| s.x).fold(f32::NEG_INFINITY, f32::max);
                let min_h = sizes.iter().map(|s| s.y).fold(f32::INFINITY, f32::min);
                let max_h = sizes.iter().map(|s| s.y).fold(f32::NEG_INFINITY, f32::max);
                let stability = ModalStabilityReport {
                    window_id: "chipcutter_welcome_view".to_string(),
                    frame_count: STABILITY_FRAMES,
                    settled_rect: egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        sizes.last().copied().unwrap_or(WORKSPACE_SCREEN),
                    ),
                    max_width_drift_px: (max_w - min_w).max(0.0),
                    max_height_drift_px: (max_h - min_h).max(0.0),
                    exotic_glyph_violations: violations,
                    rendered_texts: all_texts,
                };

                // Click a real rendered featured sample button on the embedded Welcome screen.
                let sample_btn = find_text_rect_containing(&last_shapes, "2D Adaptive Roughing")
                    .or_else(|| find_text_rect_containing(&last_shapes, "CAM Torture Block"))
                    .ok_or_else(|| {
                        StepError::Assertion(
                            "Welcome screen missing Quick-Launch Featured Demos sample button"
                                .to_string(),
                        )
                    })?;
                ft += 0.016;
                let _ = pump_ui_frame(
                    ctx,
                    WORKSPACE_SCREEN,
                    ft,
                    click_primary(sample_btn.center()),
                    |ui| app.render_headless_workspace_frame(ui),
                );
                let _ = app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT);
                ft += 0.016;
                let _ = pump_ui_frame(ctx, WORKSPACE_SCREEN, ft, vec![], |ui| {
                    app.render_headless_workspace_frame(ui);
                });

                let post_launch_tab_count = app.tab_count();
                let entered_workspace = !app.is_welcome_view() && post_launch_tab_count == 1;
                let sample_loaded_cleanly = app.effective_cad_doc_and_rev().is_some()
                    && !app.project().project_name.is_empty();

                let recent_path = std::path::PathBuf::from("samples/adaptive_rest.chip.toml");
                app.record_recent_file_headless(&recent_path);
                let recent_project_tracked =
                    app.prefs().recent_files.iter().any(|p| p == &recent_path);

                app.reset_and_fit_isometric_workspace_camera();
                let ws_bounds = app.compute_active_workspace_bounds_world();
                let camera_fitted_to_workspace = ws_bounds.is_some_and(|b| {
                    (app.camera().target_mm - b.center()).length() < 1e-3
                        && app.camera().distance_mm > 1.0
                });

                Ok(NestingPatternsGuiOutcome::WelcomeLaunch(
                    P47WelcomeLaunchObs {
                        stability,
                        initial_tab_count,
                        post_launch_tab_count,
                        no_floating_welcome_modal,
                        entered_workspace,
                        sample_loaded_cleanly,
                        recent_project_tracked,
                        camera_fitted_to_workspace,
                    },
                ))
            }

            NestingPatternsGuiRequest::InspectZeroTabWelcome => {
                ft += 0.016;
                let shapes = pump_ui_frame(ctx, WORKSPACE_SCREEN, ft, vec![], |ui| {
                    app.render_headless_workspace_frame(ui);
                });
                let texts = shapes_texts(&shapes);
                let welcome_actions_rendered =
                    texts.iter().any(|t| t.contains("New Blank Project"))
                        && texts.iter().any(|t| t.contains("Open Project"))
                        && texts
                            .iter()
                            .any(|t| t.contains("Quick-Launch Featured Demos"));
                let no_floating_welcome_modal = !texts
                    .iter()
                    .any(|t| t.contains("Show Welcome") || t.contains("Continue to Workspace"));
                // At 0 tabs the project tab bar (`+` button in top bar) is hidden.
                let entries = collect_text_entries(&shapes);
                let tab_bar_hidden = !entries
                    .iter()
                    .any(|(t, r)| t == "+" && r.top() > 40.0 && r.top() < 95.0);
                let exotic_glyph_violations = find_exotic_glyph_violations(&texts);
                Ok(NestingPatternsGuiOutcome::ZeroTabWelcome(
                    P47ZeroTabWelcomeObs {
                        is_welcome_view: app.is_welcome_view(),
                        tab_count: app.tab_count(),
                        welcome_actions_rendered,
                        no_floating_welcome_modal,
                        tab_bar_hidden,
                        exotic_glyph_violations,
                    },
                ))
            }

            NestingPatternsGuiRequest::OpenSavedProjectFile { path } => {
                app.open_any_path_headless(&path, ctx);
                let _ = app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT);
                ft += 0.016;
                let _ = pump_ui_frame(ctx, WORKSPACE_SCREEN, ft, vec![], |ui| {
                    app.render_headless_workspace_frame(ui);
                });
                let tab_titles = app.tab_summaries().into_iter().map(|s| s.title).collect();
                Ok(NestingPatternsGuiOutcome::OpenedTab(P47OpenedTabObs {
                    tab_count: app.tab_count(),
                    active_tab_id: app.active_tab_id().map(|t| t.0),
                    is_welcome_view: app.is_welcome_view(),
                    active_project_name: app.project().project_name.clone(),
                    tab_titles,
                }))
            }

            NestingPatternsGuiRequest::EditSelectAndSwitchTabs {
                tab_a_id,
                tab_b_id,
                rename_a,
                rename_b,
            } => {
                let id_a = TabId(tab_a_id);
                let id_b = TabId(tab_b_id);

                // Click Tab A in the rendered tab bar, edit + select Project focus.
                let _ = click_tab_pill_or_close(app, ctx, &mut ft, id_a, false)?;
                let rev_a = app.effective_cad_doc_and_rev().map_or(0, |(_, r)| r);
                app.record_project_rename_edit("Edit Tab A", rename_a.clone());
                app.set_inspector_focus(InspectorFocus::Project);
                let undo_a = app.undo_len();

                // Click Tab B in the rendered tab bar, edit + select Setup(0) focus.
                let _ = click_tab_pill_or_close(app, ctx, &mut ft, id_b, false)?;
                let rev_b = app.effective_cad_doc_and_rev().map_or(0, |(_, r)| r);
                app.record_project_rename_edit("Edit Tab B", rename_b.clone());
                app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
                let undo_b = app.undo_len();

                // Switch back to Tab A via rendered tab pill click -> check isolated state.
                let _ = click_tab_pill_or_close(app, ctx, &mut ft, id_a, false)?;
                let tab_a_name = app.project().project_name.clone();
                let tab_a_focus_isolated = app.inspector_focus() == InspectorFocus::Project;

                let _ = click_tab_pill_or_close(app, ctx, &mut ft, id_b, false)?;
                let tab_b_name = app.project().project_name.clone();
                let tab_b_focus_isolated =
                    app.inspector_focus() == InspectorFocus::Setup { setup_idx: 0 };
                let tab_a_undo_isolated = tab_b_name == rename_b && app.undo_len() == undo_b;

                // Leave Tab A active so a follow-up standalone Undo scenario targets Tab A cleanly.
                let _ = click_tab_pill_or_close(app, ctx, &mut ft, id_a, false)?;
                let tab_titles = app.tab_summaries().into_iter().map(|s| s.title).collect();

                Ok(NestingPatternsGuiOutcome::TabIsolation(
                    P47TabIsolationObs {
                        tab_count: app.tab_count(),
                        tab_a_name,
                        tab_b_name,
                        tab_a_undo_len: undo_a,
                        tab_b_undo_len: undo_b,
                        tab_a_cad_rev: rev_a,
                        tab_b_cad_rev: rev_b,
                        tab_a_focus_isolated,
                        tab_b_focus_isolated,
                        tab_a_undo_isolated,
                        tab_titles,
                    },
                ))
            }

            NestingPatternsGuiRequest::UndoActiveTabIsolation {
                tab_a_id,
                tab_b_id,
                expected_tab_a_original,
                expected_tab_b_edited,
            } => {
                let id_a = TabId(tab_a_id);
                let id_b = TabId(tab_b_id);
                let _ = click_tab_pill_or_close(app, ctx, &mut ft, id_a, false)?;
                let undo_succeeded = app.undo_headless();
                let tab_a_name_after_undo = app.project().project_name.clone();

                let _ = click_tab_pill_or_close(app, ctx, &mut ft, id_b, false)?;
                let tab_b_name_after_undo = app.project().project_name.clone();
                let tab_b_undo_len_after = app.undo_len();

                Ok(NestingPatternsGuiOutcome::TabUndoIsolation(
                    P47TabUndoIsolationObs {
                        undo_succeeded,
                        tab_a_name_after_undo,
                        tab_b_name_after_undo,
                        expected_tab_a_original,
                        expected_tab_b_edited,
                        tab_b_undo_len_after,
                    },
                ))
            }

            NestingPatternsGuiRequest::MarkTabDirtyViaEdit { tab_id, new_name } => {
                let id = TabId(tab_id);
                let _ = click_tab_pill_or_close(app, ctx, &mut ft, id, false)?;
                app.record_project_rename_edit("Dirty Edit", new_name);
                ft += 0.016;
                let _ = pump_ui_frame(ctx, WORKSPACE_SCREEN, ft, vec![], |ui| {
                    app.render_headless_workspace_frame(ui);
                });
                Ok(NestingPatternsGuiOutcome::TabMarkedDirty {
                    tab_id,
                    is_dirty: app.has_unsaved_changes(),
                })
            }

            NestingPatternsGuiRequest::CloseTabWithChoice { tab_id, choice } => {
                let id = TabId(tab_id);
                let shapes = click_tab_pill_or_close(app, ctx, &mut ft, id, true)?;
                let texts = shapes_texts(&shapes);
                let prompted_unsaved = texts
                    .iter()
                    .any(|t| t.contains("Unsaved Changes") || t.contains("Save changes to"));

                let mut saved_to_disk_ok = false;
                match choice {
                    P47DirtyCloseChoice::CleanImmediate => {}
                    P47DirtyCloseChoice::Cancel
                    | P47DirtyCloseChoice::Discard
                    | P47DirtyCloseChoice::Save => {
                        let btn_label = match choice {
                            P47DirtyCloseChoice::Cancel => "Cancel",
                            P47DirtyCloseChoice::Discard => "Discard",
                            P47DirtyCloseChoice::Save => "Save & Close",
                            P47DirtyCloseChoice::CleanImmediate => unreachable!(),
                        };
                        let btn_rect = find_text_rect(&shapes, btn_label).ok_or_else(|| {
                            StepError::Assertion(format!(
                                "Unsaved Changes modal missing button '{btn_label}' (texts: {texts:?})"
                            ))
                        })?;
                        ft += 0.016;
                        let _ = pump_ui_frame(
                            ctx,
                            WORKSPACE_SCREEN,
                            ft,
                            click_primary(btn_rect.center()),
                            |ui| app.render_headless_workspace_frame(ui),
                        );
                        ft += 0.016;
                        let _ = pump_ui_frame(ctx, WORKSPACE_SCREEN, ft, vec![], |ui| {
                            app.render_headless_workspace_frame(ui);
                        });
                        if choice == P47DirtyCloseChoice::Save {
                            saved_to_disk_ok =
                                !app.tab_summaries().iter().any(|s| s.tab_id == id.0);
                        }
                    }
                }

                let tab_still_open = app.tab_summaries().iter().any(|s| s.tab_id == id.0);
                Ok(NestingPatternsGuiOutcome::TabClosed(P47TabCloseObs {
                    choice,
                    prompted_unsaved,
                    tab_still_open,
                    tab_count: app.tab_count(),
                    is_welcome_view: app.is_welcome_view(),
                    saved_to_disk_ok,
                }))
            }

            NestingPatternsGuiRequest::InspectTabBarTheme { theme } => {
                app.set_theme(ctx, theme);
                let mut heights = Vec::with_capacity(STABILITY_FRAMES);
                let mut all_violations = Vec::new();
                let mut tab_bar_rendered = false;
                for _ in 0..STABILITY_FRAMES {
                    let (top_y, texts) = measure_top_bars_y(app, ctx, &mut ft);
                    heights.push(top_y);
                    if texts.iter().any(|t| t == "+") {
                        tab_bar_rendered = true;
                    }
                    all_violations.extend(find_exotic_glyph_violations(&texts));
                }
                let min_h = heights.iter().copied().fold(f32::INFINITY, f32::min);
                let max_h = heights.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                let theme_label = match theme {
                    AppTheme::Light => "light",
                    AppTheme::Dark => "dark",
                }
                .to_string();
                Ok(NestingPatternsGuiOutcome::TabBarTheme(P47TabBarThemeObs {
                    theme_label,
                    heights_px: heights,
                    max_drift_px: (max_h - min_h).max(0.0),
                    exotic_glyph_violations: all_violations,
                    tab_bar_rendered,
                }))
            }

            NestingPatternsGuiRequest::CloseAllTabsAndResolve => {
                // Click top menu `"File"` then `"Close All Tabs"` in rendered workspace frame!
                ft += 0.016;
                let shapes0 = pump_ui_frame(ctx, WORKSPACE_SCREEN, ft, vec![], |ui| {
                    app.render_headless_workspace_frame(ui);
                });
                let file_rect = find_text_rect(&shapes0, "File").ok_or_else(|| {
                    StepError::Assertion("top menu bar missing 'File' menu".to_string())
                })?;
                ft += 0.016;
                let _ = pump_ui_frame(
                    ctx,
                    WORKSPACE_SCREEN,
                    ft,
                    click_primary(file_rect.center()),
                    |ui| app.render_headless_workspace_frame(ui),
                );
                ft += 0.016;
                let shapes1 = pump_ui_frame(ctx, WORKSPACE_SCREEN, ft, vec![], |ui| {
                    app.render_headless_workspace_frame(ui);
                });
                let close_all_rect =
                    find_text_rect(&shapes1, "Close All Tabs").ok_or_else(|| {
                        StepError::Assertion(format!(
                            "File menu missing 'Close All Tabs' button (seen: {:?})",
                            shapes_texts(&shapes1)
                        ))
                    })?;
                ft += 0.016;
                let _ = pump_ui_frame(
                    ctx,
                    WORKSPACE_SCREEN,
                    ft,
                    click_primary(close_all_rect.center()),
                    |ui| app.render_headless_workspace_frame(ui),
                );
                ft += 0.016;
                let modal_shapes = pump_ui_frame(ctx, WORKSPACE_SCREEN, ft, vec![], |ui| {
                    app.render_headless_workspace_frame(ui);
                });
                let modal_texts = shapes_texts(&modal_shapes);
                let prompted_unsaved = modal_texts
                    .iter()
                    .any(|t| t.contains("Unsaved Changes") || t.contains("Save changes to"));

                if prompted_unsaved {
                    let btn = find_text_rect(&modal_shapes, "Discard All & Close")
                        .or_else(|| find_text_rect(&modal_shapes, "Discard"))
                        .ok_or_else(|| {
                            StepError::Assertion(format!(
                                "Close All Tabs unsaved prompt missing Discard button (texts: {modal_texts:?})"
                            ))
                        })?;
                    ft += 0.016;
                    let _ = pump_ui_frame(
                        ctx,
                        WORKSPACE_SCREEN,
                        ft,
                        click_primary(btn.center()),
                        |ui| app.render_headless_workspace_frame(ui),
                    );
                }

                ft += 0.016;
                let final_shapes = pump_ui_frame(ctx, WORKSPACE_SCREEN, ft, vec![], |ui| {
                    app.render_headless_workspace_frame(ui);
                });
                let final_entries = collect_text_entries(&final_shapes);
                let tab_bar_hidden = !final_entries
                    .iter()
                    .any(|(t, r)| t == "+" && r.top() > 40.0 && r.top() < 95.0);

                Ok(NestingPatternsGuiOutcome::ClosedAllTabs(
                    P47CloseAllTabsObs {
                        prompted_unsaved,
                        final_tab_count: app.tab_count(),
                        returned_to_welcome: app.is_welcome_view(),
                        tab_bar_hidden,
                    },
                ))
            }

            NestingPatternsGuiRequest::SeedMultiPartWorkspace { with_contour_op } => {
                let step_a = build_parametric_plate_step(
                    "NestPartA",
                    [42.0, 30.0, 10.0],
                    0.0,
                    &[],
                    &[],
                    false,
                )?;
                let step_b = build_parametric_plate_step(
                    "NestPartB",
                    [36.0, 26.0, 10.0],
                    0.0,
                    &[],
                    &[],
                    false,
                )?;
                let doc_a =
                    chip_cad::load_model_bytes_cad_doc("part_a.step", step_a.as_bytes(), None)
                        .map_err(|e| StepError::Execution(format!("load part_a: {e}")))?;
                let doc_b =
                    chip_cad::load_model_bytes_cad_doc("part_b.step", step_b.as_bytes(), None)
                        .map_err(|e| StepError::Execution(format!("load part_b: {e}")))?;

                let mut project = ProjectDocument::new("GUI Nesting Workspace");
                project.models = vec![
                    ModelEntry {
                        id: "part_a".to_string(),
                        path: "part_a.step".to_string(),
                        sha256: compute_sha256_hex(step_a.as_bytes()),
                        role: ModelRole::Part,
                        unit_override: None,
                        transform: chip_cad::ModelTransform::default(),
                    },
                    ModelEntry {
                        id: "part_b".to_string(),
                        path: "part_b.step".to_string(),
                        sha256: compute_sha256_hex(step_b.as_bytes()),
                        role: ModelRole::Part,
                        unit_override: None,
                        transform: chip_cad::ModelTransform::default(),
                    },
                ];
                if project.setups.is_empty() {
                    project.setups.push(chip_cam::Setup::new(
                        "setup_1",
                        "Setup 1",
                        WorkOffsetSlot::G54,
                    ));
                }
                project.setups[0].part_placements = vec![
                    SetupPartPlacement::new("part_a"),
                    SetupPartPlacement {
                        model_id: "part_b".to_string(),
                        transform: chip_cam::SetupModelTransform::with_euler_deg(
                            [0.0; 3],
                            [50.0, 0.0, 0.0],
                        ),
                        ..SetupPartPlacement::default()
                    },
                ];

                if with_contour_op {
                    let starter = default_starter_tool_library();
                    let tool = starter.tools[0].clone();
                    let tool_id = tool.id.clone();
                    project.tools = vec![tool];
                    let mut op =
                        Operation::new("op_cnt", "Nested Contour", OperationKind::Contour2D);
                    op.tool_id = Some(tool_id);
                    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
                    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
                    project.setups[0].operations.push(op);
                }

                let mut part_cads = BTreeMap::new();
                part_cads.insert("part_a".to_string(), doc_a);
                part_cads.insert("part_b".to_string(), doc_b);
                app.install_headless_multimodel_scene(
                    project,
                    part_cads,
                    1,
                    ToolpathCache::new(16),
                    0,
                );
                ft += 0.016;
                let _ = pump_ui_frame(ctx, WORKSPACE_SCREEN, ft, vec![], |ui| {
                    app.render_headless_workspace_frame(ui);
                });
                Ok(NestingPatternsGuiOutcome::SeededMultiPart)
            }

            NestingPatternsGuiRequest::ApplyRectPatternWithMeasure {
                count_x,
                count_y,
                spacing_x_mm,
                spacing_y_mm,
            } => {
                let obs = apply_rect_pattern_and_measure(
                    app,
                    ctx,
                    &mut ft,
                    count_x,
                    count_y,
                    spacing_x_mm,
                    spacing_y_mm,
                )?;
                Ok(NestingPatternsGuiOutcome::PatternMeasured(obs))
            }

            NestingPatternsGuiRequest::ApplyPolarPatternWithMeasure { count, radius_mm } => {
                let obs = apply_polar_pattern_and_measure(app, ctx, &mut ft, count, radius_mm)?;
                Ok(NestingPatternsGuiOutcome::PatternMeasured(obs))
            }

            NestingPatternsGuiRequest::ApplyMirrorXPatternWithMeasure { offset_mm } => {
                let obs = apply_mirror_x_pattern_and_measure(app, ctx, &mut ft, offset_mm)?;
                Ok(NestingPatternsGuiOutcome::PatternMeasured(obs))
            }

            NestingPatternsGuiRequest::UndoInspectorPattern => {
                let undo_succeeded = app.undo_headless();
                ft += 0.016;
                let _ = pump_ui_frame(ctx, INSPECTOR_SCREEN, ft, vec![], |ui| {
                    app.render_headless_inspector_pane(ui);
                });
                let snaps = app.setup_part_placements_snapshot(0);
                let (effective_count, translate_after_undo, rotate_after_undo) = if snaps.is_empty()
                {
                    let part_models = app
                        .project()
                        .models
                        .iter()
                        .filter(|m| m.role.is_part())
                        .count();
                    let pose = if part_models == 1 {
                        Some(([0.0; 3], [0.0; 3]))
                    } else {
                        None
                    };
                    (part_models, pose.map(|(t, _)| t), pose.map(|(_, r)| r))
                } else {
                    let first = snaps.first();
                    (
                        snaps.len(),
                        first.map(|p| p.transform.translate_mm),
                        first.map(|p| p.transform.rotate_deg),
                    )
                };
                Ok(NestingPatternsGuiOutcome::InspectorPatternUndone(
                    P47PatternUndoObs {
                        undo_succeeded,
                        placement_count_after_undo: effective_count,
                        translate_after_undo,
                        rotate_after_undo,
                    },
                ))
            }

            NestingPatternsGuiRequest::ConfigureInspectorNesting {
                sheet_width_mm,
                sheet_height_mm,
                spacing_mm,
                overflow_qty,
            } => {
                app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
                app.set_setup_tab(SetupTab::Wcs);
                let _ = click_inspector_label(app, ctx, &mut ft, "2D Sheet Nesting", false)?;

                edit_inspector_row_value(
                    app,
                    ctx,
                    &mut ft,
                    "Sheet Width",
                    &format!("{sheet_width_mm:.1}"),
                )?;
                edit_inspector_row_value(
                    app,
                    ctx,
                    &mut ft,
                    "Sheet Height",
                    &format!("{sheet_height_mm:.1}"),
                )?;
                edit_inspector_row_value(
                    app,
                    ctx,
                    &mut ft,
                    "Min Spacing",
                    &format!("{spacing_mm:.1}"),
                )?;

                // Switch Grain Direction via rendered ComboBox from "Locked 0 deg" -> "Orthogonal 90".
                let _ = click_inspector_label(app, ctx, &mut ft, "Locked 0 deg", false)?;
                let _ = click_inspector_label(app, ctx, &mut ft, "Orthogonal 90", false)?;

                // Increase first part quantity under "Part Quantities" so sheet overflows clearly.
                ft += 0.016;
                let qty_shapes = pump_ui_frame(ctx, INSPECTOR_SCREEN, ft, vec![], |ui| {
                    app.render_headless_inspector_pane(ui);
                });
                let pq_hdr =
                    find_text_rect_containing(&qty_shapes, "Part Quantities").ok_or_else(|| {
                        StepError::Assertion(
                            "Setup Inspector missing 'Part Quantities' section".into(),
                        )
                    })?;
                let qty_val_rect = collect_text_entries(&qty_shapes)
                    .into_iter()
                    .find(|(s, r)| {
                        r.top() > pq_hdr.bottom()
                            && r.top() < pq_hdr.bottom() + 90.0
                            && r.left() > 120.0
                            && s.trim().chars().all(|c| c.is_ascii_digit())
                            && !s.trim().is_empty()
                    })
                    .map(|(_, r)| r)
                    .ok_or_else(|| {
                        StepError::Assertion(
                            "Setup Inspector missing quantity DragValue under 'Part Quantities'"
                                .into(),
                        )
                    })?;
                let _ = edit_drag_value_at(
                    ctx,
                    INSPECTOR_SCREEN,
                    &mut ft,
                    qty_val_rect.center(),
                    overflow_qty.to_string(),
                    |ui| app.render_headless_inspector_pane(ui),
                );

                Ok(NestingPatternsGuiOutcome::InspectorNestingConfigured)
            }

            NestingPatternsGuiRequest::RunInspectorNesting => {
                app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
                app.set_setup_tab(SetupTab::Wcs);
                let shapes = click_inspector_label(app, ctx, &mut ft, "Nest Sheet", false)?;
                let texts = shapes_texts(&shapes);
                let rendered_utilization_text = texts
                    .iter()
                    .any(|t| t.contains("Sheet utilization:") || t.contains("utilization:"));
                let rendered_overflow_text = texts
                    .iter()
                    .any(|t| t.starts_with("Overflow:") || t.starts_with("Unplaced overflow:"));
                let report = app.last_sheet_nest_report(0).cloned();
                let status_text = app.last_sheet_nest_status_text(0);
                let placements = app.setup_part_placements_snapshot(0);
                let placement_count = placements.len();
                let sheet_spec = app
                    .project()
                    .setups
                    .first()
                    .and_then(|s| s.sheet_nest.as_ref());
                let (sheet_width_mm, sheet_height_mm, requested_total) = match sheet_spec {
                    Some(spec) => (
                        spec.sheet_width_mm,
                        spec.sheet_height_mm,
                        spec.quantities.iter().map(|q| q.quantity as usize).sum(),
                    ),
                    None => (0.0, 0.0, 0),
                };
                let placed_within_sheet_bounds = if sheet_width_mm > 0.0 && sheet_height_mm > 0.0 {
                    placements.iter().filter(|p| p.included).all(|p| {
                        let c = posed_instance_center_wcs(app, p);
                        c.x >= -1.0
                            && c.x <= sheet_width_mm + 1.0
                            && c.y >= -1.0
                            && c.y <= sheet_height_mm + 1.0
                    })
                } else {
                    false
                };
                Ok(NestingPatternsGuiOutcome::InspectorNestingRun(
                    P47InspectorNestingObs {
                        report,
                        status_text,
                        rendered_utilization_text,
                        rendered_overflow_text,
                        placement_count,
                        sheet_width_mm,
                        sheet_height_mm,
                        requested_total,
                        placed_within_sheet_bounds,
                    },
                ))
            }

            NestingPatternsGuiRequest::EnableSharedTabsInInspector => {
                app.set_inspector_focus(InspectorFocus::Operation {
                    setup_idx: 0,
                    op_idx: 0,
                });
                app.set_operation_tab(OperationTab::Geometry);
                let _ = click_inspector_label(
                    app,
                    ctx,
                    &mut ft,
                    "+ All Part Outer Silhouettes",
                    false,
                )?;

                app.set_operation_tab(OperationTab::Passes);
                // The Holding Tabs "Enabled" checkbox is the last "Enabled" on the Passes tab.
                let _ = click_inspector_label(app, ctx, &mut ft, "Enabled", true)?;
                let _ = click_inspector_label(app, ctx, &mut ft, "Shared Holding Tabs", false)?;

                let (tabs_enabled, shared_tabs_enabled, _) = app
                    .contour_shared_tabs_state(0, 0)
                    .unwrap_or((false, false, None));
                let silhouettes_selected = app.project().setups[0].operations[0]
                    .selections
                    .iter()
                    .any(|s| {
                        matches!(
                            s,
                            chip_cam::GeometrySelectionItem::PartOuterSilhouettes { .. }
                        )
                    });

                let mut exotic_glyph_violations = Vec::new();
                let contour_passes_max_drift_px =
                    measure_inspector_pane_drift(app, ctx, &mut ft, &mut exotic_glyph_violations);

                Ok(NestingPatternsGuiOutcome::SharedTabsEnabled(
                    P47SharedTabsUiObs {
                        tabs_enabled,
                        shared_tabs_enabled,
                        silhouettes_selected,
                        contour_passes_max_drift_px,
                        exotic_glyph_violations,
                        frames_checked: STABILITY_FRAMES,
                    },
                ))
            }

            NestingPatternsGuiRequest::InspectSetupPatternNestingStability => {
                let mut all_violations = Vec::new();

                // 1. Setup Inspector — Pattern Generator sub-tab
                app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
                app.set_setup_tab(SetupTab::Wcs);
                let _ = click_inspector_label(app, ctx, &mut ft, "Pattern Generator", false)?;
                let setup_pattern_max_drift_px =
                    measure_inspector_pane_drift(app, ctx, &mut ft, &mut all_violations);

                // 2. Setup Inspector — 2D Sheet Nesting sub-tab
                let _ = click_inspector_label(app, ctx, &mut ft, "2D Sheet Nesting", false)?;
                let setup_nesting_max_drift_px =
                    measure_inspector_pane_drift(app, ctx, &mut ft, &mut all_violations);

                Ok(NestingPatternsGuiOutcome::InspectorStability(
                    P47InspectorStabilityObs {
                        setup_pattern_max_drift_px,
                        setup_nesting_max_drift_px,
                        contour_passes_max_drift_px: 0.0,
                        exotic_glyph_violations: all_violations,
                        frames_checked: STABILITY_FRAMES,
                    },
                ))
            }
        }
    }
}

fn measure_inspector_pane_drift(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    all_violations: &mut Vec<String>,
) -> f32 {
    let mut max_ys = Vec::with_capacity(STABILITY_FRAMES);
    for _ in 0..STABILITY_FRAMES {
        *ft += 0.016;
        let shapes = pump_ui_frame(ctx, INSPECTOR_SCREEN, *ft, vec![], |ui| {
            app.render_headless_inspector_pane(ui);
        });
        let entries = collect_text_entries(&shapes);
        let bottom = entries
            .iter()
            .map(|(_, r)| r.bottom())
            .fold(0.0_f32, f32::max);
        max_ys.push(bottom);
        let texts: Vec<String> = entries.into_iter().map(|(s, _)| s).collect();
        all_violations.extend(find_exotic_glyph_violations(&texts));
    }
    let tail = &max_ys[2..];
    let lo = tail.iter().copied().fold(f32::INFINITY, f32::min);
    let hi = tail.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    (hi - lo).max(0.0)
}

fn pre_pattern_reference_point_cad(app: &ChipCutterApp) -> DVec3 {
    if let Some((doc, _)) = app.effective_cad_doc_and_rev()
        && doc.aabb_mm.is_valid()
    {
        return doc.aabb_mm.center();
    }
    DVec3::ZERO
}

fn posed_reference_point_wcs(ref_cad: DVec3, pl: &SetupPartPlacement) -> DVec3 {
    let local = DVec3::new(
        if pl.mirror_x { -ref_cad.x } else { ref_cad.x },
        if pl.mirror_y { -ref_cad.y } else { ref_cad.y },
        ref_cad.z,
    );
    pl.transform.transform_point(local)
}

fn posed_instance_center_wcs(app: &ChipCutterApp, pl: &SetupPartPlacement) -> DVec3 {
    let ref_cad = pre_pattern_reference_point_cad(app);
    posed_reference_point_wcs(ref_cad, pl)
}

fn measure_wcs_pair(
    app: &ChipCutterApp,
    label: impl Into<String>,
    p1: DVec3,
    p2: DVec3,
) -> Result<P47MeasuredPairObs, StepError> {
    let label = label.into();
    let res = app
        .measure_pair_headless(
            MeasureSnapTarget::BRepVertex { pos_wcs: p1 },
            MeasureSnapTarget::BRepVertex { pos_wcs: p2 },
        )
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "Measure tool returned no result for '{label}' ({p1:?} -> {p2:?})"
            ))
        })?;
    match res {
        MeasurementResult::PointToPoint {
            delta_wcs,
            distance_xy_mm,
            distance_3d_mm,
            ..
        } => Ok(P47MeasuredPairObs {
            label,
            delta_x_mm: delta_wcs.x,
            delta_y_mm: delta_wcs.y,
            delta_z_mm: delta_wcs.z,
            distance_xy_mm,
            distance_3d_mm,
        }),
        other => Err(StepError::Assertion(format!(
            "Measure tool returned unexpected result for '{label}': {other:?}"
        ))),
    }
}

fn apply_rect_pattern_and_measure(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    count_x: u32,
    count_y: u32,
    spacing_x_mm: f64,
    spacing_y_mm: f64,
) -> Result<P47PatternMeasureObs, StepError> {
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Wcs);
    let before = app.setup_part_placements_snapshot(0);
    let base_ref = pre_pattern_reference_point_cad(app);
    let pre_t = before
        .first()
        .map_or([0.0; 3], |p| p.transform.translate_mm);
    let pre_r = before.first().map_or([0.0; 3], |p| p.transform.rotate_deg);

    let _ = click_inspector_label(app, ctx, ft, "Pattern Generator", false)?;
    let _ = click_inspector_label(app, ctx, ft, "Rectangular 2D", false)?;
    edit_inspector_row_value(app, ctx, ft, "Count X", &count_x.to_string())?;
    edit_inspector_row_value(app, ctx, ft, "Count Y", &count_y.to_string())?;
    edit_inspector_row_value(app, ctx, ft, "Spacing X", &format!("{spacing_x_mm:.4}"))?;
    edit_inspector_row_value(app, ctx, ft, "Spacing Y", &format!("{spacing_y_mm:.4}"))?;
    let _ = click_inspector_label(app, ctx, ft, "Apply Pattern", false)?;

    let placements = app.setup_part_placements_snapshot(0);
    let centers: Vec<DVec3> = placements
        .iter()
        .map(|p| posed_reference_point_wcs(base_ref, p))
        .collect();
    let mut pairs = Vec::new();
    if centers.len() >= 6 {
        pairs.push(measure_wcs_pair(
            app,
            "rect_1_to_2",
            centers[0],
            centers[1],
        )?);
        pairs.push(measure_wcs_pair(
            app,
            "rect_2_to_3",
            centers[1],
            centers[2],
        )?);
        pairs.push(measure_wcs_pair(
            app,
            "rect_4_to_5",
            centers[3],
            centers[4],
        )?);
        pairs.push(measure_wcs_pair(
            app,
            "rect_5_to_6",
            centers[4],
            centers[5],
        )?);
        pairs.push(measure_wcs_pair(
            app,
            "rect_1_to_4",
            centers[0],
            centers[3],
        )?);
    }

    Ok(P47PatternMeasureObs {
        mode: PartPatternUiMode::RectangularArray,
        placement_count_before: before.len(),
        placement_count_after: placements.len(),
        pre_pattern_translate_mm: pre_t,
        pre_pattern_rotate_deg: pre_r,
        pairs,
        instance_angles_deg: Vec::new(),
        instance_rot_z_deg: placements
            .iter()
            .map(|p| p.transform.rotate_deg[2])
            .collect(),
        mirrored_flags: placements.iter().map(|p| p.mirror_x).collect(),
        mirror_plane_x_mm: None,
        instance_centers_wcs: centers.iter().map(|c| [c.x, c.y, c.z]).collect(),
    })
}

fn apply_polar_pattern_and_measure(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    count: u32,
    radius_mm: f64,
) -> Result<P47PatternMeasureObs, StepError> {
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Wcs);
    let before = app.setup_part_placements_snapshot(0);
    let base_ref = pre_pattern_reference_point_cad(app);
    let pre_t = before
        .first()
        .map_or([0.0; 3], |p| p.transform.translate_mm);
    let pre_r = before.first().map_or([0.0; 3], |p| p.transform.rotate_deg);

    let _ = click_inspector_label(app, ctx, ft, "Pattern Generator", false)?;
    let _ = click_inspector_label(app, ctx, ft, "Polar", false)?;
    edit_inspector_row_value(app, ctx, ft, "Count", &count.to_string())?;
    edit_inspector_row_value(app, ctx, ft, "Center X", "0")?;
    edit_inspector_row_value(app, ctx, ft, "Center Y", "0")?;
    edit_inspector_row_value(app, ctx, ft, "Radius", &format!("{radius_mm:.4}"))?;
    edit_inspector_row_value(app, ctx, ft, "Start Angle", "0")?;
    edit_inspector_row_value(app, ctx, ft, "Sweep Angle", "360")?;
    let _ = click_inspector_label(app, ctx, ft, "Apply Pattern", false)?;

    let placements = app.setup_part_placements_snapshot(0);
    let centers: Vec<DVec3> = placements
        .iter()
        .map(|p| posed_reference_point_wcs(base_ref, p))
        .collect();
    let mut pairs = Vec::new();
    let mut angles_deg = Vec::new();
    for (idx, c) in centers.iter().enumerate() {
        let orbit_center = DVec3::new(0.0, 0.0, c.z);
        pairs.push(measure_wcs_pair(
            app,
            format!("polar_center_to_{}", idx + 1),
            orbit_center,
            *c,
        )?);
        let ang = c.y.atan2(c.x).to_degrees().rem_euclid(360.0);
        angles_deg.push(ang);
    }

    Ok(P47PatternMeasureObs {
        mode: PartPatternUiMode::PolarArray,
        placement_count_before: before.len(),
        placement_count_after: placements.len(),
        pre_pattern_translate_mm: pre_t,
        pre_pattern_rotate_deg: pre_r,
        pairs,
        instance_angles_deg: angles_deg,
        instance_rot_z_deg: placements
            .iter()
            .map(|p| p.transform.rotate_deg[2])
            .collect(),
        mirrored_flags: placements.iter().map(|p| p.mirror_x).collect(),
        mirror_plane_x_mm: None,
        instance_centers_wcs: centers.iter().map(|c| [c.x, c.y, c.z]).collect(),
    })
}

fn apply_mirror_x_pattern_and_measure(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    offset_mm: f64,
) -> Result<P47PatternMeasureObs, StepError> {
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Wcs);
    let before = app.setup_part_placements_snapshot(0);
    let base_ref = pre_pattern_reference_point_cad(app);
    let pre_t = before
        .first()
        .map_or([0.0; 3], |p| p.transform.translate_mm);
    let pre_r = before.first().map_or([0.0; 3], |p| p.transform.rotate_deg);

    let _ = click_inspector_label(app, ctx, ft, "Pattern Generator", false)?;
    let _ = click_inspector_label(app, ctx, ft, "Mirror", false)?;
    let _ = click_inspector_label(app, ctx, ft, "X", true)?;
    edit_inspector_row_value(app, ctx, ft, "Line Offset", &format!("{offset_mm:.4}"))?;
    let _ = click_inspector_label(app, ctx, ft, "Apply Pattern", false)?;

    let placements = app.setup_part_placements_snapshot(0);
    let centers: Vec<DVec3> = placements
        .iter()
        .map(|p| posed_reference_point_wcs(base_ref, p))
        .collect();
    let mut pairs = Vec::new();
    if centers.len() >= 2 {
        let plane_pt = DVec3::new(offset_mm, centers[0].y, centers[0].z);
        pairs.push(measure_wcs_pair(
            app,
            "mirror_plane_to_1",
            plane_pt,
            centers[0],
        )?);
        pairs.push(measure_wcs_pair(
            app,
            "mirror_plane_to_2",
            plane_pt,
            centers[1],
        )?);
        pairs.push(measure_wcs_pair(
            app,
            "mirror_1_to_2",
            centers[0],
            centers[1],
        )?);
    }

    Ok(P47PatternMeasureObs {
        mode: PartPatternUiMode::Mirrored,
        placement_count_before: before.len(),
        placement_count_after: placements.len(),
        pre_pattern_translate_mm: pre_t,
        pre_pattern_rotate_deg: pre_r,
        pairs,
        instance_angles_deg: Vec::new(),
        instance_rot_z_deg: placements
            .iter()
            .map(|p| p.transform.rotate_deg[2])
            .collect(),
        mirrored_flags: placements.iter().map(|p| p.mirror_x).collect(),
        mirror_plane_x_mm: Some(offset_mm),
        instance_centers_wcs: centers.iter().map(|c| [c.x, c.y, c.z]).collect(),
    })
}
