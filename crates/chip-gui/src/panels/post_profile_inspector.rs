//! First-class **Post-Processor Profile** document tab UI (`[P]`) rendered directly inside
//! `egui::CentralPanel` with a collapsible read-only Library sidebar and copy-on-write built-in
//! auto-forking on first edit (`p64-m2`).

use std::path::PathBuf;

use chip_cam::RotaryUnwindMode;
use chip_post::{
    ArcCenterMode, CommentStyle, LineNumberConfig, PostProfile, PostProfileSource, PostUnits,
    SwapAxisTarget, ToolChangeMode, allocate_unique_custom_post_id,
};

use crate::{
    app::machine_post_tabs::PostEditorTab,
    panels::machine_manager::BUILTIN_AUTO_FORK_BANNER,
    theme::ThemeTokens,
    widgets::{
        BadgeTone, BannerKind, InlineCloneAction, badge_pill, callout_banner, danger_button,
        grid_row, inline_banner, inline_clone_bar, inspector_grid, inspector_tab_bar,
        primary_button, search_input, split_pane_layout,
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PostProfileTab {
    #[default]
    GeneralFormat,
    ArcsCyclesComp,
    TemplatesBlocks,
    Rotary,
}

/// Read-only context passed from [`crate::app::ChipCutterApp`] to [`show_post_editor_tab_ui`].
pub struct PostEditorPanelCtx<'a> {
    pub library_profiles: &'a [PostProfile],
    pub active_setup_post_id: &'a str,
}

/// Actions emitted by [`show_post_editor_tab_ui`] back to [`crate::app::ChipCutterApp`].
#[derive(Debug, Default)]
pub struct PostEditorPanelActions {
    /// True when any editable post-processor parameter changed in this frame.
    pub edited: bool,
    /// Save the active document tab (`Ctrl+S` / `Save`).
    pub save_clicked: bool,
    /// Save the active document tab to a portable `.post.toml` path (`Save As...`).
    pub save_as_clicked: bool,
    /// Open or focus another profile from the collapsible read-only Library sidebar.
    pub open_library_post_id: Option<String>,
    /// Explicit inline clone confirmation `(new_id, new_name)`.
    pub clone_confirmed: Option<(String, String)>,
    /// Import a `.post.toml` file into the user library.
    pub import_file_path: Option<PathBuf>,
    /// Delete the current custom post profile from user config space.
    pub delete_custom_clicked: bool,
    /// Assign this post-processor profile ID to the active Setup.
    pub select_setup_post_id: Option<String>,
}

/// Renders a single **Post-Processor Profile** document tab (`[P]`) directly inside `CentralPanel`
/// with a collapsible read-only Library sidebar and copy-on-write built-in auto-forking.
pub fn show_post_editor_tab_ui(
    ui: &mut egui::Ui,
    tab: &mut PostEditorTab,
    ctx_data: PostEditorPanelCtx<'_>,
) -> PostEditorPanelActions {
    let mut actions = PostEditorPanelActions::default();
    let tok = ThemeTokens::from_ui(ui);
    let is_builtin = tab.is_builtin_readonly_view || tab.profile.is_builtin;
    let selected_id = tab.profile.id.clone();
    let selected_name = tab.profile.name.clone();

    // ── Top Document Action Toolbar ──────────────────────────────────────────
    ui.horizontal_wrapped(|ui| {
        let sidebar_lbl = if tab.sidebar_open {
            "Hide Library"
        } else {
            "Show Library"
        };
        if ui
            .button(sidebar_lbl)
            .on_hover_text("Toggle the collapsible read-only Post-Processor Library sidebar")
            .clicked()
        {
            tab.sidebar_open = !tab.sidebar_open;
        }

        ui.separator();

        if ui
            .add_enabled(!is_builtin, egui::Button::new("Save (Ctrl+S)"))
            .on_hover_text("Save this post-processor profile to disk or your user library")
            .on_disabled_hover_text("Edit any parameter to auto-fork a custom copy first")
            .clicked()
        {
            actions.save_clicked = true;
        }
        if primary_button(ui, "Save As (.post.toml)...")
            .on_hover_text("Save this post-processor profile as a portable .post.toml file")
            .clicked()
        {
            actions.save_as_clicked = true;
        }
        if ui
            .button("Clone to Custom .post.toml")
            .on_hover_text(
                "Create an editable, upgrade-safe copy in your user config folder (~/.config/chipcutter/posts/)",
            )
            .clicked()
        {
            let existing: Vec<String> = ctx_data
                .library_profiles
                .iter()
                .map(|p| p.id.clone())
                .collect();
            tab.clone_state.open_with(
                allocate_unique_custom_post_id(&selected_id, &existing),
                format!("{selected_name} (Custom)"),
            );
        }
        if ui
            .button("Import .post.toml...")
            .on_hover_text("Import a custom .post.toml file into user configuration")
            .clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("ChipCutter Post Profile", &["toml"])
                .pick_file()
        {
            actions.import_file_path = Some(path);
        }

        ui.separator();

        let is_active = selected_id.eq_ignore_ascii_case(ctx_data.active_setup_post_id);
        if ui
            .add_enabled(!is_active, egui::Button::new("Use in Active Setup"))
            .on_hover_text("Assign this post profile to the active Setup")
            .clicked()
        {
            actions.select_setup_post_id = Some(selected_id.clone());
            tab.status_banner = Some((
                false,
                format!("Active Setup post profile set to '{selected_name}'."),
            ));
        }

        let can_delete_user = !is_builtin
            && tab.file_path.is_none()
            && ctx_data.library_profiles.iter().any(|p| {
                !p.is_builtin
                    && p.source == PostProfileSource::UserConfig
                    && p.id.eq_ignore_ascii_case(&selected_id)
            });
        let del_tip = if is_builtin {
            "Built-in post profiles are strictly read-only and cannot be deleted."
        } else if !can_delete_user {
            "Only custom profiles saved in your user config folder can be deleted here."
        } else {
            "Delete this custom .post.toml from your user configuration folder"
        };
        let del_clicked = ui
            .add_enabled_ui(can_delete_user, |ui| {
                danger_button(ui, "Delete Custom")
                    .on_hover_text(del_tip)
                    .on_disabled_hover_text(del_tip)
                    .clicked()
            })
            .inner;
        if del_clicked {
            actions.delete_custom_clicked = true;
        }
    });

    // Inline Clone prompt
    if tab.clone_state.open {
        ui.add_space(4.0);
        if let InlineCloneAction::Confirm { id, name } =
            inline_clone_bar(ui, &mut tab.clone_state, "Post Profile")
        {
            actions.clone_confirmed = Some((id, name));
        }
    }

    if let Some((is_err, msg)) = &tab.status_banner {
        ui.add_space(4.0);
        inline_banner(
            ui,
            if *is_err {
                BannerKind::Error
            } else {
                BannerKind::Info
            },
            msg,
        );
    }

    ui.separator();

    // ── Document Header Strip (Kind Badge + Path + Built-In Auto-Fork Banner) ─
    ui.horizontal_wrapped(|ui| {
        badge_pill(ui, "[P]", BadgeTone::Accent);
        ui.strong(&tab.profile.name);
        ui.weak(format!("({})", tab.profile.id));
        if let Some(p) = &tab.file_path {
            badge_pill(ui, &format!("[File: {}]", p.display()), BadgeTone::Info);
        } else if is_builtin {
            badge_pill(ui, "[Built-in Preset]", BadgeTone::Neutral);
        } else {
            badge_pill(ui, "[Custom]", BadgeTone::Clean);
        }
        if tab.dirty {
            badge_pill(ui, "Unsaved *", BadgeTone::Dirty);
        }
    });

    if is_builtin {
        ui.add_space(4.0);
        callout_banner(ui, BannerKind::Info, None, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(tok.info_fg, BUILTIN_AUTO_FORK_BANNER);
            });
        });
    }

    ui.add_space(4.0);

    // ── Main Content: Optional Collapsible Library Sidebar + Single-Document Editor ─
    let list_rows: Vec<PostProfileSearchRow> = ctx_data
        .library_profiles
        .iter()
        .enumerate()
        .map(|(idx, p)| {
            let mut badges = match p.source {
                PostProfileSource::BuiltIn => "[Built-In]".to_string(),
                PostProfileSource::UserConfig => "[Custom]".to_string(),
                PostProfileSource::ProjectOrBundle => "[Project]".to_string(),
                PostProfileSource::ExplicitFile => "[File]".to_string(),
            };
            if p.id.eq_ignore_ascii_case(ctx_data.active_setup_post_id) {
                badges.push_str("  [Active]");
            }
            let rotary_tag = if p.rotary.enabled {
                format!("4-Axis ({})", p.rotary.axis_letter)
            } else {
                "3-Axis".to_string()
            };
            let label = format!(
                "{}\n{}  |  {} ({})  |  .{}  |  {}  |  {}",
                p.name,
                badges,
                p.units.g_code(),
                p.units.unit_suffix(),
                p.extension,
                p.tool_change_mode.label(),
                rotary_tag
            );
            let dialect_lc = label.to_ascii_lowercase();
            PostProfileSearchRow {
                idx,
                id: p.id.clone(),
                label,
                name_lc: p.name.to_ascii_lowercase(),
                id_lc: p.id.to_ascii_lowercase(),
                description_lc: p.description.to_ascii_lowercase(),
                dialect_lc,
            }
        })
        .collect();

    let body_h = ui.available_height().max(240.0);
    let body_w = ui.available_width().max(480.0);

    ui.allocate_ui_with_layout(
        egui::vec2(body_w, body_h),
        egui::Layout::top_down(egui::Align::LEFT),
        |ui| {
            if tab.sidebar_open {
                let mut search_query = std::mem::take(&mut tab.search_query);
                let current_id = tab.profile.id.clone();
                let (picked_id, ()) = split_pane_layout(
                    ui,
                    "post_tab_split",
                    285.0,
                    220.0,
                    |left| {
                        render_post_library_sidebar(
                            left,
                            &list_rows,
                            &mut search_query,
                            &current_id,
                        )
                    },
                    |right| {
                        render_single_post_editor_body(right, tab, &mut actions);
                    },
                );
                tab.search_query = search_query;
                if let Some(pid) = picked_id
                    && !pid.eq_ignore_ascii_case(&tab.profile.id)
                {
                    actions.open_library_post_id = Some(pid);
                }
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("post_tab_editor_only_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        render_single_post_editor_body(ui, tab, &mut actions);
                    });
            }
        },
    );

    actions
}

fn render_post_library_sidebar(
    ui: &mut egui::Ui,
    list_rows: &[PostProfileSearchRow],
    search_query: &mut String,
    current_id: &str,
) -> Option<String> {
    let pre_q = search_query.trim().to_ascii_lowercase();
    let pre_count = list_rows.iter().filter(|r| r.matches(&pre_q)).count();
    let heading = if pre_q.is_empty() {
        format!("Post Library ({})", list_rows.len())
    } else {
        format!("Post Library ({pre_count} / {})", list_rows.len())
    };
    ui.heading(heading);
    ui.weak("Read-only roster — click to open in its own tab.");
    ui.add_space(4.0);
    search_input(
        ui,
        search_query,
        "Filter post profiles...",
        (ui.available_width() - 12.0).max(120.0),
    );
    ui.add_space(4.0);
    let q = search_query.trim().to_ascii_lowercase();
    let mut picked = None;
    let mut shown_count = 0usize;
    for row in list_rows {
        if !row.matches(&q) {
            continue;
        }
        shown_count += 1;
        let selected = row.id.eq_ignore_ascii_case(current_id);
        if ui
            .selectable_label(selected, &row.label)
            .on_hover_text("Open or focus this post-processor dialect in a workspace document tab")
            .clicked()
        {
            picked = Some(row.id.clone());
        }
    }
    if shown_count == 0 {
        ui.add_space(6.0);
        ui.weak("No matching post profiles.");
        if ui
            .small_button("Clear filter")
            .on_hover_text("Reset the post profile filter to show all profiles")
            .clicked()
        {
            search_query.clear();
        }
    }
    picked
}

fn render_single_post_editor_body(
    right: &mut egui::Ui,
    tab: &mut PostEditorTab,
    actions: &mut PostEditorPanelActions,
) {
    inspector_tab_bar(
        right,
        &mut tab.active_sub_tab,
        &[
            (PostProfileTab::GeneralFormat, "General & Format"),
            (PostProfileTab::ArcsCyclesComp, "Arcs, Cycles & Comp"),
            (PostProfileTab::TemplatesBlocks, "Headers & Footers"),
            (PostProfileTab::Rotary, "4th-Axis Rotary"),
        ],
    );
    right.separator();

    let mut dirty = false;
    let prof = &mut tab.profile;
    match tab.active_sub_tab {
        PostProfileTab::GeneralFormat => {
            dirty |= show_general_format_tab(right, prof);
        }
        PostProfileTab::ArcsCyclesComp => {
            dirty |= show_arcs_cycles_comp_tab(right, prof);
        }
        PostProfileTab::TemplatesBlocks => {
            dirty |= show_templates_blocks_tab(right, prof);
        }
        PostProfileTab::Rotary => {
            dirty |= show_rotary_post_tab(right, prof);
        }
    }
    if dirty {
        actions.edited = true;
    }
}

fn show_general_format_tab(ui: &mut egui::Ui, p: &mut PostProfile) -> bool {
    let mut dirty = false;
    inspector_grid(ui, "post_general_grid", |ui| {
        grid_row(ui, "Profile ID", None, |ui| {
            ui.monospace(&p.id);
        });

        grid_row(
            ui,
            "Display Name",
            Some("Human-readable post-processor profile name"),
            |ui| {
                dirty |= ui
                    .add(egui::TextEdit::singleline(&mut p.name).id_salt("post_display_name_edit"))
                    .on_hover_text("Human-readable post-processor profile name")
                    .changed();
            },
        );

        grid_row(
            ui,
            "Description",
            Some("Notes describing this controller dialect"),
            |ui| {
                dirty |= ui
                    .add(
                        egui::TextEdit::multiline(&mut p.description)
                            .desired_rows(2)
                            .desired_width(280.0),
                    )
                    .on_hover_text("Notes describing this controller dialect")
                    .changed();
            },
        );

        grid_row(
            ui,
            "File Extension",
            Some("Output G-code extension without leading dot (e.g., nc, ngc, tap)"),
            |ui| {
                dirty |= ui
                    .add(egui::TextEdit::singleline(&mut p.extension).desired_width(90.0))
                    .on_hover_text(
                        "Output G-code extension without leading dot (e.g., nc, ngc, tap)",
                    )
                    .changed();
            },
        );

        grid_row(ui, "Output Units", None, |ui| {
            egui::ComboBox::from_id_salt("post_units_cb")
                .selected_text(format!("{} ({})", p.units.g_code(), p.units.unit_suffix()))
                .show_ui(ui, |ui| {
                    for u in [PostUnits::Mm, PostUnits::Inch] {
                        dirty |= ui
                            .selectable_value(
                                &mut p.units,
                                u,
                                format!("{} ({})", u.g_code(), u.unit_suffix()),
                            )
                            .changed();
                    }
                });
        });

        grid_row(ui, "Decimals (Coord / Feed / RPM)", None, |ui| {
            dirty |= ui
                .add(
                    egui::DragValue::new(&mut p.coord_decimals)
                        .range(1..=6)
                        .prefix("XYZ "),
                )
                .on_hover_text("Coordinate decimal places (typically 3 for mm, 4 for inch)")
                .changed();
            dirty |= ui
                .add(
                    egui::DragValue::new(&mut p.feed_decimals)
                        .range(0..=4)
                        .prefix("F "),
                )
                .on_hover_text("Feedrate decimal places")
                .changed();
            dirty |= ui
                .add(
                    egui::DragValue::new(&mut p.spindle_decimals)
                        .range(0..=2)
                        .prefix("S "),
                )
                .on_hover_text("Spindle RPM decimal places")
                .changed();
        });

        grid_row(ui, "Trailing Zeros", None, |ui| {
            dirty |= ui
                .checkbox(&mut p.suppress_trailing_zeros, "Suppress trailing zeros")
                .on_hover_text("Format 10.500 as 10.5 to keep lines compact")
                .changed();
        });

        grid_row(ui, "Line Numbers (N#)", None, |ui| {
            let mut enabled = p.line_numbers.is_some();
            if ui.checkbox(&mut enabled, "Emit N-blocks").changed() {
                p.line_numbers = enabled.then_some(LineNumberConfig {
                    start: 10,
                    increment: 10,
                });
                dirty = true;
            }
            if let Some(ln) = &mut p.line_numbers {
                dirty |= ui
                    .add(
                        egui::DragValue::new(&mut ln.start)
                            .range(1..=10_000)
                            .prefix("Start "),
                    )
                    .changed();
                dirty |= ui
                    .add(
                        egui::DragValue::new(&mut ln.increment)
                            .range(1..=1_000)
                            .prefix("Step "),
                    )
                    .changed();
            }
        });

        grid_row(ui, "Max Line Length", None, |ui| {
            let mut has_limit = p.max_line_length.is_some();
            if ui.checkbox(&mut has_limit, "Enforce").changed() {
                p.max_line_length = has_limit.then_some(80);
                dirty = true;
            }
            if let Some(lim) = &mut p.max_line_length {
                dirty |= ui
                    .add(egui::DragValue::new(lim).range(32..=512).suffix(" chars"))
                    .on_hover_text(
                        "Maximum characters per emitted G-code line (GRBL 1.1 requires <= 80)",
                    )
                    .changed();
            }
        });

        grid_row(ui, "Comment Style", None, |ui| {
            egui::ComboBox::from_id_salt("post_comment_style_cb")
                .selected_text(p.comment_style.label())
                .show_ui(ui, |ui| {
                    for st in CommentStyle::ALL {
                        dirty |= ui
                            .selectable_value(&mut p.comment_style, st, st.label())
                            .changed();
                    }
                });
        });

        grid_row(ui, "Path Blend (G64 P)", None, |ui| {
            let mut has_blend = p.path_blend_tol_mm.is_some();
            if ui.checkbox(&mut has_blend, "Emit G64 P").changed() {
                p.path_blend_tol_mm = has_blend.then_some(0.05);
                dirty = true;
            }
            if let Some(tol) = &mut p.path_blend_tol_mm {
                dirty |= ui
                    .add(
                        egui::DragValue::new(tol)
                            .speed(0.005)
                            .range(0.001..=5.0)
                            .fixed_decimals(3)
                            .suffix(" mm"),
                    )
                    .changed();
            }
        });

        grid_row(ui, "Kinematics (Sim Fallback)", None, |ui| {
            dirty |= ui
                .add(
                    egui::DragValue::new(&mut p.rapid_rate_mm_min)
                        .speed(50.0)
                        .range(100.0..=50_000.0)
                        .prefix("G0 ")
                        .suffix(" mm/m"),
                )
                .changed();
            dirty |= ui
                .add(
                    egui::DragValue::new(&mut p.accel_mm_s2)
                        .speed(10.0)
                        .range(10.0..=20_000.0)
                        .prefix("Acc ")
                        .suffix(" mm/s2"),
                )
                .changed();
            dirty |= ui
                .add(
                    egui::DragValue::new(&mut p.tool_change_time_sec)
                        .speed(0.5)
                        .range(0.0..=300.0)
                        .prefix("ATC ")
                        .suffix(" s"),
                )
                .changed();
        });
    });
    dirty
}

fn show_arcs_cycles_comp_tab(ui: &mut egui::Ui, p: &mut PostProfile) -> bool {
    let mut dirty = false;
    inspector_grid(ui, "post_arcs_cycles_grid", |ui| {
        grid_row(ui, "Arc Center Mode", None, |ui| {
            egui::ComboBox::from_id_salt("post_arc_mode_cb")
                .selected_text(p.arc_center_mode.label())
                .show_ui(ui, |ui| {
                    for mode in ArcCenterMode::ALL {
                        dirty |= ui
                            .selectable_value(&mut p.arc_center_mode, mode, mode.label())
                            .changed();
                    }
                });
        });

        grid_row(
            ui,
            "Max Arc Sweep",
            Some(
                "Split arcs larger than this angular sweep (90 deg for quadrant splitting, 180/360 for full circles)",
            ),
            |ui| {
                dirty |= ui
                    .add(
                        egui::DragValue::new(&mut p.max_arc_sweep_deg)
                            .speed(1.0)
                            .range(15.0..=360.0)
                            .suffix(" deg"),
                    )
                    .on_hover_text("Split arcs larger than this angular sweep (90 deg for quadrant splitting, 180/360 for full circles)")
                    .changed();
            },
        );

        grid_row(ui, "Helical Arcs", None, |ui| {
            dirty |= ui
                .checkbox(&mut p.allow_helical_arcs, "Allow helical G2/G3 with Z")
                .changed();
            if !p.allow_helical_arcs {
                dirty |= ui
                    .add(
                        egui::DragValue::new(&mut p.helical_linearize_tol_mm)
                            .speed(0.002)
                            .range(0.001..=0.5)
                            .fixed_decimals(3)
                            .prefix("Tol ")
                            .suffix(" mm"),
                    )
                    .changed();
            }
        });

        grid_row(ui, "Drill Cycles (G81/G83/G73)", None, |ui| {
            dirty |= ui
                .checkbox(
                    &mut p.expand_drill_cycles,
                    "Expand canned drill cycles into G0/G1 moves",
                )
                .on_hover_text(
                    "Enable for controllers without native G81/G82/G83/G73 support (such as GRBL 1.1)",
                )
                .changed();
        });

        grid_row(ui, "Tool Change Mode", None, |ui| {
            egui::ComboBox::from_id_salt("post_tc_mode_cb")
                .selected_text(p.tool_change_mode.label())
                .show_ui(ui, |ui| {
                    for mode in ToolChangeMode::ALL {
                        dirty |= ui
                            .selectable_value(&mut p.tool_change_mode, mode, mode.label())
                            .changed();
                    }
                });
        });

        grid_row(ui, "WCS & Offsets", None, |ui| {
            ui.vertical(|ui| {
                dirty |= ui
                    .checkbox(&mut p.emit_wcs_code, "Emit WCS code (G54..G59)")
                    .changed();
                dirty |= ui
                    .checkbox(
                        &mut p.allow_extended_wcs,
                        "Allow extended WCS (G59.1..G59.3)",
                    )
                    .changed();
                dirty |= ui
                    .checkbox(
                        &mut p.use_g43_length_offset,
                        "Emit G43 H# tool length offset",
                    )
                    .changed();
                dirty |= ui
                    .checkbox(
                        &mut p.use_cutter_comp_g41_g42,
                        "Emit G41/G42 D# wear cutter compensation",
                    )
                    .changed();
                dirty |= ui
                    .checkbox(
                        &mut p.safe_home_z_on_end,
                        "Retract to safe home Z on program end",
                    )
                    .changed();
            });
        });
    });
    dirty
}

fn show_templates_blocks_tab(ui: &mut egui::Ui, p: &mut PostProfile) -> bool {
    let mut dirty = false;
    for (id_salt, label, lines) in [
        (
            "post_tpl_prog_hdr",
            "Program Header (one block per line):",
            &mut p.program_header,
        ),
        (
            "post_tpl_op_hdr",
            "Operation Header:",
            &mut p.operation_header,
        ),
        (
            "post_tpl_tc_blk",
            "Tool Change Block:",
            &mut p.tool_change_block,
        ),
        (
            "post_tpl_spindle",
            "Spindle Start Block:",
            &mut p.spindle_start_block,
        ),
        (
            "post_tpl_op_ftr",
            "Operation Footer:",
            &mut p.operation_footer,
        ),
        (
            "post_tpl_prog_ftr",
            "Program Footer:",
            &mut p.program_footer,
        ),
    ] {
        ui.label(label);
        let mut buf = lines.join("\n");
        if ui
            .add(
                egui::TextEdit::multiline(&mut buf)
                    .id_salt(id_salt)
                    .font(egui::TextStyle::Monospace)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY),
            )
            .changed()
        {
            *lines = buf
                .lines()
                .map(|s| s.trim_end().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            dirty = true;
        }
        ui.add_space(4.0);
    }
    dirty
}

fn show_rotary_post_tab(ui: &mut egui::Ui, p: &mut PostProfile) -> bool {
    let mut dirty = false;
    let r = &mut p.rotary;
    inspector_grid(ui, "post_rotary_grid", |ui| {
        grid_row(ui, "Rotary Output", None, |ui| {
            dirty |= ui
                .checkbox(&mut r.enabled, "Enable 4th-axis rotary output ([rotary])")
                .changed();
        });

        grid_row(ui, "Axis Letter", None, |ui| {
            egui::ComboBox::from_id_salt("post_rotary_axis_cb")
                .selected_text(format!("{}", r.axis_letter))
                .show_ui(ui, |ui| {
                    for ch in ['A', 'B', 'C'] {
                        dirty |= ui
                            .selectable_value(&mut r.axis_letter, ch, format!("{ch}-Axis"))
                            .changed();
                    }
                });
        });

        grid_row(ui, "Angle Decimals", None, |ui| {
            dirty |= ui
                .add(egui::DragValue::new(&mut r.angle_decimals).range(1..=5))
                .changed();
        });

        grid_row(ui, "Inverse Time Feed (G93)", None, |ui| {
            ui.vertical(|ui| {
                dirty |= ui
                    .checkbox(
                        &mut r.supports_g93_inverse_time,
                        "Controller supports G93 inverse-time feed",
                    )
                    .changed();
                dirty |= ui
                    .checkbox(
                        &mut r.use_g93_for_simultaneous,
                        "Use G93 for simultaneous 4-axis moves",
                    )
                    .changed();
            });
        });

        grid_row(ui, "Max Rotary Feed", None, |ui| {
            dirty |= ui
                .add(
                    egui::DragValue::new(&mut r.max_rotary_feed_deg_min)
                        .speed(60.0)
                        .range(60.0..=100_000.0)
                        .suffix(" deg/min"),
                )
                .changed();
        });

        grid_row(ui, "Unwind Mode", None, |ui| {
            egui::ComboBox::from_id_salt("post_rotary_unwind_cb")
                .selected_text(r.unwind_mode.label())
                .show_ui(ui, |ui| {
                    for mode in RotaryUnwindMode::ALL {
                        dirty |= ui
                            .selectable_value(&mut r.unwind_mode, mode, mode.label())
                            .changed();
                    }
                });
        });

        grid_row(ui, "Swapped Linear Axis", None, |ui| {
            let swap_lbl = match r.swap_linear_axis {
                None => "None (Native 4th Axis)",
                Some(SwapAxisTarget::ReplaceY) => "Replace Y Axis (Rotary Wrap)",
                Some(SwapAxisTarget::ReplaceX) => "Replace X Axis (Rotary Wrap)",
            };
            egui::ComboBox::from_id_salt("post_rotary_swap_cb")
                .selected_text(swap_lbl)
                .show_ui(ui, |ui| {
                    dirty |= ui
                        .selectable_value(&mut r.swap_linear_axis, None, "None (Native 4th Axis)")
                        .changed();
                    dirty |= ui
                        .selectable_value(
                            &mut r.swap_linear_axis,
                            Some(SwapAxisTarget::ReplaceY),
                            "Replace Y Axis (Rotary Wrap)",
                        )
                        .changed();
                    dirty |= ui
                        .selectable_value(
                            &mut r.swap_linear_axis,
                            Some(SwapAxisTarget::ReplaceX),
                            "Replace X Axis (Rotary Wrap)",
                        )
                        .changed();
                });
        });
    });
    dirty
}

struct PostProfileSearchRow {
    #[allow(dead_code)]
    idx: usize,
    id: String,
    label: String,
    name_lc: String,
    id_lc: String,
    description_lc: String,
    dialect_lc: String,
}

impl PostProfileSearchRow {
    fn matches(&self, query_lc: &str) -> bool {
        query_lc.is_empty()
            || self.name_lc.contains(query_lc)
            || self.id_lc.contains(query_lc)
            || self.description_lc.contains(query_lc)
            || self.dialect_lc.contains(query_lc)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_post::{PostProfileSource, builtin_post_profiles};

    use super::{PostEditorPanelCtx, PostProfileTab, show_post_editor_tab_ui};
    use crate::app::machine_post_tabs::PostEditorTab;

    fn find_text(shape: &egui::Shape, needle: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == needle => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            egui::Shape::Vec(v) => v.iter().find_map(|s| find_text(s, needle)),
            _ => None,
        }
    }

    fn find_list_row_center(shape: &egui::Shape, profile_name: &str) -> Option<egui::Pos2> {
        let prefix = format!("{profile_name}\n");
        match shape {
            egui::Shape::Text(t) if t.galley.text().starts_with(&prefix) => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            egui::Shape::Vec(v) => v.iter().find_map(|s| find_list_row_center(s, profile_name)),
            _ => None,
        }
    }

    fn click(pt: egui::Pos2) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pt),
            egui::Event::PointerButton {
                pos: pt,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos: pt,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    #[test]
    fn post_editor_tab_auto_forks_builtin_and_filters_library_sidebar() {
        let profiles = builtin_post_profiles();
        let grbl = profiles.iter().find(|p| p.id == "grbl").unwrap().clone();
        let linuxcnc = profiles
            .iter()
            .find(|p| p.id == "linuxcnc")
            .unwrap()
            .clone();

        let mut tab = PostEditorTab::from_profile(grbl.clone(), None, None);
        assert!(tab.is_builtin_readonly_view);
        assert!(!tab.is_dirty());

        let ctx = egui::Context::default();
        let run = |events: Vec<egui::Event>, tab: &mut PostEditorTab| {
            let mut act = None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1024.0, 760.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    act = Some(show_post_editor_tab_ui(
                        ui,
                        tab,
                        PostEditorPanelCtx {
                            library_profiles: &profiles,
                            active_setup_post_id: "grbl",
                        },
                    ));
                },
            );
            out.textures_delta.clear();
            (out, act.unwrap())
        };

        // 1. Read-only banner and both library rows render
        let _ = run(vec![], &mut tab);
        let (out1, _) = run(vec![], &mut tab);
        assert!(
            out1.shapes
                .iter()
                .any(|cs| find_text(&cs.shape, super::BUILTIN_AUTO_FORK_BANNER).is_some())
        );
        assert!(
            out1.shapes
                .iter()
                .any(|cs| find_list_row_center(&cs.shape, &linuxcnc.name).is_some())
        );

        // 2. Filtering library sidebar isolates LinuxCNC and clicking emits open_library_post_id
        tab.search_query = "LINUXCNC".to_string();
        let (out_f, _) = run(vec![], &mut tab);
        assert!(
            !out_f
                .shapes
                .iter()
                .any(|cs| find_list_row_center(&cs.shape, &grbl.name).is_some())
        );
        let linux_pt = out_f
            .shapes
            .iter()
            .find_map(|cs| find_list_row_center(&cs.shape, &linuxcnc.name))
            .expect("matching LinuxCNC row must render");
        let (_, act_open) = run(click(linux_pt), &mut tab);
        assert_eq!(act_open.open_library_post_id.as_deref(), Some("linuxcnc"));
        tab.search_query.clear();

        // 3. First edit on built-in tab toggles expand_drill_cycles and auto-forks via commit_edit
        tab.active_sub_tab = PostProfileTab::ArcsCyclesComp;
        let orig_expand = tab.profile.expand_drill_cycles;
        let before = tab.profile.clone();
        let (out2, _) = run(vec![], &mut tab);
        let expand_pt = out2
            .shapes
            .iter()
            .find_map(|cs| find_text(&cs.shape, "Expand canned drill cycles into G0/G1 moves"))
            .expect("expand_drill_cycles checkbox must render");
        let (_, act_edit) = run(click(expand_pt), &mut tab);
        assert!(act_edit.edited);
        let existing_ids: Vec<String> = profiles.iter().map(|p| p.id.clone()).collect();
        tab.commit_edit("Edit Post", before, &existing_ids);
        assert!(!tab.is_builtin_readonly_view);
        assert!(!tab.profile.is_builtin);
        assert_eq!(tab.profile.source, PostProfileSource::UserConfig);
        assert_ne!(tab.profile.id, "grbl");
        assert!(tab.is_dirty());
        assert_eq!(tab.profile.expand_drill_cycles, !orig_expand);
        // Original built-in snapshot remains unmodified
        assert!(grbl.is_builtin);
        assert_eq!(grbl.expand_drill_cycles, orig_expand);
    }
}
