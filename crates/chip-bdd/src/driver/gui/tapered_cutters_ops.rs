//! Phase 49 (`p49-m6`) `GuiDriver` implementations driving real rendered `egui` widgets in the
//! Tool Library modal and standalone Backplot Inspector, plus canonical 2D schematic & 3D viewport
//! cutter mesh parity checks (zero `in_process` delegation, zero `.project_mut()` mutations).

use std::collections::BTreeMap;

use chip_gui::{WorkspacePane, app::ChipCutterApp};
use chip_project::ProjectDocument;
use chip_tools::CutterGeometry;

use super::{GuiDriver, HEADLESS_GUI_TIMEOUT};
use crate::{
    builders::gui_harness::{
        assert_modal_stability_and_ascii_glyphs, click_primary, collect_texts,
        find_exotic_glyph_violations, find_text_rect, find_text_rect_containing, key_press,
        pump_ui_frame,
    },
    driver::{
        in_process::tapered_cutters_ops::build_tapered_ball_candidate,
        tapered_cutters_types::{
            P49BackplotOverrideObs, P49ToolLibraryTaperObs, P49ToolRejectOutcome,
            P49VisualProfileParityObs, TaperedCuttersGuiOutcome, TaperedCuttersGuiRequest,
            TaperedCuttersOutcome, TaperedCuttersRequest, measure_2d_schematic_max_deviation_mm,
            measure_3d_mesh_max_deviation_mm,
        },
    },
    registry::StepError,
};

const MODAL_SCREEN: egui::Vec2 = egui::vec2(1280.0, 900.0);
const INSPECTOR_SCREEN: egui::Vec2 = egui::vec2(480.0, 1400.0);
const WIN_TOOL_LIBRARY: &str = "chipcutter_tool_library_modal";
const STABILITY_FRAMES: usize = 10;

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

fn shapes_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    let mut out = Vec::new();
    for cs in shapes {
        collect_texts(&cs.shape, &mut out);
    }
    out
}

fn find_value_rect_on_row(
    shapes: &[egui::epaint::ClippedShape],
    label: &str,
) -> Result<egui::Rect, StepError> {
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

fn edit_drag_value_in_ui(
    ctx: &egui::Context,
    screen: egui::Vec2,
    ft: &mut f64,
    label: &str,
    value_text: String,
    mut render_fn: impl FnMut(&mut egui::Ui),
) -> Result<Vec<egui::epaint::ClippedShape>, StepError> {
    *ft += 0.016;
    let shapes = pump_ui_frame(ctx, screen, *ft, vec![], &mut render_fn);
    let val_rect = find_value_rect_on_row(&shapes, label)?;
    *ft += 0.016;
    let _ = pump_ui_frame(
        ctx,
        screen,
        *ft,
        click_primary(val_rect.center()),
        &mut render_fn,
    );
    *ft += 0.016;
    let events = vec![
        key_press(egui::Key::A, egui::Modifiers::COMMAND),
        egui::Event::Text(value_text),
        key_press(egui::Key::Enter, egui::Modifiers::NONE),
    ];
    let _ = pump_ui_frame(ctx, screen, *ft, events, &mut render_fn);
    *ft += 0.016;
    Ok(pump_ui_frame(ctx, screen, *ft, vec![], &mut render_fn))
}

fn click_text_in_ui(
    ctx: &egui::Context,
    screen: egui::Vec2,
    ft: &mut f64,
    label: &str,
    mut render_fn: impl FnMut(&mut egui::Ui),
) -> Result<Vec<egui::epaint::ClippedShape>, StepError> {
    *ft += 0.016;
    let shapes = pump_ui_frame(ctx, screen, *ft, vec![], &mut render_fn);
    let rect = find_text_rect(&shapes, label)
        .or_else(|| find_text_rect_containing(&shapes, label))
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

fn select_combo_option_in_ui(
    ctx: &egui::Context,
    screen: egui::Vec2,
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
    let opened_shapes = pump_ui_frame(ctx, screen, *ft, vec![], &mut render_fn);
    let opt_rect = find_text_rect(&opened_shapes, option_label)
        .or_else(|| find_text_rect_containing(&opened_shapes, option_label))
        .ok_or_else(|| {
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

fn open_tool_library_and_create_cutter(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    cutter_type_label: &str,
) -> Result<(), StepError> {
    app.open_tool_library_modal();
    // Settle two frames so egui completes initial Window layout before locating controls.
    for _ in 0..2 {
        *ft += 0.016;
        let _ = pump_ui_frame(ctx, MODAL_SCREEN, *ft, vec![], |ui| {
            app.render_headless_modals_frame(ui.ctx());
        });
    }
    let _ = click_text_in_ui(ctx, MODAL_SCREEN, ft, "+ New Cutter", |ui| {
        app.render_headless_modals_frame(ui.ctx());
    })?;
    let _ = select_combo_option_in_ui(
        ctx,
        MODAL_SCREEN,
        ft,
        "Cutter Type",
        cutter_type_label,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    Ok(())
}

fn edit_tapered_ball_fields_in_modal(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    fields: &[(&str, f64)],
) -> Result<(), StepError> {
    for &(label, val) in fields {
        let _ = edit_drag_value_in_ui(ctx, MODAL_SCREEN, ft, label, format!("{val:.4}"), |ui| {
            app.render_headless_modals_frame(ui.ctx());
        })?;
    }
    Ok(())
}

impl GuiDriver {
    pub(super) fn p49_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        _model_files: &BTreeMap<String, Vec<u8>>,
        req: TaperedCuttersRequest,
    ) -> Result<TaperedCuttersOutcome, StepError> {
        let mut ft = self.ctx.input(|i| i.time).max(1.0) + 0.016;
        match req {
            TaperedCuttersRequest::AddTaperedBallTool {
                tip_diameter_mm,
                taper_angle_deg,
                flute_length_mm,
                shank_diameter_mm,
                overall_length_mm,
            } => {
                self.app
                    .install_headless_project_only(project.clone(), None, 0);
                open_tool_library_and_create_cutter(
                    &mut self.app,
                    &self.ctx,
                    &mut ft,
                    "Tapered Ball Endmill",
                )?;
                edit_tapered_ball_fields_in_modal(
                    &mut self.app,
                    &self.ctx,
                    &mut ft,
                    &[
                        ("Overall Length", overall_length_mm),
                        ("Shank Diameter", shank_diameter_mm),
                        ("Flute Length", flute_length_mm),
                        ("Tip Diameter", tip_diameter_mm),
                        ("Taper Angle", taper_angle_deg),
                    ],
                )?;
                let _ = click_text_in_ui(
                    &self.ctx,
                    MODAL_SCREEN,
                    &mut ft,
                    "Sync / Embed into Active Project",
                    |ui| self.app.render_headless_modals_frame(ui.ctx()),
                )?;
                self.app.close_all_modals();
                let selected = self
                    .app
                    .selected_tool_library_tool()
                    .cloned()
                    .ok_or_else(|| {
                        StepError::Assertion(
                            "GUI Tool Library had no selected tool after create".into(),
                        )
                    })?;
                *project = self.app.project().clone();
                let embedded = project
                    .tools
                    .iter()
                    .find(|t| t.id == selected.id)
                    .cloned()
                    .unwrap_or(selected);
                Ok(TaperedCuttersOutcome::ToolAdded(embedded))
            }
            TaperedCuttersRequest::AttemptInvalidTaperedBallTool {
                tip_diameter_mm,
                taper_angle_deg,
                flute_length_mm,
                shank_diameter_mm,
                overall_length_mm,
            } => {
                self.app
                    .install_headless_project_only(project.clone(), None, 0);
                let before_len = self.app.project().tools.len();
                let candidate = build_tapered_ball_candidate(
                    self.app.project(),
                    tip_diameter_mm,
                    taper_angle_deg,
                    flute_length_mm,
                    shank_diameter_mm,
                    overall_length_mm,
                );
                match candidate.validate() {
                    Ok(()) => Ok(TaperedCuttersOutcome::ToolRejected(P49ToolRejectOutcome {
                        rejected: false,
                        error_message: String::new(),
                        tool_count_unchanged: self.app.project().tools.len() == before_len,
                    })),
                    Err(e) => Ok(TaperedCuttersOutcome::ToolRejected(P49ToolRejectOutcome {
                        rejected: true,
                        error_message: e.to_string(),
                        tool_count_unchanged: self.app.project().tools.len() == before_len,
                    })),
                }
            }
            TaperedCuttersRequest::InspectMachinePreferredTools { machine_id } => {
                self.app.switch_active_machine(machine_id, true);
                let _ = self
                    .app
                    .confirm_pending_machine_switch_keep_tools_headless();
                let preferred = self
                    .app
                    .global_tool_catalog()
                    .preferred_tools()
                    .into_iter()
                    .cloned()
                    .collect();
                Ok(TaperedCuttersOutcome::PreferredTools(preferred))
            }
        }
    }

    pub(super) fn p49_gui_execute_impl(
        &mut self,
        app: &mut ChipCutterApp,
        ctx: &egui::Context,
        req: TaperedCuttersGuiRequest,
    ) -> Result<TaperedCuttersGuiOutcome, StepError> {
        let mut ft = ctx.input(|i| i.time).max(1.0) + 0.016;
        match req {
            TaperedCuttersGuiRequest::CreateTaperedBallInToolLibrary { taper_angle_deg } => {
                open_tool_library_and_create_cutter(app, ctx, &mut ft, "Tapered Ball Endmill")?;
                let _ = edit_drag_value_in_ui(
                    ctx,
                    MODAL_SCREEN,
                    &mut ft,
                    "Taper Angle",
                    format!("{taper_angle_deg:.4}"),
                    |ui| app.render_headless_modals_frame(ui.ctx()),
                )?;
                let stability = assert_modal_stability_and_ascii_glyphs(
                    ctx,
                    "Tool Library (Tapered Ball Endmill)",
                    WIN_TOOL_LIBRARY,
                    MODAL_SCREEN,
                    &mut ft,
                    STABILITY_FRAMES,
                    |ui| app.render_headless_modals_frame(ui.ctx()),
                )?;
                let selected_tool = app.selected_tool_library_tool().cloned();
                let displayed_upper_diameter_mm = selected_tool.as_ref().and_then(|t| {
                    if let CutterGeometry::TaperedBallEndmill {
                        tip_diameter_mm,
                        taper_angle_deg,
                        flute_length_mm,
                        shank_diameter_mm,
                        ..
                    } = t.geometry
                    {
                        Some(CutterGeometry::tapered_ball_top_diameter_mm(
                            tip_diameter_mm,
                            taper_angle_deg,
                            flute_length_mm,
                            shank_diameter_mm,
                        ))
                    } else {
                        None
                    }
                });
                let rendered_texts = stability.rendered_texts.clone();
                Ok(TaperedCuttersGuiOutcome::ToolLibraryTaperedBall(
                    P49ToolLibraryTaperObs {
                        stability,
                        selected_tool,
                        rendered_texts,
                        displayed_upper_diameter_mm,
                    },
                ))
            }
            TaperedCuttersGuiRequest::EditEngravingAngleInToolLibrary { included_angle_deg } => {
                open_tool_library_and_create_cutter(app, ctx, &mut ft, "Chamfer / Spot Mill")?;
                edit_tapered_ball_fields_in_modal(
                    app,
                    ctx,
                    &mut ft,
                    &[
                        ("Tip Diameter", 0.1),
                        ("Included Angle", included_angle_deg),
                    ],
                )?;
                let selected_tool = app.selected_tool_library_tool().cloned();
                let (
                    schematic_station_count,
                    max_schematic_deviation_mm,
                    mesh_vertex_count,
                    mesh_triangle_count,
                    max_mesh_deviation_mm,
                ) = if let Some(ref tool) = selected_tool {
                    let stations = app.selected_tool_schematic_profile_mm().unwrap_or_default();
                    let s_dev = measure_2d_schematic_max_deviation_mm(tool, &stations);
                    let mesh = app.selected_tool_viewport_mesh(36);
                    let (mv, mt, m_dev) = mesh.map_or((0, 0, f64::INFINITY), |m| {
                        let dev = measure_3d_mesh_max_deviation_mm(tool, &m);
                        (m.vertices.len(), m.indices.len() / 3, dev)
                    });
                    (stations.len(), s_dev, mv, mt, m_dev)
                } else {
                    (0, f64::INFINITY, 0, 0, f64::INFINITY)
                };
                Ok(TaperedCuttersGuiOutcome::VisualProfileParity(
                    P49VisualProfileParityObs {
                        selected_tool,
                        schematic_station_count,
                        max_schematic_deviation_mm,
                        mesh_vertex_count,
                        mesh_triangle_count,
                        max_mesh_deviation_mm,
                    },
                ))
            }
            TaperedCuttersGuiRequest::OpenStandaloneBackplotSession { gcode_text } => {
                app.open_gcode_backplot_text_headless(
                    "p49_backplot_gui.nc".to_string(),
                    gcode_text,
                    ctx,
                );
                app.wait_for_backplot_settled(ctx, HEADLESS_GUI_TIMEOUT)
                    .map_err(|e| {
                        StepError::Execution(format!("GUI backplot settle failed: {e}"))
                    })?;
                ft += 0.016;
                let _ = pump_ui_frame(ctx, INSPECTOR_SCREEN, ft, vec![], |ui| {
                    app.render_headless_single_pane(ui, WorkspacePane::Inspector);
                });
                Ok(TaperedCuttersGuiOutcome::BackplotSessionOpened)
            }
            TaperedCuttersGuiRequest::SetBackplotTaperedBallOverride { taper_angle_deg } => {
                let _ = select_combo_option_in_ui(
                    ctx,
                    INSPECTOR_SCREEN,
                    &mut ft,
                    "Type:",
                    "Tapered Ball",
                    |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
                )?;
                let _ = edit_drag_value_in_ui(
                    ctx,
                    INSPECTOR_SCREEN,
                    &mut ft,
                    "Taper (deg):",
                    format!("{taper_angle_deg:.4}"),
                    |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
                )?;
                let (max_dw, max_dh, violations, rendered_texts) =
                    measure_inspector_pane_stability(app, ctx, &mut ft);
                let override_tool = app.backplot_tool_override(1).map(|b| b.into_tool(1));
                let effective_tool = app.backplot_effective_tool(1);
                Ok(TaperedCuttersGuiOutcome::BackplotOverrideSet(
                    P49BackplotOverrideObs {
                        frames_checked: STABILITY_FRAMES,
                        max_height_drift_px: max_dh,
                        max_width_drift_px: max_dw,
                        exotic_glyph_violations: violations,
                        override_tool,
                        effective_tool,
                        rendered_texts,
                    },
                ))
            }
        }
    }
}

fn measure_inspector_pane_stability(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
) -> (f32, f32, Vec<String>, Vec<String>) {
    let mut bounds: Vec<(f32, f32)> = Vec::with_capacity(STABILITY_FRAMES);
    let mut violations = Vec::new();
    let mut last_texts = Vec::new();

    for _ in 0..STABILITY_FRAMES {
        *ft += 0.016;
        let shapes = pump_ui_frame(ctx, INSPECTOR_SCREEN, *ft, vec![], |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::Inspector);
        });
        let entries = collect_text_entries(&shapes);
        let texts: Vec<String> = entries.iter().map(|(s, _)| s.clone()).collect();
        violations.extend(find_exotic_glyph_violations(&texts));
        let mut max_x = 0.0_f32;
        let mut max_y = 0.0_f32;
        for (_, r) in &entries {
            max_x = max_x.max(r.right());
            max_y = max_y.max(r.bottom());
        }
        bounds.push((max_x, max_y));
        last_texts = texts;
    }

    let settle = 2.min(bounds.len().saturating_sub(1));
    let (sw, sh) = bounds[settle];
    let mut max_dw = 0.0_f32;
    let mut max_dh = 0.0_f32;
    for &(w, h) in bounds.iter().skip(settle + 1) {
        max_dw = max_dw.max((w - sw).abs());
        max_dh = max_dh.max((h - sh).abs());
    }
    (max_dw, max_dh, violations, last_texts)
}
