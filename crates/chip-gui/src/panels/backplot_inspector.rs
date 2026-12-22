//! Standalone External G-Code Backplot Configuration Inspector (`p42-m5`).
//!
//! Displays detected dialect/units/WCS/rotary summary, editable per-`T#` Tool Table
//! (with library picker & fallback warning badge), Stock Configuration (Auto-Fit / Box /
//! Cylinder), optional Reference Target CAD loader, Machine selector, verification
//! tolerances, and `Re-Verify` action. Uses strictly ASCII/vector icons (zero exotic Unicode).

use std::path::PathBuf;

use chip_cam::{ResolvedStockGeometry, StockAxis};
use chip_gcode::UnitsFallback;
use chip_machines::MachineDefinition;
use chip_math::DVec3;
use chip_project::{BackplotStockSpec, BackplotToolBinding, BackplotToolSource};
use chip_sim::{SimEngineKind, SimResolution};
use chip_tools::{CutterGeometry, ToolLibrary};

use crate::{
    app::backplot::BackplotSessionState,
    panels::simulation::SimStockDisplayMode,
    theme::ThemeTokens,
    widgets::{BadgeTone, badge_pill, primary_button, truncate_ellipsis},
};

/// Actions emitted by [`show_backplot_inspector`] back to `ChipCutterApp`.
#[derive(Debug, Clone)]
pub enum BackplotInspectorAction {
    ReVerify,
    CancelVerify,
    LoadTargetCad(PathBuf),
    ClearTargetCad,
    ReturnToProject,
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

/// Renders a compact inspector section divider heading (ASCII-only).
fn section_heading(ui: &mut egui::Ui, title: &str) {
    ui.add_space(6.0);
    ui.separator();
    ui.strong(title);
    ui.add_space(2.0);
}

/// Renders the right-hand Backplot Configuration Inspector inside `WorkspacePane::Inspector`
/// when `WorkspaceMode::GCodeBackplot` is active.
pub fn show_backplot_inspector(
    ui: &mut egui::Ui,
    backplot: &mut BackplotSessionState,
    global_tools: &ToolLibrary,
    machines: &[MachineDefinition],
) -> Option<BackplotInspectorAction> {
    let tok = ThemeTokens::from_ui(ui);
    let mut action: Option<BackplotInspectorAction> = None;

    egui::ScrollArea::vertical()
        .id_salt("backplot_inspector_scroll")
        .show(ui, |ui| {
            // Header + primary actions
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
                if ui.button("Return to Project").clicked() {
                    action = Some(BackplotInspectorAction::ReturnToProject);
                }
            });

            if let Some(err) = &backplot.last_error {
                ui.add_space(4.0);
                ui.colored_label(tok.error_fg, format!("[!] {err}"));
            }

            // 1. Detected Program Summary
            section_heading(ui, "Program Summary");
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

            // 2. Simulation Engine & Resolution
            section_heading(ui, "Verification Engine");
            egui::Grid::new("bp_engine_grid")
                .num_columns(2)
                .spacing([8.0, 4.0])
                .show(ui, |ui| {
                    ui.label("Engine:");
                    egui::ComboBox::from_id_salt("bp_engine_combo")
                        .width(140.0)
                        .selected_text(backplot.engine.label())
                        .show_ui(ui, |ui| {
                            for eng in [SimEngineKind::TriDexel, SimEngineKind::Heightmap] {
                                ui.selectable_value(&mut backplot.engine, eng, eng.label());
                            }
                        });
                    ui.end_row();

                    ui.label("Resolution:");
                    egui::ComboBox::from_id_salt("bp_resolution_combo")
                        .width(140.0)
                        .selected_text(backplot.resolution.label())
                        .show_ui(ui, |ui| {
                            for res in [
                                SimResolution::Standard,
                                SimResolution::Fine,
                                SimResolution::Ultra,
                            ] {
                                ui.selectable_value(&mut backplot.resolution, res, res.label());
                            }
                        });
                    ui.end_row();
                });

            // 3. Editable Tool Table (one row per referenced T#)
            section_heading(ui, "Tool Table");
            let resolved_snapshot: Vec<(u32, chip_tools::Tool, BackplotToolSource, bool)> =
                backplot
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
            } else {
                for (tnum, report_tool, report_source, report_warn) in resolved_snapshot {
                    let (cur_tool, source, has_warn) =
                        if let Some(binding) = backplot.tool_overrides.get(&tnum) {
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
                                BackplotToolSource::ExplicitOverride => {
                                    ("Override", BadgeTone::Info)
                                }
                                BackplotToolSource::HeaderComment => ("Header", BadgeTone::Clean),
                                BackplotToolSource::ToolLibrary => ("Library", BadgeTone::Clean),
                                BackplotToolSource::FallbackDefault => {
                                    ("Fallback", BadgeTone::Warn)
                                }
                            };
                            badge_pill(ui, src_lbl, src_tone);
                            if has_warn {
                                badge_pill(ui, "[WARN]", BadgeTone::Warn);
                            }
                            if backplot.tool_overrides.contains_key(&tnum)
                                && ui.small_button("Reset").clicked()
                            {
                                backplot.tool_overrides.remove(&tnum);
                            }
                        });
                        if has_warn {
                            ui.colored_label(
                                tok.warn_fg,
                                "Assumed fallback 6.0 mm flat endmill; assign actual cutter below.",
                            );
                        }

                        // Library quick picker
                        egui::ComboBox::from_id_salt(("bp_tool_lib_pick", tnum))
                            .width(190.0)
                            .selected_text(truncate_ellipsis(&cur_tool.name, 26))
                            .show_ui(ui, |ui| {
                                for lib_tool in &global_tools.tools {
                                    let lbl = format!(
                                        "T{} {} ({:.2} mm)",
                                        lib_tool.tool_number,
                                        truncate_ellipsis(&lib_tool.name, 20),
                                        lib_tool.geometry.cutting_diameter_mm()
                                    );
                                    if ui.selectable_label(false, lbl).clicked() {
                                        backplot.tool_overrides.insert(
                                            tnum,
                                            BackplotToolBinding::Tool(lib_tool.clone()),
                                        );
                                    }
                                }
                            });

                        // Quick inline parametric fields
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
                                            if ui
                                                .selectable_value(&mut kind, k, k.label())
                                                .changed()
                                            {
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

                                    ui.label("Tip Dia (mm):");
                                    if ui
                                        .add(
                                            egui::DragValue::new(&mut tip_dia)
                                                .range(0.05..=100.0)
                                                .speed(0.05),
                                        )
                                        .changed()
                                    {
                                        dia = tip_dia;
                                        changed = true;
                                    }
                                    ui.end_row();

                                    ui.label("Taper (deg):");
                                    if ui
                                        .add(
                                            egui::DragValue::new(&mut taper_angle)
                                                .range(0.5..=44.0)
                                                .speed(0.25),
                                        )
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                    ui.end_row();

                                    ui.label("Shank (mm):");
                                    if ui
                                        .add(
                                            egui::DragValue::new(&mut shank)
                                                .range(0.1..=200.0)
                                                .speed(0.1),
                                        )
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                    ui.end_row();

                                    let upper_d = CutterGeometry::tapered_ball_top_diameter_mm(
                                        tip_dia,
                                        taper_angle,
                                        flute,
                                        shank.max(tip_dia),
                                    );
                                    ui.label("Upper (mm):");
                                    ui.monospace(format!("{upper_d:.2}"));
                                    ui.end_row();
                                } else {
                                    ui.label("Dia (mm):");
                                    if ui
                                        .add(
                                            egui::DragValue::new(&mut dia)
                                                .range(0.1..=200.0)
                                                .speed(0.1),
                                        )
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                    ui.end_row();

                                    if kind == QuickCutterKind::Chamfer {
                                        let max_tip = (dia - 0.01).max(0.0);
                                        tip_dia = tip_dia.clamp(0.0, max_tip);
                                        ui.label("Tip Dia (mm):");
                                        if ui
                                            .add(
                                                egui::DragValue::new(&mut tip_dia)
                                                    .range(0.0..=max_tip)
                                                    .speed(0.05),
                                            )
                                            .changed()
                                        {
                                            changed = true;
                                        }
                                        ui.end_row();

                                        ui.label("Angle (deg):");
                                        if ui
                                            .add(
                                                egui::DragValue::new(&mut included_angle)
                                                    .range(5.0..=170.0)
                                                    .speed(0.5),
                                            )
                                            .changed()
                                        {
                                            changed = true;
                                        }
                                        ui.end_row();
                                    }
                                }

                                ui.label("Flute (mm):");
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut flute)
                                            .range(0.5..=300.0)
                                            .speed(0.25),
                                    )
                                    .changed()
                                {
                                    changed = true;
                                }
                                ui.end_row();

                                ui.label("Stickout:");
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut stickout)
                                            .range(1.0..=400.0)
                                            .speed(0.25),
                                    )
                                    .changed()
                                {
                                    changed = true;
                                }
                                ui.end_row();
                            });

                        if changed {
                            let binding = match kind {
                                QuickCutterKind::TaperedBall => {
                                    let eff_tip = tip_dia.max(0.05);
                                    let eff_taper = taper_angle.clamp(0.5, 44.0);
                                    let eff_shank = shank.max(eff_tip);
                                    let (_, z_tan) = CutterGeometry::tapered_ball_tangent_point_mm(
                                        eff_tip, eff_taper,
                                    );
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
                            };
                            backplot.tool_overrides.insert(tnum, binding);
                        }
                    });
                }
            }

            // 4. Stock Configuration (Auto-Fit / Box / Cylinder)
            section_heading(ui, "Raw Stock");
            let current_mode_idx = match backplot.stock_spec {
                BackplotStockSpec::AutoFit { .. } => 0,
                BackplotStockSpec::Box { .. } | BackplotStockSpec::BoxCentered { .. } => 1,
                BackplotStockSpec::Cylinder { .. } => 2,
            };
            let mut mode_idx = current_mode_idx;
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut mode_idx, 0, "Auto-Fit");
                ui.selectable_value(&mut mode_idx, 1, "Box");
                ui.selectable_value(&mut mode_idx, 2, "Cylinder");
            });
            if mode_idx != current_mode_idx {
                let default_size = backplot
                    .last_report
                    .as_ref()
                    .map(|r| {
                        let b = r.resolved_stock.geometry.aabb_wcs();
                        b.max - b.min
                    })
                    .unwrap_or(DVec3::new(100.0, 60.0, 20.0));
                backplot.stock_spec = match mode_idx {
                    0 => BackplotStockSpec::default(),
                    1 => BackplotStockSpec::BoxCentered {
                        size_mm: default_size.max(DVec3::splat(10.0)),
                        z_top_mm: 0.0,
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
                            ui.label("XY Margin:");
                            ui.add(
                                egui::DragValue::new(margin_xy_mm)
                                    .range(0.0..=100.0)
                                    .speed(0.5),
                            );
                            ui.end_row();
                            ui.label("Z Top Pad:");
                            ui.add(
                                egui::DragValue::new(margin_z_top_mm)
                                    .range(0.0..=50.0)
                                    .speed(0.5),
                            );
                            ui.end_row();
                            ui.label("Z Bot Pad:");
                            ui.add(
                                egui::DragValue::new(margin_z_bottom_mm)
                                    .range(0.0..=50.0)
                                    .speed(0.5),
                            );
                            ui.end_row();
                        });
                }
                BackplotStockSpec::BoxCentered { size_mm, z_top_mm } => {
                    egui::Grid::new("bp_stock_box_grid")
                        .num_columns(2)
                        .spacing([6.0, 3.0])
                        .show(ui, |ui| {
                            ui.label("Size X (mm):");
                            ui.add(
                                egui::DragValue::new(&mut size_mm.x)
                                    .range(1.0..=2000.0)
                                    .speed(1.0),
                            );
                            ui.end_row();
                            ui.label("Size Y (mm):");
                            ui.add(
                                egui::DragValue::new(&mut size_mm.y)
                                    .range(1.0..=2000.0)
                                    .speed(1.0),
                            );
                            ui.end_row();
                            ui.label("Size Z (mm):");
                            ui.add(
                                egui::DragValue::new(&mut size_mm.z)
                                    .range(1.0..=1000.0)
                                    .speed(0.5),
                            );
                            ui.end_row();
                            ui.label("WCS Z Top:");
                            ui.add(
                                egui::DragValue::new(z_top_mm)
                                    .range(-500.0..=500.0)
                                    .speed(0.5),
                            );
                            ui.end_row();
                        });
                }
                BackplotStockSpec::Box { min_wcs, max_wcs } => {
                    egui::Grid::new("bp_stock_bounds_grid")
                        .num_columns(2)
                        .spacing([6.0, 3.0])
                        .show(ui, |ui| {
                            ui.label("Min X / Max X:");
                            ui.horizontal(|ui| {
                                ui.add(egui::DragValue::new(&mut min_wcs.x).speed(1.0));
                                ui.add(egui::DragValue::new(&mut max_wcs.x).speed(1.0));
                            });
                            ui.end_row();
                            ui.label("Min Y / Max Y:");
                            ui.horizontal(|ui| {
                                ui.add(egui::DragValue::new(&mut min_wcs.y).speed(1.0));
                                ui.add(egui::DragValue::new(&mut max_wcs.y).speed(1.0));
                            });
                            ui.end_row();
                            ui.label("Min Z / Max Z:");
                            ui.horizontal(|ui| {
                                ui.add(egui::DragValue::new(&mut min_wcs.z).speed(0.5));
                                ui.add(egui::DragValue::new(&mut max_wcs.z).speed(0.5));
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
                            ui.label("Dia (mm):");
                            ui.add(
                                egui::DragValue::new(diameter_mm)
                                    .range(1.0..=1000.0)
                                    .speed(0.5),
                            );
                            ui.end_row();
                            ui.label("Len (mm):");
                            ui.add(
                                egui::DragValue::new(length_mm)
                                    .range(1.0..=2000.0)
                                    .speed(1.0),
                            );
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
                    "Resolved {shape_lbl}: {:.1} x {:.1} x {:.1} mm",
                    sz.x, sz.y, sz.z
                ));
            }

            // 5. Reference Target CAD Loader (Rule 2 Gouge & Error Heatmap)
            section_heading(ui, "Reference Target CAD");
            if let Some(path) = &backplot.target_cad_path {
                let fname = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("target");
                ui.monospace(truncate_ellipsis(fname, 34));
                ui.horizontal_wrapped(|ui| {
                    let mut heatmap_on =
                        backplot.sim_panel.stock_display_mode == SimStockDisplayMode::ErrorHeatmap;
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

            // 6. Machine Limits & Verification Tolerances
            section_heading(ui, "Machine & Tolerances");
            egui::Grid::new("bp_machine_tol_grid")
                .num_columns(2)
                .spacing([6.0, 4.0])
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
                        .width(150.0)
                        .selected_text(truncate_ellipsis(selected_label, 22))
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

                    ui.label("Gouge Tol (mm):");
                    ui.add(
                        egui::DragValue::new(&mut backplot.verify_config.gouge_tol_mm)
                            .range(0.005..=5.0)
                            .speed(0.005),
                    );
                    ui.end_row();

                    ui.label("Rapid Tol (mm):");
                    ui.add(
                        egui::DragValue::new(&mut backplot.verify_config.rapid_crash_tol_mm)
                            .range(0.005..=5.0)
                            .speed(0.005),
                    );
                    ui.end_row();
                });

            ui.add_space(6.0);
        });

    action
}
