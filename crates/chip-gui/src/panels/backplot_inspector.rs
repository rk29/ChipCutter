//! Ergonomic `DisplayUnit`-aware External G-Code Backplot Configuration Inspector (`p64-m3`).
//!
//! Features:
//! - Sticky top action bar with `Re-Verify`, `Reload from Disk`, `Export JSON`, `Close`, opt-in
//!   debounced `Auto Re-Verify` toggle, and amber `"Config changed — Re-Verify"` stale indicator
//! - Collapsible `ThemeTokens` `section_card`s: `Program Summary`, `Tool Table`, `Raw Stock`
//!   (`Auto-Fit` / `Box (Min/Max)` / `Box (Centered)` / `Cylinder`), `Target CAD`,
//!   `Parser & Units` (`Units Fallback` / `Arc IJK Mode` / `Block Delete`), and
//!   `Machine & Verification` (`Machine` / `Engine` / `Resolution` / `Compute Backend`
//!   `Auto`/`CPU`/`GPU` / tolerances)
//! - Zero hardcoded `.suffix(" mm")` calls: all lengths use [`crate::widgets::numeric::drag_length_mm`]
//!   and format cleanly in both Millimeter and Inch display units.

use std::path::PathBuf;

use chip_cam::{ResolvedStockGeometry, StockAxis};
use chip_gcode::{ArcCenterInputMode, UnitsFallback};
use chip_machines::MachineDefinition;
use chip_math::{DVec3, DisplayUnit};
use chip_project::{BackplotStockSpec, BackplotToolBinding, BackplotToolSource};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution};
use chip_tools::{CutterGeometry, ToolLibrary};

use crate::{
    app::backplot::BackplotSessionState,
    panels::simulation::SimStockDisplayMode,
    theme::ThemeTokens,
    widgets::{
        BadgeTone, BannerKind, badge_pill, drag_angle_deg, drag_length_mm, inline_banner,
        primary_button, section_card, truncate_ellipsis,
    },
};

/// Canonical stale-configuration banner text rendered in the sticky inspector header whenever
/// backplot parameters diverge from `last_report`.
pub const BACKPLOT_STALE_CONFIG_BANNER: &str = "Config changed — Re-Verify";

/// Actions emitted by [`show_backplot_inspector_with_unit`] back to `ChipCutterApp`.
#[derive(Debug, Clone)]
pub enum BackplotInspectorAction {
    ReVerify,
    CancelVerify,
    ReloadFromDisk,
    ExportReportJson,
    LoadTargetCad(PathBuf),
    ClearTargetCad,
    ReturnToProject,
    CloseTab,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuickCutterKind {
    Flat,
    Ball,
    TaperedBall,
    Bull,
    Drill,
    Chamfer,
}

impl QuickCutterKind {
    const ALL: [Self; 6] = [
        Self::Flat,
        Self::Ball,
        Self::TaperedBall,
        Self::Bull,
        Self::Drill,
        Self::Chamfer,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Flat => "Flat",
            Self::Ball => "Ball",
            Self::TaperedBall => "Tapered Ball",
            Self::Bull => "Bull",
            Self::Drill => "Drill",
            Self::Chamfer => "Chamfer",
        }
    }

    fn from_geometry(geom: &CutterGeometry) -> Self {
        match geom {
            CutterGeometry::BallEndmill { .. } => Self::Ball,
            CutterGeometry::TaperedBallEndmill { .. } => Self::TaperedBall,
            CutterGeometry::BullNoseEndmill { .. } => Self::Bull,
            CutterGeometry::TwistDrill { .. } => Self::Drill,
            CutterGeometry::ChamferMill { .. } => Self::Chamfer,
            _ => Self::Flat,
        }
    }
}

/// Renders the Backplot Configuration Inspector in canonical millimeter display units
/// (compatibility wrapper around [`show_backplot_inspector_with_unit`]).
pub fn show_backplot_inspector(
    ui: &mut egui::Ui,
    backplot: &mut BackplotSessionState,
    global_tools: &ToolLibrary,
    machines: &[MachineDefinition],
) -> Option<BackplotInspectorAction> {
    show_backplot_inspector_with_unit(
        ui,
        backplot,
        global_tools,
        machines,
        DisplayUnit::Millimeter,
    )
}

/// Renders the right-hand `DisplayUnit`-aware Backplot Configuration Inspector with a sticky
/// top action bar and collapsible `ThemeTokens` `section_card`s.
pub fn show_backplot_inspector_with_unit(
    ui: &mut egui::Ui,
    backplot: &mut BackplotSessionState,
    global_tools: &ToolLibrary,
    machines: &[MachineDefinition],
    unit: DisplayUnit,
) -> Option<BackplotInspectorAction> {
    let tok = ThemeTokens::from_ui(ui);
    let mut action: Option<BackplotInspectorAction> = None;
    let unit_suffix = unit.suffix();

    // ── Sticky Top Action Header (always pinned above the ScrollArea) ───────────────────────────
    egui::Frame::NONE
        .fill(tok.panel_bg)
        .stroke(egui::Stroke::new(1.0, tok.border))
        .corner_radius(egui::CornerRadius::same(5))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong("G-Code Backplot");
                if backplot.worker_in_flight {
                    badge_pill(ui, "VERIFYING", BadgeTone::Info);
                } else if let Some(passed) = backplot.passed() {
                    if passed {
                        badge_pill(ui, "PASS", BadgeTone::Clean);
                    } else {
                        badge_pill(ui, "FAIL", BadgeTone::Error);
                    }
                }
                let warn_count = backplot.warning_count();
                if warn_count > 0 {
                    badge_pill(ui, &format!("{warn_count} WARN"), BadgeTone::Warn);
                }
            });
            ui.weak(truncate_ellipsis(&backplot.source_label, 42));

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if backplot.worker_in_flight {
                    ui.spinner();
                    if ui.button("Cancel").clicked() {
                        action = Some(BackplotInspectorAction::CancelVerify);
                    }
                } else if primary_button(ui, "Re-Verify").clicked() {
                    action = Some(BackplotInspectorAction::ReVerify);
                }
                if ui
                    .add_enabled(
                        backplot.file_path.is_some(),
                        egui::Button::new("Reload from Disk"),
                    )
                    .on_hover_text("Re-read external G-code file from disk while keeping settings")
                    .clicked()
                {
                    action = Some(BackplotInspectorAction::ReloadFromDisk);
                }
                if ui
                    .add_enabled(
                        backplot.last_report.is_some(),
                        egui::Button::new("Export JSON..."),
                    )
                    .on_hover_text("Export structured VerifyGcodeReportJson to disk")
                    .clicked()
                {
                    action = Some(BackplotInspectorAction::ExportReportJson);
                }
                if ui
                    .button("Close")
                    .on_hover_text("Close this dedicated Backplot tab (Ctrl+W)")
                    .clicked()
                {
                    action = Some(BackplotInspectorAction::CloseTab);
                }
            });

            ui.add_space(3.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .checkbox(&mut backplot.auto_reverify, "Auto Re-Verify")
                    .on_hover_text(
                        "Automatically trigger debounced (~350 ms) re-verification after config edits",
                    )
                    .changed()
                    && backplot.auto_reverify
                    && backplot.is_config_dirty()
                {
                    backplot.auto_reverify_deadline = Some(
                        std::time::Instant::now() + crate::app::backplot::BACKPLOT_AUTO_REVERIFY_DEBOUNCE,
                    );
                }
            });

            if backplot.is_config_dirty() {
                ui.add_space(4.0);
                inline_banner(ui, BannerKind::Warn, BACKPLOT_STALE_CONFIG_BANNER);
            }

            if let Some(err) = &backplot.last_error {
                ui.add_space(4.0);
                ui.colored_label(tok.error_fg, format!("[!] {err}"));
            }
        });

    ui.add_space(6.0);

    // ── Scrollable Collapsible Section Cards ────────────────────────────────────────────────────
    egui::ScrollArea::vertical()
        .id_salt("backplot_inspector_scroll")
        .show(ui, |ui| {
            // 1. Program Summary
            section_card(ui, "bp_card_summary", "Program Summary", true, |ui| {
                if let Some(rep) = &backplot.last_report {
                    let p = &rep.parsed;
                    egui::Grid::new("bp_summary_grid")
                        .num_columns(2)
                        .spacing([8.0, 3.0])
                        .show(ui, |ui| {
                            ui.label("Dialect / Gen:");
                            ui.label(
                                p.header
                                    .generator
                                    .as_deref()
                                    .map(|s| truncate_ellipsis(s, 28))
                                    .unwrap_or_else(|| "Generic ISO G-Code".to_string()),
                            );
                            ui.end_row();

                            ui.label("Units / WCS:");
                            let u_lbl = match p.initial_units {
                                UnitsFallback::Millimeters => "G21 (mm)",
                                UnitsFallback::Inches => "G20 (in)",
                            };
                            ui.monospace(format!("{u_lbl} | {}", p.active_wcs.short_code()));
                            ui.end_row();

                            ui.label("Rotary Axis:");
                            if let Some(rot) = p.detected_rotary_axis {
                                ui.monospace(format!("{rot}-Axis (4th)"));
                            } else {
                                ui.weak("3-Axis (None)");
                            }
                            ui.end_row();

                            ui.label("Blocks / Segs:");
                            ui.monospace(format!(
                                "{} lines / {} segs",
                                p.total_lines, p.total_segments
                            ));
                            ui.end_row();

                            ui.label("Parse Diags:");
                            ui.monospace(format!(
                                "{} err, {} warn",
                                p.error_count(),
                                p.warning_count()
                            ));
                            ui.end_row();
                        });
                } else {
                    ui.weak("Parsing external G-code program...");
                }
            });

            ui.add_space(6.0);

            // 2. Tool Table
            section_card(ui, "bp_card_tools", "Tool Table", true, |ui| {
                draw_tool_table_card_body(ui, backplot, global_tools, unit, &tok);
            });

            ui.add_space(6.0);

            // 3. Raw Stock (Auto-Fit / Box Min-Max / Box Centered / Cylinder)
            section_card(ui, "bp_card_stock", "Raw Stock", true, |ui| {
                draw_raw_stock_card_body(ui, backplot, unit);
            });

            ui.add_space(6.0);

            // 4. Target CAD (Rule 2 Gouge & Error Heatmap)
            section_card(ui, "bp_card_target_cad", "Target CAD", true, |ui| {
                if let Some(path) = &backplot.target_cad_path {
                    let fname = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("target");
                    ui.monospace(truncate_ellipsis(fname, 34));
                    ui.horizontal_wrapped(|ui| {
                        let mut heatmap_on = backplot.sim_panel.stock_display_mode
                            == SimStockDisplayMode::ErrorHeatmap;
                        if ui.checkbox(&mut heatmap_on, "Error Heatmap").changed() {
                            backplot.sim_panel.stock_display_mode = if heatmap_on {
                                SimStockDisplayMode::ErrorHeatmap
                            } else {
                                SimStockDisplayMode::ByOperation
                            };
                        }
                        if ui.button("Clear Target").clicked() {
                            action = Some(BackplotInspectorAction::ClearTargetCad);
                        }
                    });
                } else {
                    ui.weak("Optional STEP/STL/OBJ/3MF for Rule 2 gouge check.");
                    if ui.button("Load Reference Target CAD...").clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .set_title("Load Reference Target CAD Model")
                            .add_filter("3D CAD / Mesh", &["step", "stp", "stl", "obj", "3mf"])
                            .pick_file()
                    {
                        action = Some(BackplotInspectorAction::LoadTargetCad(path));
                    }
                }
            });

            ui.add_space(6.0);

            // 5. Parser & Units (ParseOptions: Units Fallback / Arc IJK Mode / Block Delete)
            section_card(ui, "bp_card_parser", "Parser & Units", true, |ui| {
                egui::Grid::new("bp_parser_grid")
                    .num_columns(2)
                    .spacing([8.0, 4.0])
                    .show(ui, |ui| {
                        ui.label("Units Fallback:");
                        let uf_lbl = match backplot.parse_options.units_fallback {
                            UnitsFallback::Millimeters => "Millimeters (G21)",
                            UnitsFallback::Inches => "Inches (G20)",
                        };
                        egui::ComboBox::from_id_salt("bp_units_fallback_combo")
                            .width(134.0)
                            .selected_text(uf_lbl)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut backplot.parse_options.units_fallback,
                                    UnitsFallback::Millimeters,
                                    "Millimeters (G21)",
                                );
                                ui.selectable_value(
                                    &mut backplot.parse_options.units_fallback,
                                    UnitsFallback::Inches,
                                    "Inches (G20)",
                                );
                            });
                        ui.end_row();

                        ui.label("Arc IJK Mode:");
                        let ijk_lbl = match backplot.parse_options.arc_ijk_mode {
                            ArcCenterInputMode::Incremental => "Incremental (G91.1)",
                            ArcCenterInputMode::Absolute => "Absolute (G90.1)",
                        };
                        egui::ComboBox::from_id_salt("bp_arc_ijk_combo")
                            .width(134.0)
                            .selected_text(ijk_lbl)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut backplot.parse_options.arc_ijk_mode,
                                    ArcCenterInputMode::Incremental,
                                    "Incremental (G91.1)",
                                );
                                ui.selectable_value(
                                    &mut backplot.parse_options.arc_ijk_mode,
                                    ArcCenterInputMode::Absolute,
                                    "Absolute (G90.1)",
                                );
                            });
                        ui.end_row();

                        ui.label("Block Delete:");
                        ui.checkbox(
                            &mut backplot.parse_options.skip_block_delete,
                            "Skip '/' lines",
                        )
                        .on_hover_text(
                            "When enabled, lines prefixed with '/' are skipped instead of executed",
                        );
                        ui.end_row();
                    });
            });

            ui.add_space(6.0);

            // 6. Machine & Verification (Machine / Engine / Resolution / Compute Backend / Tolerances)
            section_card(
                ui,
                "bp_card_machine_verify",
                "Machine & Verification",
                true,
                |ui| {
                    egui::Grid::new("bp_machine_verify_grid")
                        .num_columns(2)
                        .spacing([8.0, 4.0])
                        .show(ui, |ui| {
                            ui.label("Machine:");
                            let selected_label = backplot
                                .selected_machine_id
                                .as_deref()
                                .and_then(|id| {
                                    machines
                                        .iter()
                                        .find(|m| m.id.eq_ignore_ascii_case(id))
                                        .map(|m| m.name.as_str())
                                })
                                .unwrap_or("None (Unchecked)");
                            egui::ComboBox::from_id_salt("bp_machine_combo")
                                .width(134.0)
                                .selected_text(truncate_ellipsis(selected_label, 20))
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut backplot.selected_machine_id,
                                        None,
                                        "None (Unchecked)",
                                    );
                                    for m in machines {
                                        ui.selectable_value(
                                            &mut backplot.selected_machine_id,
                                            Some(m.id.clone()),
                                            truncate_ellipsis(&m.name, 26),
                                        );
                                    }
                                });
                            ui.end_row();

                            ui.label("Engine:");
                            egui::ComboBox::from_id_salt("bp_engine_combo")
                                .width(134.0)
                                .selected_text(backplot.engine.label())
                                .show_ui(ui, |ui| {
                                    for eng in [SimEngineKind::TriDexel, SimEngineKind::Heightmap] {
                                        ui.selectable_value(&mut backplot.engine, eng, eng.label());
                                    }
                                });
                            ui.end_row();

                            ui.label("Resolution:");
                            egui::ComboBox::from_id_salt("bp_resolution_combo")
                                .width(134.0)
                                .selected_text(backplot.resolution.label())
                                .show_ui(ui, |ui| {
                                    for res in [
                                        SimResolution::Standard,
                                        SimResolution::Fine,
                                        SimResolution::Ultra,
                                    ] {
                                        ui.selectable_value(
                                            &mut backplot.resolution,
                                            res,
                                            res.label(),
                                        );
                                    }
                                });
                            ui.end_row();

                            ui.label("Backend:");
                            ui.horizontal(|ui| {
                                ui.selectable_value(
                                    &mut backplot.backend_choice,
                                    SimComputeBackendChoice::Auto,
                                    "Auto",
                                );
                                ui.selectable_value(
                                    &mut backplot.backend_choice,
                                    SimComputeBackendChoice::Cpu,
                                    "CPU",
                                );
                                ui.selectable_value(
                                    &mut backplot.backend_choice,
                                    SimComputeBackendChoice::Gpu,
                                    "GPU",
                                );
                            });
                            ui.end_row();

                            ui.label(format!("Gouge Tol ({unit_suffix}):"));
                            drag_length_mm(
                                ui,
                                "bp_gouge_tol",
                                &mut backplot.verify_config.gouge_tol_mm,
                                unit,
                                0.005,
                                5.0,
                                0.005,
                                92.0,
                            );
                            ui.end_row();

                            ui.label(format!("Rapid Tol ({unit_suffix}):"));
                            drag_length_mm(
                                ui,
                                "bp_rapid_tol",
                                &mut backplot.verify_config.rapid_crash_tol_mm,
                                unit,
                                0.005,
                                5.0,
                                0.005,
                                92.0,
                            );
                            ui.end_row();
                        });
                },
            );

            ui.add_space(6.0);
        });

    if backplot.observe_config_change() && backplot.auto_reverify {
        ui.ctx()
            .request_repaint_after(crate::app::backplot::BACKPLOT_AUTO_REVERIFY_DEBOUNCE);
    }

    action
}

fn draw_tool_table_card_body(
    ui: &mut egui::Ui,
    backplot: &mut BackplotSessionState,
    global_tools: &ToolLibrary,
    unit: DisplayUnit,
    tok: &ThemeTokens,
) {
    let unit_suffix = unit.suffix();
    let resolved_snapshot: Vec<(u32, chip_tools::Tool, BackplotToolSource, bool)> = backplot
        .last_report
        .as_ref()
        .map(|rep| {
            rep.resolved_tools
                .values()
                .map(|r| (r.tool_number, r.tool.clone(), r.source, r.warning.is_some()))
                .collect()
        })
        .unwrap_or_default();

    if resolved_snapshot.is_empty() {
        ui.weak("No tool slots detected yet.");
        return;
    }

    for (tnum, report_tool, report_source, report_warn) in resolved_snapshot {
        let (cur_tool, source, has_warn) = if let Some(binding) = backplot.tool_overrides.get(&tnum)
        {
            (
                binding.into_tool(tnum),
                BackplotToolSource::ExplicitOverride,
                false,
            )
        } else {
            (report_tool, report_source, report_warn)
        };
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("T{tnum}"));
                let (src_lbl, src_tone) = match source {
                    BackplotToolSource::ExplicitOverride => ("Override", BadgeTone::Info),
                    BackplotToolSource::HeaderComment => ("Header", BadgeTone::Clean),
                    BackplotToolSource::ToolLibrary => ("Library", BadgeTone::Clean),
                    BackplotToolSource::FallbackDefault => ("Fallback", BadgeTone::Warn),
                };
                badge_pill(ui, src_lbl, src_tone);
                if has_warn {
                    badge_pill(ui, "[WARN]", BadgeTone::Warn);
                }
                if backplot.tool_overrides.contains_key(&tnum) && ui.small_button("Reset").clicked()
                {
                    backplot.tool_overrides.remove(&tnum);
                }
            });
            if has_warn {
                ui.colored_label(
                    tok.warn_fg,
                    format!(
                        "Assumed fallback {} flat endmill; assign actual cutter below.",
                        unit.format_length(6.0)
                    ),
                );
            }

            egui::ComboBox::from_id_salt(("bp_tool_lib_pick", tnum))
                .width(172.0)
                .selected_text(truncate_ellipsis(&cur_tool.name, 24))
                .show_ui(ui, |ui| {
                    for lib_tool in &global_tools.tools {
                        let lbl = format!(
                            "T{} {} ({})",
                            lib_tool.tool_number,
                            truncate_ellipsis(&lib_tool.name, 20),
                            unit.format_length(lib_tool.geometry.cutting_diameter_mm())
                        );
                        if ui.selectable_label(false, lbl).clicked() {
                            backplot
                                .tool_overrides
                                .insert(tnum, BackplotToolBinding::Tool(lib_tool.clone()));
                        }
                    }
                });

            let prev_kind = QuickCutterKind::from_geometry(&cur_tool.geometry);
            let mut kind = prev_kind;
            let mut dia = cur_tool.geometry.cutting_diameter_mm();
            let mut flute = cur_tool.geometry.flute_length_mm();
            let mut stickout = cur_tool.stickout_length_mm;
            let mut shank = cur_tool.geometry.shank_diameter_mm();
            let mut tip_dia = match cur_tool.geometry {
                CutterGeometry::ChamferMill {
                    tip_diameter_mm, ..
                }
                | CutterGeometry::TaperedBallEndmill {
                    tip_diameter_mm, ..
                } => tip_diameter_mm,
                _ => 0.0,
            };
            let mut included_angle = match cur_tool.geometry {
                CutterGeometry::ChamferMill {
                    included_angle_deg, ..
                } => included_angle_deg,
                _ => 90.0,
            };
            let mut taper_angle = match cur_tool.geometry {
                CutterGeometry::TaperedBallEndmill {
                    taper_angle_deg, ..
                } => taper_angle_deg,
                _ => 5.0,
            };
            let mut changed = false;

            egui::Grid::new(("bp_tool_fields", tnum))
                .num_columns(2)
                .spacing([6.0, 3.0])
                .show(ui, |ui| {
                    ui.label("Type:");
                    egui::ComboBox::from_id_salt(("bp_tool_kind", tnum))
                        .width(120.0)
                        .selected_text(kind.label())
                        .show_ui(ui, |ui| {
                            for k in QuickCutterKind::ALL {
                                if ui.selectable_value(&mut kind, k, k.label()).changed() {
                                    changed = true;
                                }
                            }
                        });
                    ui.end_row();

                    if kind == QuickCutterKind::TaperedBall {
                        if prev_kind != QuickCutterKind::TaperedBall {
                            shank = shank.max(dia).max(3.175);
                            tip_dia = if dia < shank - 0.1 {
                                dia.max(0.1)
                            } else {
                                (shank / 3.0).clamp(0.5, 2.0)
                            };
                            dia = tip_dia;
                            taper_angle = 5.0;
                        }

                        ui.label(format!("Tip Dia ({unit_suffix}):"));
                        if drag_length_mm(
                            ui,
                            ("bp_tb_tip_dia", tnum),
                            &mut tip_dia,
                            unit,
                            0.05,
                            100.0,
                            0.05,
                            92.0,
                        ) {
                            dia = tip_dia;
                            changed = true;
                        }
                        ui.end_row();

                        ui.label("Taper (deg):");
                        if drag_angle_deg(
                            ui,
                            ("bp_tb_taper", tnum),
                            &mut taper_angle,
                            0.5,
                            44.0,
                            0.25,
                            92.0,
                        ) {
                            changed = true;
                        }
                        ui.end_row();

                        ui.label(format!("Shank ({unit_suffix}):"));
                        if drag_length_mm(
                            ui,
                            ("bp_tb_shank", tnum),
                            &mut shank,
                            unit,
                            0.1,
                            200.0,
                            0.1,
                            92.0,
                        ) {
                            changed = true;
                        }
                        ui.end_row();

                        let upper_d = CutterGeometry::tapered_ball_top_diameter_mm(
                            tip_dia,
                            taper_angle,
                            flute,
                            shank.max(tip_dia),
                        );
                        ui.label(format!("Upper ({unit_suffix}):"));
                        ui.monospace(unit.format_length(upper_d));
                        ui.end_row();
                    } else {
                        ui.label(format!("Dia ({unit_suffix}):"));
                        if drag_length_mm(
                            ui,
                            ("bp_tool_dia", tnum),
                            &mut dia,
                            unit,
                            0.1,
                            200.0,
                            0.1,
                            92.0,
                        ) {
                            changed = true;
                        }
                        ui.end_row();

                        if kind == QuickCutterKind::Chamfer {
                            let max_tip = (dia - 0.01).max(0.0);
                            tip_dia = tip_dia.clamp(0.0, max_tip);
                            ui.label(format!("Tip Dia ({unit_suffix}):"));
                            if drag_length_mm(
                                ui,
                                ("bp_ch_tip_dia", tnum),
                                &mut tip_dia,
                                unit,
                                0.0,
                                max_tip,
                                0.05,
                                92.0,
                            ) {
                                changed = true;
                            }
                            ui.end_row();

                            ui.label("Angle (deg):");
                            if drag_angle_deg(
                                ui,
                                ("bp_ch_angle", tnum),
                                &mut included_angle,
                                5.0,
                                170.0,
                                0.5,
                                92.0,
                            ) {
                                changed = true;
                            }
                            ui.end_row();
                        }
                    }

                    ui.label(format!("Flute ({unit_suffix}):"));
                    if drag_length_mm(
                        ui,
                        ("bp_tool_flute", tnum),
                        &mut flute,
                        unit,
                        0.5,
                        300.0,
                        0.25,
                        92.0,
                    ) {
                        changed = true;
                    }
                    ui.end_row();

                    ui.label(format!("Stickout ({unit_suffix}):"));
                    if drag_length_mm(
                        ui,
                        ("bp_tool_stickout", tnum),
                        &mut stickout,
                        unit,
                        1.0,
                        400.0,
                        0.25,
                        92.0,
                    ) {
                        changed = true;
                    }
                    ui.end_row();
                });

            if changed {
                let binding = build_tool_binding_override(
                    kind,
                    prev_kind,
                    dia,
                    flute,
                    stickout,
                    shank,
                    tip_dia,
                    included_angle,
                    taper_angle,
                );
                backplot.tool_overrides.insert(tnum, binding);
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn build_tool_binding_override(
    kind: QuickCutterKind,
    prev_kind: QuickCutterKind,
    dia: f64,
    flute: f64,
    mut stickout: f64,
    shank: f64,
    tip_dia: f64,
    included_angle: f64,
    taper_angle: f64,
) -> BackplotToolBinding {
    match kind {
        QuickCutterKind::TaperedBall => {
            let eff_tip = tip_dia.max(0.05);
            let eff_taper = taper_angle.clamp(0.5, 44.0);
            let eff_shank = shank.max(eff_tip);
            let (_, z_tan) = CutterGeometry::tapered_ball_tangent_point_mm(eff_tip, eff_taper);
            let eff_flute = flute.max(z_tan + 0.1);
            let eff_stickout = stickout.max(eff_flute);
            BackplotToolBinding::Spec {
                diameter_mm: eff_tip,
                flute_length_mm: Some(eff_flute),
                stickout_length_mm: Some(eff_stickout),
                shank_diameter_mm: Some(eff_shank),
                corner_radius_mm: None,
                is_ball: false,
                is_tapered_ball: true,
                is_drill: false,
                is_chamfer: false,
                tip_diameter_mm: Some(eff_tip),
                included_angle_deg: None,
                taper_angle_deg: Some(eff_taper),
                name: None,
            }
        }
        QuickCutterKind::Chamfer => {
            let eff_tip = tip_dia.clamp(0.0, (dia - 0.01).max(0.0));
            let eff_ang = included_angle.clamp(5.0, 170.0);
            let eff_stickout = stickout.max(flute);
            let eff_shank = if prev_kind == QuickCutterKind::Chamfer {
                shank.max(0.1)
            } else {
                dia
            };
            BackplotToolBinding::Spec {
                diameter_mm: dia,
                flute_length_mm: Some(flute),
                stickout_length_mm: Some(eff_stickout),
                shank_diameter_mm: Some(eff_shank),
                corner_radius_mm: None,
                is_ball: false,
                is_tapered_ball: false,
                is_drill: false,
                is_chamfer: true,
                tip_diameter_mm: Some(eff_tip),
                included_angle_deg: Some(eff_ang),
                taper_angle_deg: None,
                name: None,
            }
        }
        _ => {
            stickout = stickout.max(flute);
            let cr = if kind == QuickCutterKind::Bull {
                Some((0.15 * dia).clamp(0.1, 0.45 * dia))
            } else {
                None
            };
            BackplotToolBinding::Spec {
                diameter_mm: dia,
                flute_length_mm: Some(flute),
                stickout_length_mm: Some(stickout),
                shank_diameter_mm: Some(dia),
                corner_radius_mm: cr,
                is_ball: kind == QuickCutterKind::Ball,
                is_tapered_ball: false,
                is_drill: kind == QuickCutterKind::Drill,
                is_chamfer: false,
                tip_diameter_mm: None,
                included_angle_deg: None,
                taper_angle_deg: None,
                name: None,
            }
        }
    }
}

fn draw_raw_stock_card_body(
    ui: &mut egui::Ui,
    backplot: &mut BackplotSessionState,
    unit: DisplayUnit,
) {
    let unit_suffix = unit.suffix();
    let current_mode_idx = match backplot.stock_spec {
        BackplotStockSpec::AutoFit { .. } => 0,
        BackplotStockSpec::Box { .. } => 1,
        BackplotStockSpec::BoxCentered { .. } => 2,
        BackplotStockSpec::Cylinder { .. } => 3,
    };
    let mut mode_idx = current_mode_idx;
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut mode_idx, 0, "Auto-Fit");
        ui.selectable_value(&mut mode_idx, 1, "Box (Min/Max)");
        ui.selectable_value(&mut mode_idx, 2, "Box (Centered)");
        ui.selectable_value(&mut mode_idx, 3, "Cylinder");
    });
    if mode_idx != current_mode_idx {
        let (default_min, default_max) = backplot
            .last_report
            .as_ref()
            .map(|r| {
                let b = r.resolved_stock.geometry.aabb_wcs();
                (b.min, b.max)
            })
            .unwrap_or((DVec3::new(-50.0, -30.0, -20.0), DVec3::new(50.0, 30.0, 0.0)));
        let default_size = (default_max - default_min).max(DVec3::splat(10.0));
        backplot.stock_spec = match mode_idx {
            0 => BackplotStockSpec::default(),
            1 => BackplotStockSpec::Box {
                min_wcs: default_min,
                max_wcs: default_max,
            },
            2 => BackplotStockSpec::BoxCentered {
                size_mm: default_size,
                z_top_mm: default_max.z,
            },
            _ => BackplotStockSpec::Cylinder {
                axis: StockAxis::X,
                diameter_mm: default_size.y.max(default_size.z).max(20.0),
                length_mm: default_size.x.max(40.0),
                center_wcs: DVec3::ZERO,
            },
        };
    }

    match &mut backplot.stock_spec {
        BackplotStockSpec::AutoFit {
            margin_xy_mm,
            margin_z_top_mm,
            margin_z_bottom_mm,
        } => {
            egui::Grid::new("bp_stock_auto_grid")
                .num_columns(2)
                .spacing([6.0, 3.0])
                .show(ui, |ui| {
                    ui.label(format!("XY Margin ({unit_suffix}):"));
                    drag_length_mm(ui, "bp_auto_xy", margin_xy_mm, unit, 0.0, 100.0, 0.5, 92.0);
                    ui.end_row();
                    ui.label(format!("Z Top Pad ({unit_suffix}):"));
                    drag_length_mm(
                        ui,
                        "bp_auto_ztop",
                        margin_z_top_mm,
                        unit,
                        0.0,
                        50.0,
                        0.5,
                        92.0,
                    );
                    ui.end_row();
                    ui.label(format!("Z Bot Pad ({unit_suffix}):"));
                    drag_length_mm(
                        ui,
                        "bp_auto_zbot",
                        margin_z_bottom_mm,
                        unit,
                        0.0,
                        50.0,
                        0.5,
                        92.0,
                    );
                    ui.end_row();
                });
        }
        BackplotStockSpec::BoxCentered { size_mm, z_top_mm } => {
            egui::Grid::new("bp_stock_box_grid")
                .num_columns(2)
                .spacing([6.0, 3.0])
                .show(ui, |ui| {
                    ui.label(format!("Size X ({unit_suffix}):"));
                    drag_length_mm(
                        ui,
                        "bp_box_sx",
                        &mut size_mm.x,
                        unit,
                        1.0,
                        2000.0,
                        1.0,
                        92.0,
                    );
                    ui.end_row();
                    ui.label(format!("Size Y ({unit_suffix}):"));
                    drag_length_mm(
                        ui,
                        "bp_box_sy",
                        &mut size_mm.y,
                        unit,
                        1.0,
                        2000.0,
                        1.0,
                        92.0,
                    );
                    ui.end_row();
                    ui.label(format!("Size Z ({unit_suffix}):"));
                    drag_length_mm(
                        ui,
                        "bp_box_sz",
                        &mut size_mm.z,
                        unit,
                        1.0,
                        1000.0,
                        0.5,
                        92.0,
                    );
                    ui.end_row();
                    ui.label(format!("WCS Z Top ({unit_suffix}):"));
                    drag_length_mm(ui, "bp_box_ztop", z_top_mm, unit, -500.0, 500.0, 0.5, 92.0);
                    ui.end_row();
                });
        }
        BackplotStockSpec::Box { min_wcs, max_wcs } => {
            egui::Grid::new("bp_stock_bounds_grid")
                .num_columns(2)
                .spacing([6.0, 3.0])
                .show(ui, |ui| {
                    ui.label(format!("X Min/Max ({unit_suffix}):"));
                    ui.horizontal(|ui| {
                        drag_length_mm(
                            ui,
                            "bp_bmin_x",
                            &mut min_wcs.x,
                            unit,
                            -2000.0,
                            2000.0,
                            1.0,
                            62.0,
                        );
                        drag_length_mm(
                            ui,
                            "bp_bmax_x",
                            &mut max_wcs.x,
                            unit,
                            -2000.0,
                            2000.0,
                            1.0,
                            62.0,
                        );
                    });
                    ui.end_row();
                    ui.label(format!("Y Min/Max ({unit_suffix}):"));
                    ui.horizontal(|ui| {
                        drag_length_mm(
                            ui,
                            "bp_bmin_y",
                            &mut min_wcs.y,
                            unit,
                            -2000.0,
                            2000.0,
                            1.0,
                            62.0,
                        );
                        drag_length_mm(
                            ui,
                            "bp_bmax_y",
                            &mut max_wcs.y,
                            unit,
                            -2000.0,
                            2000.0,
                            1.0,
                            62.0,
                        );
                    });
                    ui.end_row();
                    ui.label(format!("Z Min/Max ({unit_suffix}):"));
                    ui.horizontal(|ui| {
                        drag_length_mm(
                            ui,
                            "bp_bmin_z",
                            &mut min_wcs.z,
                            unit,
                            -1000.0,
                            1000.0,
                            0.5,
                            62.0,
                        );
                        drag_length_mm(
                            ui,
                            "bp_bmax_z",
                            &mut max_wcs.z,
                            unit,
                            -1000.0,
                            1000.0,
                            0.5,
                            62.0,
                        );
                    });
                    ui.end_row();
                });
        }
        BackplotStockSpec::Cylinder {
            axis,
            diameter_mm,
            length_mm,
            ..
        } => {
            egui::Grid::new("bp_stock_cyl_grid")
                .num_columns(2)
                .spacing([6.0, 3.0])
                .show(ui, |ui| {
                    ui.label("Axis:");
                    ui.horizontal(|ui| {
                        ui.selectable_value(axis, StockAxis::X, "X");
                        ui.selectable_value(axis, StockAxis::Y, "Y");
                        ui.selectable_value(axis, StockAxis::Z, "Z");
                    });
                    ui.end_row();
                    ui.label(format!("Dia ({unit_suffix}):"));
                    drag_length_mm(ui, "bp_cyl_dia", diameter_mm, unit, 1.0, 1000.0, 0.5, 92.0);
                    ui.end_row();
                    ui.label(format!("Len ({unit_suffix}):"));
                    drag_length_mm(ui, "bp_cyl_len", length_mm, unit, 1.0, 2000.0, 1.0, 92.0);
                    ui.end_row();
                });
        }
    }

    if let Some(rep) = &backplot.last_report {
        let b = rep.resolved_stock.geometry.aabb_wcs();
        let sz = b.max - b.min;
        let shape_lbl = match rep.resolved_stock.geometry {
            ResolvedStockGeometry::Box { .. } => "Box",
            ResolvedStockGeometry::Cylinder { .. } => "Cyl",
        };
        ui.weak(format!(
            "Resolved {shape_lbl}: {} x {} x {}",
            unit.format_length(sz.x),
            unit.format_length(sz.y),
            unit.format_length(sz.z)
        ));
    }
}
