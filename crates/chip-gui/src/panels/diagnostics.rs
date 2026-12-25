use chip_cad::CadDocument;
use chip_cam::{MachinabilityFix, MachinabilitySeverity, OperationStatus, ToolpathSummaryReport};
use chip_machines::MachineDefinition;
use chip_math::{DisplayUnit, MM_PER_INCH};
use chip_project::{
    ProjectDocument, ProjectQuery, ProjectSession, QueryContext, QueryOutcome,
    SetupToolpathSummaryReport, ToolpathCache, evaluate_setup_machinability,
    validate_setup_machine_limits,
};
use chip_sim::{SetupSimulationResult, SimDiagnostic, SimSeverity};
use chip_tools::ToolLibrary;

use crate::{
    panels::operation_inspector::machinability_card::sanitize_physics_text,
    theme::ThemeTokens,
    widgets::{
        BadgeTone, StatusBadgeKind, badge_pill, code_frame, copy_with_feedback_button,
        format_error_report_summary, status_badge_icon, status_row, truncate_ellipsis,
    },
};

/// Action emitted by [`show_diagnostics_panel`] back to the host workspace shell.
#[derive(Debug, Clone, PartialEq)]
pub enum DiagnosticsPanelAction {
    /// Jump 3D camera & simulation timeline to a crash/gouge diagnostic move.
    JumpToSimDiagnostic(SimDiagnostic),
    /// Focus an operation inside the right-hand Operation Inspector.
    FocusOperation { setup_idx: usize, op_idx: usize },
    /// Apply a deterministic 1-click safe machinability fix inside an atomic Undo snapshot.
    ApplyMachinabilityFix {
        setup_idx: usize,
        op_idx: usize,
        fix: MachinabilityFix,
    },
}

/// Formats all Activity Log entries as a newline-delimited plain-text block for display and clipboard copy.
pub fn format_activity_log(logs: &[String]) -> String {
    logs.join("\n")
}

/// Formats estimated cycle seconds as `Xm YYs` or `YY.Ys`.
pub fn format_cycle_time(sec: f64) -> String {
    if !sec.is_finite() || sec <= 0.0 {
        return "0.0s".to_string();
    }
    if sec < 60.0 {
        format!("{sec:.1}s")
    } else {
        let mins = (sec / 60.0).floor() as u64;
        let rem = sec - (mins as f64) * 60.0;
        format!("{mins}m {rem:02.0}s")
    }
}

/// Renders the bottom **Diagnostics & Log** pane (`08-ui-viewport.md` & `06-simulation.md` §4),
/// returning [`DiagnosticsPanelAction`] when the user clicks `[Jump to Move]`, clicks an operation
/// row in the Setup-wide **Machinability & Tool Safety** table, or triggers a 1-click safe fix.
#[allow(clippy::too_many_arguments)]
pub fn show_diagnostics_panel(
    ui: &mut egui::Ui,
    project: &ProjectDocument,
    active_setup_idx: usize,
    global_tools: &ToolLibrary,
    cache: &ToolpathCache,
    cad_revision: u64,
    sim_result: Option<&SetupSimulationResult>,
    active_machine: Option<&MachineDefinition>,
    loaded_cad: Option<&CadDocument>,
    logs: &[String],
) -> Option<DiagnosticsPanelAction> {
    show_diagnostics_panel_with_cached_machinability(
        ui,
        project,
        active_setup_idx,
        global_tools,
        cache,
        cad_revision,
        sim_result,
        active_machine,
        loaded_cad,
        logs,
        None,
    )
}

/// Renders the bottom **Diagnostics & Log** pane, reusing cached per-setup machinability and
/// machine-envelope warnings when provided so idle frames perform zero recomputation.
#[allow(clippy::too_many_arguments)]
pub fn show_diagnostics_panel_with_cached_machinability(
    ui: &mut egui::Ui,
    project: &ProjectDocument,
    active_setup_idx: usize,
    global_tools: &ToolLibrary,
    cache: &ToolpathCache,
    cad_revision: u64,
    sim_result: Option<&SetupSimulationResult>,
    active_machine: Option<&MachineDefinition>,
    loaded_cad: Option<&CadDocument>,
    logs: &[String],
    cached_machinability: Option<(&chip_cam::SetupMachinabilityReport, &[String])>,
) -> Option<DiagnosticsPanelAction> {
    let owned_session = ProjectSession::new(project.clone());
    show_diagnostics_panel_with_session(
        ui,
        &owned_session,
        active_setup_idx,
        global_tools,
        cache,
        cad_revision,
        sim_result,
        active_machine,
        loaded_cad,
        logs,
        cached_machinability,
    )
}

/// Zero-clone Diagnostics panel entry point querying `ProjectQuery::InspectToolpathSummary`
/// directly against `&ProjectSession` (Part A4).
#[allow(clippy::too_many_arguments)]
pub fn show_diagnostics_panel_with_session(
    ui: &mut egui::Ui,
    doc_session: &ProjectSession,
    active_setup_idx: usize,
    global_tools: &ToolLibrary,
    cache: &ToolpathCache,
    cad_revision: u64,
    sim_result: Option<&SetupSimulationResult>,
    active_machine: Option<&MachineDefinition>,
    loaded_cad: Option<&CadDocument>,
    logs: &[String],
    cached_machinability: Option<(&chip_cam::SetupMachinabilityReport, &[String])>,
) -> Option<DiagnosticsPanelAction> {
    let project = doc_session.doc();
    let tok = ThemeTokens::from_ui(ui);
    let u = project.display_units;
    let mut panel_action: Option<DiagnosticsPanelAction> = None;

    let qctx = QueryContext::empty().with_toolpath_cache(cache, cad_revision);
    let setup_tp_summary: Option<SetupToolpathSummaryReport> = match doc_session.query(
        ProjectQuery::InspectToolpathSummary {
            setup_idx: active_setup_idx,
            op_idx: None,
        },
        &qctx,
    ) {
        Ok(QueryOutcome::ToolpathSummary(rep)) => Some(rep),
        _ => None,
    };

    ui.columns(2, |cols| {
        // Left column: Machinability & Tool Safety + Simulation Crash/Gouge Diagnostics + Summary
        cols[0].strong("Machinability, Simulation Verification & Toolpath Summary");
        cols[0].separator();

        if let Some(setup) = project.setups.get(active_setup_idx) {
            let mut total_sec = 0.0;
            let mut total_cut_mm = 0.0;
            let owned_machine_warnings;
            let owned_setup_mach;
            let (setup_mach, machine_warnings): (
                Option<&chip_cam::SetupMachinabilityReport>,
                &[String],
            ) = if let Some((cached_rep, cached_warn)) = cached_machinability {
                (Some(cached_rep), cached_warn)
            } else {
                owned_machine_warnings = active_machine
                    .map(|m| validate_setup_machine_limits(project, setup, m, loaded_cad))
                    .unwrap_or_default();
                owned_setup_mach = evaluate_setup_machinability(
                    project,
                    active_setup_idx,
                    global_tools,
                    active_machine,
                    loaded_cad,
                );
                (owned_setup_mach.as_ref(), &owned_machine_warnings)
            };
            egui::ScrollArea::vertical()
                .id_salt("diag_tp_summary")
                .show(&mut cols[0], |ui| {
                    if let Some(mach) = &setup_mach {
                        let active_ops: Vec<(usize, &chip_cam::OperationMachinabilityReport)> = mach
                            .operations
                            .iter()
                            .enumerate()
                            .filter(|(_, rep)| !rep.suppressed)
                            .collect();
                        let (hdr_tone, hdr_badge) = match mach.severity {
                            MachinabilitySeverity::Critical => (BadgeTone::Error, "CRITICAL"),
                            MachinabilitySeverity::Warning => (BadgeTone::Warn, "WARN"),
                            MachinabilitySeverity::Info => (BadgeTone::Info, "INFO"),
                            MachinabilitySeverity::Ok => (BadgeTone::Clean, "OK"),
                        };
                        ui.horizontal_wrapped(|ui| {
                            ui.strong("Machinability & Tool Safety");
                            badge_pill(ui, hdr_badge, hdr_tone);
                            ui.weak(format!(
                                "({} crit, {} warn)",
                                mach.critical_count, mach.warning_count
                            ));
                        });
                        if active_ops.is_empty() {
                            ui.weak("No active operations in this Setup.");
                        } else {
                            egui::Grid::new(("diag_machinability_table", active_setup_idx))
                                .num_columns(8)
                                .striped(true)
                                .spacing([6.0, 3.0])
                                .show(ui, |ui| {
                                    for col_hdr in [
                                        "Operation",
                                        "Tool",
                                        "L/D",
                                        "Spindle %",
                                        "Defl (um)",
                                        "h_max",
                                        "Status",
                                        "Action",
                                    ] {
                                        ui.label(
                                            egui::RichText::new(col_hdr)
                                                .small()
                                                .strong()
                                                .color(tok.text_secondary),
                                        );
                                    }
                                    ui.end_row();

                                    for (op_idx, rep) in active_ops {
                                        let op_full = sanitize_physics_text(&rep.op_name);
                                        let op_short = truncate_ellipsis(&op_full, 24);
                                        let row_resp = ui
                                            .selectable_label(false, op_short)
                                            .on_hover_text(format!(
                                                "{op_full}\nClick to focus this Operation in the right Inspector"
                                            ));
                                        if row_resp.clicked() {
                                            panel_action =
                                                Some(DiagnosticsPanelAction::FocusOperation {
                                                    setup_idx: active_setup_idx,
                                                    op_idx,
                                                });
                                        }

                                        let tool_full = rep
                                            .tool_name
                                            .as_deref()
                                            .map(sanitize_physics_text)
                                            .unwrap_or_else(|| "(none)".to_string());
                                        let tool_short = truncate_ellipsis(&tool_full, 20);
                                        ui.label(
                                            egui::RichText::new(tool_short)
                                                .small()
                                                .color(tok.text_secondary),
                                        )
                                        .on_hover_text(tool_full);

                                        if let Some(m) = &rep.metrics {
                                            let ld_col = if m.deflection.stickout_ld_ratio > 6.0 {
                                                tok.warn_fg
                                            } else {
                                                tok.text_primary
                                            };
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "{:.1}x",
                                                    m.deflection.stickout_ld_ratio
                                                ))
                                                .small()
                                                .monospace()
                                                .color(ld_col),
                                            );

                                            let (sp_txt, sp_col) = match m.spindle_load_pct {
                                                Some(pct) if pct > 100.0 => {
                                                    (format!("{pct:.0}%"), tok.error_fg)
                                                }
                                                Some(pct) if pct > 70.0 => {
                                                    (format!("{pct:.0}%"), tok.warn_fg)
                                                }
                                                Some(pct) => {
                                                    (format!("{pct:.0}%"), tok.text_primary)
                                                }
                                                None => ("-".to_string(), tok.text_muted),
                                            };
                                            ui.label(
                                                egui::RichText::new(sp_txt)
                                                    .small()
                                                    .monospace()
                                                    .color(sp_col),
                                            );

                                            let defl_col = if m.deflection.tip_deflection_mm > 0.060
                                            {
                                                tok.error_fg
                                            } else if m.deflection.tip_deflection_mm > 0.025 {
                                                tok.warn_fg
                                            } else {
                                                tok.text_primary
                                            };
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "{:.1}",
                                                    m.deflection.tip_deflection_um
                                                ))
                                                .small()
                                                .monospace()
                                                .color(defl_col),
                                            );

                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "{:.3}",
                                                    m.effective_chip_thickness_mm
                                                ))
                                                .small()
                                                .monospace()
                                                .color(tok.text_primary),
                                            );
                                        } else {
                                            for _ in 0..4 {
                                                ui.label(
                                                    egui::RichText::new("-")
                                                        .small()
                                                        .color(tok.text_muted),
                                                );
                                            }
                                        }

                                        let (st_txt, st_tone) = match rep.severity {
                                            MachinabilitySeverity::Critical => {
                                                ("CRIT", BadgeTone::Error)
                                            }
                                            MachinabilitySeverity::Warning => {
                                                ("WARN", BadgeTone::Warn)
                                            }
                                            MachinabilitySeverity::Info => {
                                                ("INFO", BadgeTone::Info)
                                            }
                                            MachinabilitySeverity::Ok => ("OK", BadgeTone::Clean),
                                        };
                                        badge_pill(ui, st_txt, st_tone);

                                        if let Some(finding) = rep.primary_fixable_finding()
                                            && let Some(fix) = &finding.suggested_fix
                                        {
                                            let fix_tip = format!(
                                                "{}: {}",
                                                sanitize_physics_text(&finding.title),
                                                sanitize_physics_text(&fix.label())
                                            );
                                            if ui
                                                .push_id(("diag_mach_fix", active_setup_idx, op_idx), |ui| {
                                                    ui.small_button("Apply Fix")
                                                        .on_hover_text(fix_tip)
                                                        .clicked()
                                                })
                                                .inner
                                            {
                                                panel_action = Some(
                                                    DiagnosticsPanelAction::ApplyMachinabilityFix {
                                                        setup_idx: active_setup_idx,
                                                        op_idx,
                                                        fix: fix.clone(),
                                                    },
                                                );
                                            }
                                        } else {
                                            ui.label(
                                                egui::RichText::new("-")
                                                    .small()
                                                    .color(tok.text_muted),
                                            );
                                        }
                                        ui.end_row();
                                    }
                                });
                        }
                        ui.separator();
                    }

                    if !machine_warnings.is_empty() {
                        for w in machine_warnings {
                            status_row(
                                ui,
                                StatusBadgeKind::NeedsRepick,
                                &format!("[Machine Limit] {w}"),
                            );
                        }
                        ui.separator();
                    }
                    if let Some(sim) = sim_result {
                        if sim.diagnostics.is_empty() {
                            status_row(
                                ui,
                                StatusBadgeKind::Clean,
                                &format!(
                                    "Simulation Verified ({}): 0 crashes, 0 gouges, 0 warnings.",
                                    sim.engine.label()
                                ),
                            );
                        } else {
                            for diag in &sim.diagnostics {
                                let (col, badge) = match diag.severity {
                                    SimSeverity::CriticalError => {
                                        (tok.error_fg, StatusBadgeKind::Error)
                                    }
                                    SimSeverity::Warning => {
                                        (tok.warn_fg, StatusBadgeKind::NeedsRepick)
                                    }
                                };
                                ui.horizontal_wrapped(|ui| {
                                    status_badge_icon(ui, badge, None);
                                    if ui
                                        .small_button("Jump to Move")
                                        .on_hover_text(
                                            "Snap 3D camera & simulation scrubber directly to this move",
                                        )
                                        .clicked()
                                    {
                                        panel_action = Some(
                                            DiagnosticsPanelAction::JumpToSimDiagnostic(
                                                diag.clone(),
                                            ),
                                        );
                                    }
                                    ui.colored_label(
                                        col,
                                        format!(
                                            "[{}] {} (Seg #{}, t={:.2}s): {}",
                                            diag.kind.label(),
                                            diag.op_name,
                                            diag.global_seg_idx + 1,
                                            diag.timeline_time_sec,
                                            diag.message
                                        ),
                                    );
                                });
                            }
                        }
                        if let Some(err) = &sim.error_report {
                            ui.monospace(format_error_report_summary(err, u));
                        }
                        ui.separator();
                    }

                    for (o_idx, op) in setup.operations.iter().enumerate() {
                        if op.suppressed {
                            status_row(
                                ui,
                                StatusBadgeKind::Suppressed,
                                &format!("{}. {} (Suppressed)", o_idx + 1, op.name),
                            );
                            continue;
                        }
                        let op_sum: Option<&ToolpathSummaryReport> = setup_tp_summary
                            .as_ref()
                            .and_then(|s| s.operations.iter().find(|r| r.op_id == op.id));
                        if let Some(sum) = op_sum {
                            total_sec += sum.total_est_time_sec;
                            total_cut_mm += sum.cutting_distance_mm;
                            let feed_range = match u {
                                DisplayUnit::Millimeter => format!(
                                    "Feed {:.0}..{:.0} mm/min",
                                    sum.min_feed_mm_min, sum.max_feed_mm_min
                                ),
                                DisplayUnit::Inch => format!(
                                    "Feed {:.1}..{:.1} ipm",
                                    sum.min_feed_mm_min / MM_PER_INCH,
                                    sum.max_feed_mm_min / MM_PER_INCH
                                ),
                            };
                            let drill_part = if sum.drill_cycle_count > 0 {
                                format!(" | {} Drill", sum.drill_cycle_count)
                            } else {
                                String::new()
                            };
                            ui.horizontal_wrapped(|ui| {
                                status_badge_icon(ui, StatusBadgeKind::Clean, None);
                                ui.colored_label(
                                    tok.clean_fg,
                                    format!("{}. {}", o_idx + 1, op.name),
                                );
                                ui.weak(format!(
                                    "- {} pass(es) | {} G0 | {} G1 | {} G2/G3{drill_part} | Cut {} | Rapid {} | {feed_range} | Lifts {} | Est {}",
                                    sum.pass_count,
                                    sum.rapid_move_count,
                                    sum.linear_move_count,
                                    sum.arc_move_count,
                                    u.format_length(sum.cutting_distance_mm),
                                    u.format_length(sum.rapid_distance_mm),
                                    sum.rapid_lifts_inserted,
                                    format_cycle_time(sum.total_est_time_sec),
                                ));
                            });
                            ui.monospace(format!(
                                "   Bounds X[{}..{}] Y[{}..{}] Z[{}..{}]",
                                u.format_length(sum.bounds_min_wcs[0]),
                                u.format_length(sum.bounds_max_wcs[0]),
                                u.format_length(sum.bounds_min_wcs[1]),
                                u.format_length(sum.bounds_max_wcs[1]),
                                u.format_length(sum.bounds_min_wcs[2]),
                                u.format_length(sum.bounds_max_wcs[2]),
                            ));
                            for w in &sum.warnings {
                                ui.colored_label(tok.warn_fg, format!("   - {w}"));
                            }
                        } else {
                            match &op.runtime_status {
                                OperationStatus::Error { message } => {
                                    status_row(
                                        ui,
                                        StatusBadgeKind::Error,
                                        &format!("{}. {}: {message}", o_idx + 1, op.name),
                                    );
                                }
                                OperationStatus::NeedsRepick { message } => {
                                    status_row(
                                        ui,
                                        StatusBadgeKind::NeedsRepick,
                                        &format!("{}. {}: {message}", o_idx + 1, op.name),
                                    );
                                }
                                OperationStatus::Generating => {
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label(format!(
                                            "{}. {} — Generating…",
                                            o_idx + 1,
                                            op.name
                                        ));
                                    });
                                }
                                _ => {
                                    status_row(
                                        ui,
                                        StatusBadgeKind::Dirty,
                                        &format!(
                                            "{}. {} — Dirty (press Ctrl+G to generate)",
                                            o_idx + 1,
                                            op.name
                                        ),
                                    );
                                }
                            }
                        }
                    }

                    if total_sec > 0.0 {
                        let total_rapid = setup_tp_summary
                            .as_ref()
                            .map_or(0.0, |s| s.total_rapid_distance_mm);
                        ui.separator();
                        ui.strong(format!(
                            "Setup Total: Cut {} | Rapid {} | Estimated Cycle Time: {}",
                            u.format_length(total_cut_mm),
                            u.format_length(total_rapid),
                            format_cycle_time(total_sec)
                        ));
                    }
                });
        } else {
            cols[0].weak("No active Setup.");
        }

        // Right column: Event & Validation Log
        cols[1].horizontal(|ui| {
            ui.strong("Activity Log");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(!logs.is_empty(), |ui| {
                    let _ = copy_with_feedback_button(
                        ui,
                        "diag_activity_log_copy_all",
                        "Copy All",
                        "Copy all Activity Log entries to clipboard",
                        || format_activity_log(logs),
                    );
                });
            });
        });
        cols[1].separator();
        if logs.is_empty() {
            cols[1].weak("No activity log entries yet.");
        } else {
            let log_text = format_activity_log(logs);
            code_frame(&mut cols[1], |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("diag_activity_log")
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        let mut read_only_text = log_text.as_str();
                        let output = egui::TextEdit::multiline(&mut read_only_text)
                            .id_salt("diag_activity_log_text")
                            .font(egui::TextStyle::Monospace)
                            .desired_width(f32::INFINITY)
                            .frame(egui::Frame::NONE)
                            .background_color(egui::Color32::TRANSPARENT)
                            .show(ui);

                        let selected_text = output
                            .cursor_range
                            .or_else(|| output.state.cursor.char_range())
                            .map(|range| range.slice_str(&log_text))
                            .filter(|s| !s.is_empty());

                        output.response.context_menu(|ui| {
                            if ui
                                .add_enabled(
                                    selected_text.is_some(),
                                    egui::Button::new("Copy Selection"),
                                )
                                .on_hover_text("Copy the selected Activity Log text to clipboard")
                                .on_disabled_hover_text(
                                    "Select text in the Activity Log to copy a selection",
                                )
                                .clicked()
                            {
                                if let Some(sel) = selected_text {
                                    ui.ctx().copy_text(sel.to_owned());
                                }
                                ui.close();
                            }
                            if ui
                                .button("Copy All")
                                .on_hover_text("Copy all Activity Log entries to clipboard")
                                .clicked()
                            {
                                ui.ctx().copy_text(log_text.clone());
                                ui.close();
                            }
                        });
                    });
            });
        }
    });

    panel_action
}

/// Action emitted by standalone Backplot `[Diagnostics]` back to `ChipCutterApp`.
#[derive(Debug, Clone, PartialEq)]
pub enum BackplotDiagnosticsAction {
    /// Jump 3D camera, simulation scrubber, and `[G-Code Preview]` to a simulation diagnostic.
    JumpToSimDiagnostic(Box<SimDiagnostic>),
    /// Jump `[G-Code Preview]` (and scrubber if motion exists) to a 1-based parse diagnostic line.
    JumpToGCodeLine(usize),
}

/// Renders the bottom **Diagnostics & Log** pane in isolated `WorkspaceMode::GCodeBackplot`,
/// surfacing parse errors/warnings, fallback-tool & machine warnings, and 6-rule simulation
/// diagnostics with `Line N` badges + truncated G-code snippets.
pub fn show_backplot_diagnostics_panel(
    ui: &mut egui::Ui,
    backplot: &crate::app::backplot::BackplotSessionState,
    logs: &[String],
) -> Option<BackplotDiagnosticsAction> {
    let tok = ThemeTokens::from_ui(ui);
    let mut action: Option<BackplotDiagnosticsAction> = None;

    ui.columns(2, |cols| {
        cols[0].horizontal_wrapped(|ui| {
            ui.strong("Backplot Parse & Crash Verification Diagnostics");
            if let Some(passed) = backplot.passed() {
                if passed {
                    badge_pill(ui, "PASS", BadgeTone::Clean);
                } else {
                    badge_pill(ui, "FAIL", BadgeTone::Error);
                }
            }
        });
        cols[0].separator();

        egui::ScrollArea::vertical()
            .id_salt("backplot_diag_left_scroll")
            .show(&mut cols[0], |ui| {
                let Some(rep) = &backplot.last_report else {
                    if backplot.worker_in_flight {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Running Tri-Dexel backplot verification...");
                        });
                    } else if let Some(err) = &backplot.last_error {
                        ui.colored_label(tok.error_fg, format!("[!] {err}"));
                    } else {
                        ui.weak("No backplot report available.");
                    }
                    return;
                };

                let mut any_shown = false;

                // 1. Parse Errors & Warnings
                if !rep.parse_diagnostics.is_empty() {
                    any_shown = true;
                    ui.strong(format!(
                        "G-Code Parser Diagnostics ({})",
                        rep.parse_diagnostics.len()
                    ));
                    for d in &rep.parse_diagnostics {
                        let (tone, badge) = match d.severity {
                            chip_gcode::ParseSeverity::Error => (BadgeTone::Error, "[!]"),
                            chip_gcode::ParseSeverity::Warning => (BadgeTone::Warn, "[WARN]"),
                            chip_gcode::ParseSeverity::Info => (BadgeTone::Info, "[INFO]"),
                        };
                        ui.horizontal_wrapped(|ui| {
                            badge_pill(ui, badge, tone);
                            badge_pill(ui, &format!("Line {}", d.line), BadgeTone::Neutral);
                            ui.label(&d.message);
                            if !d.raw_line.is_empty() {
                                ui.monospace(truncate_ellipsis(&d.raw_line, 36));
                            }
                            if ui.small_button("Go to Line").clicked() {
                                action = Some(BackplotDiagnosticsAction::JumpToGCodeLine(d.line));
                            }
                        });
                    }
                    ui.separator();
                }

                // 2. Simulation 6-Rule Crash / Gouge / Reach Diagnostics
                if let Some(sim) = &rep.sim_result {
                    if !sim.diagnostics.is_empty() {
                        any_shown = true;
                        ui.strong(format!(
                            "Volumetric Verification Diagnostics ({})",
                            sim.diagnostics.len()
                        ));
                        for diag in &sim.diagnostics {
                            let tone = match diag.severity {
                                SimSeverity::CriticalError => BadgeTone::Error,
                                SimSeverity::Warning => BadgeTone::Warn,
                            };
                            ui.horizontal_wrapped(|ui| {
                                badge_pill(ui, diag.severity.badge(), tone);
                                if let Some(ln) = diag.source_line {
                                    badge_pill(ui, &format!("Line {ln}"), BadgeTone::Info);
                                }
                                ui.strong(diag.kind.label());
                                ui.label(&diag.message);
                                if let Some(snippet) = &diag.source_gcode {
                                    ui.monospace(truncate_ellipsis(snippet, 34));
                                }
                                if ui.small_button("Jump to Move").clicked() {
                                    action = Some(BackplotDiagnosticsAction::JumpToSimDiagnostic(
                                        Box::new(diag.clone()),
                                    ));
                                }
                            });
                        }
                        ui.separator();
                    }
                } else if let Some(sim_err) = &rep.sim_error {
                    any_shown = true;
                    ui.colored_label(tok.error_fg, format!("[!] Simulation error: {sim_err}"));
                }

                // 3. Tool Fallback & Machine Limit Warnings
                let fallback_warns: Vec<&str> = rep
                    .resolved_tools
                    .values()
                    .filter_map(|r| r.warning.as_deref())
                    .collect();
                if !fallback_warns.is_empty() || !rep.machine_warnings.is_empty() {
                    any_shown = true;
                    ui.strong("Tool & Machine Advisories");
                    for w in fallback_warns {
                        ui.horizontal_wrapped(|ui| {
                            badge_pill(ui, "[WARN]", BadgeTone::Warn);
                            ui.label(w);
                        });
                    }
                    for w in &rep.machine_warnings {
                        ui.horizontal_wrapped(|ui| {
                            badge_pill(ui, "[WARN]", BadgeTone::Warn);
                            ui.label(w);
                        });
                    }
                }

                if !any_shown {
                    ui.colored_label(
                        tok.clean_fg,
                        "[OK] Zero parse errors, zero critical crashes, and zero warnings.",
                    );
                }
            });

        // Right column: Activity Log
        let log_text = format_activity_log(logs);
        cols[1].horizontal(|ui| {
            ui.strong("Activity Log");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                copy_with_feedback_button(
                    ui,
                    "bp_diag_copy_log",
                    "Copy Log",
                    "Copy all Activity Log entries",
                    || log_text.clone(),
                );
            });
        });
        cols[1].separator();
        code_frame(&mut cols[1], |ui| {
            egui::ScrollArea::vertical()
                .id_salt("backplot_diag_log_scroll")
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    let mut read_only = log_text.as_str();
                    ui.add(
                        egui::TextEdit::multiline(&mut read_only)
                            .font(egui::TextStyle::Monospace)
                            .frame(egui::Frame::NONE)
                            .desired_width(f32::INFINITY),
                    );
                });
        });
    });

    action
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn run_diag_frame(
        ctx: &egui::Context,
        input: egui::RawInput,
        project: &ProjectDocument,
        cache: &ToolpathCache,
        logs: &[String],
    ) -> egui::FullOutput {
        let tools = ToolLibrary::default();
        let mut out = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = show_diagnostics_panel(
                    ui, project, 0, &tools, cache, 0, None, None, None, logs,
                );
            });
        });
        out.textures_delta.clear();
        out
    }

    fn copied_texts(output: &egui::FullOutput) -> Vec<String> {
        output
            .platform_output
            .commands
            .iter()
            .filter_map(|cmd| match cmd {
                egui::OutputCommand::CopyText(text) => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn format_activity_log_joins_entries_with_newlines() {
        assert_eq!(format_activity_log(&[]), "");
        assert_eq!(
            format_activity_log(&["ERROR loading project: missing file".to_string()]),
            "ERROR loading project: missing file"
        );
        assert_eq!(
            format_activity_log(&[
                "ChipCutter initialized.".to_string(),
                "ERROR loading project: missing file".to_string(),
            ]),
            "ChipCutter initialized.\nERROR loading project: missing file"
        );
    }

    #[test]
    fn activity_log_select_all_and_copy_shortcut_emits_copy_text_command() {
        let ctx = egui::Context::default();
        let project = ProjectDocument::new("Test");
        let cache = ToolpathCache::new(16);
        let logs = vec![
            "ChipCutter initialized.".to_string(),
            "ERROR loading project: invalid TOML syntax at line 12".to_string(),
        ];
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 300.0));

        // Frame 1: render panel to compute widget layout.
        let _ = run_diag_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            &project,
            &cache,
            &logs,
        );

        // Frame 2: click inside the right-half Activity Log read-only TextEdit to focus it.
        let click_pos = egui::pos2(550.0, 70.0);
        let _ = run_diag_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(click_pos),
                    egui::Event::PointerButton {
                        pos: click_pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos: click_pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            &project,
            &cache,
            &logs,
        );

        // Frame 3: attempt to type into the read-only log (must be ignored), then press
        // Ctrl+A (Select All) and Copy (Ctrl+C).
        let out = run_diag_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::Text("SHOULD_NOT_MODIFY".to_string()),
                    egui::Event::Key {
                        key: egui::Key::A,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::COMMAND,
                    },
                    egui::Event::Copy,
                ],
                ..Default::default()
            },
            &project,
            &cache,
            &logs,
        );

        assert_eq!(copied_texts(&out), vec![format_activity_log(&logs)]);
    }

    #[test]
    fn activity_log_partial_selection_copy_emits_selected_substring() {
        let ctx = egui::Context::default();
        let project = ProjectDocument::new("Test");
        let cache = ToolpathCache::new(16);
        let logs = vec![
            "ChipCutter initialized.".to_string(),
            "ERROR loading project: missing file".to_string(),
        ];
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 300.0));

        // Frame 1: initial layout.
        let _ = run_diag_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            &project,
            &cache,
            &logs,
        );

        // Frame 2: click inside the Activity Log to focus it.
        let click_pos = egui::pos2(430.0, 48.0);
        let _ = run_diag_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(click_pos),
                    egui::Event::PointerButton {
                        pos: click_pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos: click_pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            &project,
            &cache,
            &logs,
        );

        // Frame 3: move to start of line 1, Shift+Right 10 times ("ChipCutter"), then Copy.
        let mut events = vec![egui::Event::Key {
            key: egui::Key::Home,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }];
        for _ in 0..10 {
            events.push(egui::Event::Key {
                key: egui::Key::ArrowRight,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::SHIFT,
            });
        }
        events.push(egui::Event::Copy);

        let out = run_diag_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            &project,
            &cache,
            &logs,
        );

        assert_eq!(copied_texts(&out), vec!["ChipCutter".to_string()]);
    }

    #[test]
    fn activity_log_copy_all_button_emits_copy_text_command() {
        let ctx = egui::Context::default();
        let project = ProjectDocument::new("Test");
        let cache = ToolpathCache::new(16);
        let logs = vec![
            "Opening project foo.chip.toml...".to_string(),
            "ERROR loading project: file not found".to_string(),
        ];

        // Frame 1: render panel to compute layout.
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 300.0));
        let _ = run_diag_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            &project,
            &cache,
            &logs,
        );

        // Frame 2: click the "Copy All" button in the top-right Activity Log header.
        let pos = egui::pos2(760.0, 16.0);
        let out = run_diag_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            &project,
            &cache,
            &logs,
        );

        assert_eq!(copied_texts(&out), vec![format_activity_log(&logs)]);
    }

    #[test]
    fn activity_log_empty_renders_cleanly_without_copy_commands() {
        let ctx = egui::Context::default();
        let project = ProjectDocument::new("Empty");
        let cache = ToolpathCache::new(16);
        let out = run_diag_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(800.0, 300.0),
                )),
                ..Default::default()
            },
            &project,
            &cache,
            &[],
        );
        assert!(copied_texts(&out).is_empty());
    }

    #[test]
    fn machinability_table_renders_and_routes_row_click_and_fix() {
        use chip_cam::{Operation, OperationKind, Setup, StockConfig, WorkOffsetSlot};
        use chip_machines::builtin_carvera_air_machine;
        use chip_math::ParamLength;
        use chip_tools::{ALUMINUM_6063_T5_ID, CutterGeometry, ProjectMaterialSelection, ToolId};

        let machine = builtin_carvera_air_machine();
        let mut project = ProjectDocument::new("DiagMach");
        project.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6063_T5_ID));
        project.machine_id = Some(machine.id.clone());

        let mut t1 = machine.tools[0].clone();
        t1.id = ToolId("t_long".to_string());
        t1.name = "3.175mm 1FL Long".to_string();
        t1.geometry = CutterGeometry::FlatEndmill {
            diameter_mm: 3.175,
            flutes: 1,
            flute_length_mm: 25.0,
            shank_diameter_mm: 3.175,
            overall_length_mm: 55.0,
        };
        t1.stickout_length_mm = 30.0;
        t1.presets.clear();
        project.tools = vec![t1.clone()];

        let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(80.0),
            depth_y: ParamLength::from_mm(60.0),
            height_z: ParamLength::from_mm(25.0),
            xy_align: Default::default(),
            z_align: Default::default(),
        };
        let mut op = Operation::new("op_0", "Hazard Pocket", OperationKind::Pocket2D);
        op.tool_id = Some(t1.id);
        op.passes.multiple_depths = true;
        op.passes.max_stepdown = ParamLength::from_mm(6.0);
        op.feed_overrides.spindle_rpm = Some(12_000.0);
        op.feed_overrides.cutting_feed_mm_min = Some(900.0);
        op.feed_overrides.stepdown_mm = Some(6.0);
        op.feed_overrides.stepover_mm = Some(2.0);
        setup.operations = vec![op];
        project.setups = vec![setup];

        let tools = ToolLibrary::default();
        let cache = ToolpathCache::new(16);
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 420.0));

        let run = |events: Vec<egui::Event>| -> (Vec<(String, egui::Rect)>, Option<DiagnosticsPanelAction>) {
            let mut act = None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        act = show_diagnostics_panel(
                            ui,
                            &project,
                            0,
                            &tools,
                            &cache,
                            0,
                            None,
                            Some(&machine),
                            None,
                            &[],
                        );
                    });
                },
            );
            out.textures_delta.clear();
            let mut rects = Vec::new();
            fn visit(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
                match shape {
                    egui::Shape::Text(t) => {
                        out.push((t.galley.text().to_owned(), t.visual_bounding_rect()));
                    }
                    egui::Shape::Vec(v) => {
                        for s in v {
                            visit(s, out);
                        }
                    }
                    _ => {}
                }
            }
            for cs in &out.shapes {
                visit(&cs.shape, &mut rects);
            }
            (rects, act)
        };

        let _ = run(Vec::new());
        let (rects, _) = run(Vec::new());
        assert!(
            rects
                .iter()
                .any(|(t, _)| t == "Machinability & Tool Safety"),
            "Diagnostics panel must render Machinability & Tool Safety heading"
        );
        assert!(
            rects.iter().any(|(t, _)| t == "CRIT"),
            "Diagnostics machinability table must render CRIT status badge"
        );

        // Clicking operation name routes to FocusOperation
        let op_pos = rects
            .iter()
            .find(|(t, _)| t == "Hazard Pocket")
            .expect("Operation row must render 'Hazard Pocket'")
            .1
            .center();
        let (_, focus_act) = run(vec![
            egui::Event::PointerMoved(op_pos),
            egui::Event::PointerButton {
                pos: op_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos: op_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        assert_eq!(
            focus_act,
            Some(DiagnosticsPanelAction::FocusOperation {
                setup_idx: 0,
                op_idx: 0
            })
        );

        // Clicking Apply Fix emits ApplyMachinabilityFix
        let fix_pos = rects
            .iter()
            .find(|(t, _)| t == "Apply Fix")
            .expect("Hazardous operation row must render 'Apply Fix' button")
            .1
            .center();
        let (_, fix_act) = run(vec![
            egui::Event::PointerMoved(fix_pos),
            egui::Event::PointerButton {
                pos: fix_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos: fix_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        assert!(
            matches!(
                fix_act,
                Some(DiagnosticsPanelAction::ApplyMachinabilityFix {
                    setup_idx: 0,
                    op_idx: 0,
                    ..
                })
            ),
            "Clicking Apply Fix must emit ApplyMachinabilityFix; got {fix_act:?}"
        );
    }
}
