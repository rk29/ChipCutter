use std::path::PathBuf;

use chip_cam::RotaryUnwindMode;
use chip_post::{
    ArcCenterMode, CommentStyle, LineNumberConfig, PostProfile, PostProfileCommand,
    PostProfileError, PostProfileOutcome, PostProfileSession, PostProfileSource, PostUnits,
    SwapAxisTarget, ToolChangeMode, allocate_unique_custom_post_id, export_post_profile_to_path,
    user_post_profiles_dir,
};

use crate::widgets::{
    BannerKind, InlineCloneAction, InlineCloneState, ModalShell, callout_banner, danger_button,
    grid_row, inline_banner, inline_clone_bar, inspector_grid, inspector_tab_bar,
    modal_body_height, modal_footer, read_only_builtin_banner, search_input, split_pane_layout,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PostProfileTab {
    #[default]
    GeneralFormat,
    ArcsCyclesComp,
    TemplatesBlocks,
    Rotary,
}

/// Actions emitted by [`PostProfileInspectorModalState::show`] back to [`crate::app::ChipCutterApp`].
#[derive(Debug, Default)]
pub struct PostProfileInspectorActions {
    /// Assign this post-processor profile ID to the active Setup (with Undo).
    pub select_setup_post_id: Option<String>,
    /// True whenever a custom profile was cloned, edited, imported, or deleted.
    pub profiles_modified: bool,
}

/// Persistent UI state for the **Post Profile Inspector / Customizer** modal (`M89`).
///
/// Built-in profiles (`grbl`, `grblhal_atc`, `linuxcnc`, etc.) are strictly read-only;
/// cloning saves an upgrade-safe custom `.post.toml` into `dirs::config_dir()/chipcutter/posts/`.
#[derive(Debug, Default)]
pub struct PostProfileInspectorModalState {
    pub open: bool,
    pub selected_idx: usize,
    pub tab: PostProfileTab,
    pub clone_state: InlineCloneState,
    pub status_banner: Option<(bool, String)>,
    pub search_query: String,
    pub custom_save_dir: Option<PathBuf>,
}

impl PostProfileInspectorModalState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn open_selecting(&mut self, profiles: &[PostProfile], post_id: &str) {
        self.open = true;
        self.clone_state.close();
        if let Some(idx) = profiles
            .iter()
            .position(|p| p.id.eq_ignore_ascii_case(post_id))
        {
            self.selected_idx = idx;
        } else if self.selected_idx >= profiles.len() {
            self.selected_idx = 0;
        }
    }

    fn post_session(&self, profiles: &[PostProfile]) -> PostProfileSession {
        match self.custom_save_dir.clone().or_else(user_post_profiles_dir) {
            Some(dir) => PostProfileSession::with_user_dir(profiles.to_vec(), dir),
            None => PostProfileSession::in_memory(profiles.to_vec()),
        }
    }

    fn execute_post_cmd(
        &self,
        profiles: &mut Vec<PostProfile>,
        cmd: PostProfileCommand,
    ) -> Result<PostProfileOutcome, PostProfileError> {
        let mut session = self.post_session(profiles);
        let outcome = session.execute(cmd)?;
        *profiles = session.profiles().to_vec();
        Ok(outcome)
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        profiles: &mut Vec<PostProfile>,
        active_setup_post_id: &str,
        logs: &mut Vec<String>,
    ) -> PostProfileInspectorActions {
        let mut actions = PostProfileInspectorActions::default();
        if !self.open || profiles.is_empty() {
            return actions;
        }
        if self.selected_idx >= profiles.len() {
            self.selected_idx = 0;
        }

        let mut keep_open = self.open;
        let mut close_clicked = false;
        let tok = crate::theme::ThemeTokens::from_ctx(ctx);

        let _ = ModalShell::new(
            "chipcutter_post_profile_inspector_modal",
            "Post Profile Inspector / Customizer",
        )
        .default_size([920.0, 660.0])
        .min_size([720.0, 480.0])
        .resizable(true)
        .show(
            ctx,
            &mut keep_open,
            |ui| {
                let selected_is_builtin = profiles[self.selected_idx].is_builtin;
                let selected_source = profiles[self.selected_idx].source;
                let selected_is_user_custom =
                    !selected_is_builtin && selected_source == PostProfileSource::UserConfig;
                let selected_id = profiles[self.selected_idx].id.clone();
                let selected_name = profiles[self.selected_idx].name.clone();

                // Top action toolbar
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button("Clone to Custom .post.toml")
                        .on_hover_text(
                            "Create an editable, upgrade-safe copy in your user config folder (~/.config/chipcutter/posts/)",
                        )
                        .clicked()
                    {
                        let existing: Vec<String> =
                            profiles.iter().map(|p| p.id.clone()).collect();
                        self.clone_state.open_with(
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
                        match self.execute_post_cmd(
                            profiles,
                            PostProfileCommand::ImportPostProfile { source_path: path },
                        ) {
                            Ok(PostProfileOutcome::ProfileImported { profile, .. }) => {
                                let msg = format!(
                                    "Imported custom post profile '{}' ({}) into user configuration.",
                                    profile.name, profile.id
                                );
                                logs.push(format!("[POST] {msg}"));
                                self.status_banner = Some((false, msg));
                                self.selected_idx = profiles.len().saturating_sub(1);
                                actions.profiles_modified = true;
                            }
                            Ok(_) => {}
                            Err(err) => {
                                let msg = format!("Import failed: {err}");
                                logs.push(format!("[POST] {msg}"));
                                self.status_banner = Some((true, msg));
                            }
                        }
                    }

                    if ui
                        .button("Export .post.toml...")
                        .on_hover_text("Export this post profile as a shareable .post.toml file")
                        .clicked()
                        && let Some(dest) = rfd::FileDialog::new()
                            .set_file_name(format!("{selected_id}.post.toml"))
                            .add_filter("ChipCutter Post Profile", &["toml"])
                            .save_file()
                    {
                        match export_post_profile_to_path(&profiles[self.selected_idx], &dest) {
                            Ok(()) => {
                                let msg = format!(
                                    "Exported post profile '{}' to '{}'.",
                                    selected_name,
                                    dest.display()
                                );
                                logs.push(format!("[POST] {msg}"));
                                self.status_banner = Some((false, msg));
                            }
                            Err(err) => {
                                let msg = format!("Export failed: {err}");
                                logs.push(format!("[POST] {msg}"));
                                self.status_banner = Some((true, msg));
                            }
                        }
                    }

                    ui.separator();

                    let is_active = selected_id.eq_ignore_ascii_case(active_setup_post_id);
                    if ui
                        .add_enabled(!is_active, egui::Button::new("Use in Active Setup"))
                        .on_hover_text("Assign this post profile to the active Setup")
                        .clicked()
                    {
                        actions.select_setup_post_id = Some(selected_id.clone());
                        self.status_banner = Some((
                            false,
                            format!("Active Setup post profile set to '{selected_name}'."),
                        ));
                    }

                    let del_tip = if selected_is_builtin {
                        "Built-in post profiles are strictly read-only and cannot be deleted."
                    } else if !selected_is_user_custom {
                        "Only custom profiles saved in your user config folder can be deleted here."
                    } else {
                        "Delete this custom .post.toml from your user configuration folder"
                    };
                    let del_clicked = ui
                        .add_enabled_ui(selected_is_user_custom, |ui| {
                            danger_button(ui, "Delete Custom")
                                .on_hover_text(del_tip)
                                .on_disabled_hover_text(del_tip)
                                .clicked()
                        })
                        .inner;
                    if del_clicked {
                        match self.execute_post_cmd(
                            profiles,
                            PostProfileCommand::DeleteUserPostProfile {
                                id: selected_id.clone(),
                            },
                        ) {
                            Ok(_) => {
                                let msg = format!(
                                    "Deleted custom post profile '{}' ({}).",
                                    selected_name, selected_id
                                );
                                logs.push(format!("[POST] {msg}"));
                                self.status_banner = Some((false, msg));
                                if self.selected_idx >= profiles.len() {
                                    self.selected_idx = profiles.len().saturating_sub(1);
                                }
                                actions.profiles_modified = true;
                            }
                            Err(err) => {
                                self.status_banner =
                                    Some((true, format!("Delete failed: {err}")));
                            }
                        }
                    }
                });

                // Inline Clone prompt
                if self.clone_state.open {
                    ui.add_space(4.0);
                    if let InlineCloneAction::Confirm { id, name } =
                        inline_clone_bar(ui, &mut self.clone_state, "Post Profile")
                    {
                        match self.execute_post_cmd(
                            profiles,
                            PostProfileCommand::ClonePostProfile {
                                source_id: selected_id.clone(),
                                new_id: Some(id),
                                new_name: Some(name),
                            },
                        ) {
                            Ok(PostProfileOutcome::ProfileCloned {
                                profile,
                                persisted_path,
                                ..
                            }) => {
                                let dest_str = persisted_path
                                    .as_ref()
                                    .map_or_else(|| "in-memory".to_string(), |p| p.display().to_string());
                                let msg = format!(
                                    "Cloned '{}' -> '{}' ({}) at '{}'.",
                                    selected_name, profile.name, profile.id, dest_str
                                );
                                logs.push(format!("[POST] {msg}"));
                                self.status_banner = Some((false, msg));
                                self.selected_idx = profiles.len().saturating_sub(1);
                                actions.profiles_modified = true;
                            }
                            Ok(_) => {}
                            Err(err) => {
                                self.status_banner =
                                    Some((true, format!("Clone failed: {err}")));
                            }
                        }
                    }
                }

                if let Some((is_err, msg)) = &self.status_banner {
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

                // Creep-safe split layout: left profile list, right tabbed inspector/editor
                let body_h = modal_body_height(ui, 240.0);
                let body_w = ui.available_width().max(680.0);
                let list_rows: Vec<PostProfileSearchRow> = profiles
                    .iter()
                    .enumerate()
                    .map(|(idx, p)| {
                        let mut badges = match p.source {
                            PostProfileSource::BuiltIn => "[Built-In]".to_string(),
                            PostProfileSource::UserConfig => "[Custom]".to_string(),
                            PostProfileSource::ProjectOrBundle => "[Project]".to_string(),
                            PostProfileSource::ExplicitFile => "[File]".to_string(),
                        };
                        if p.id.eq_ignore_ascii_case(active_setup_post_id) {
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
                            label,
                            name_lc: p.name.to_ascii_lowercase(),
                            id_lc: p.id.to_ascii_lowercase(),
                            description_lc: p.description.to_ascii_lowercase(),
                            dialect_lc,
                        }
                    })
                    .collect();
                let mut search_query = std::mem::take(&mut self.search_query);
                let current_selected = self.selected_idx;
                let clicked_idx = ui
                    .allocate_ui_with_layout(
                        egui::vec2(body_w, body_h),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            let (picked, ()) = split_pane_layout(
                                ui,
                                "post_inspector_split",
                                300.0,
                                240.0,
                                |ui| {
                                    let pre_q = search_query.trim().to_ascii_lowercase();
                                    let pre_count =
                                        list_rows.iter().filter(|r| r.matches(&pre_q)).count();
                                    let heading = if pre_q.is_empty() {
                                        format!("Post Profiles ({})", list_rows.len())
                                    } else {
                                        format!(
                                            "Post Profiles ({pre_count} / {})",
                                            list_rows.len()
                                        )
                                    };
                                    ui.heading(heading);
                                    ui.add_space(4.0);
                                    search_input(
                                        ui,
                                        &mut search_query,
                                        "Filter post profiles…",
                                        (ui.available_width() - 12.0).max(120.0),
                                    );
                                    ui.add_space(4.0);
                                    let q = search_query.trim().to_ascii_lowercase();
                                    let mut picked = None;
                                    let mut shown_count = 0usize;
                                    for row in &list_rows {
                                        if !row.matches(&q) {
                                            continue;
                                        }
                                        shown_count += 1;
                                        let selected = row.idx == current_selected;
                                        if ui
                                            .selectable_label(selected, &row.label)
                                            .on_hover_text("Inspect or customize this post-processor dialect")
                                            .clicked()
                                        {
                                            picked = Some(row.idx);
                                        }
                                    }
                                    if shown_count == 0 {
                                        ui.add_space(6.0);
                                        ui.weak("No matching post profiles.");
                                        if ui
                                            .small_button("Clear filter")
                                            .on_hover_text(
                                                "Reset the post profile filter to show all profiles",
                                            )
                                            .clicked()
                                        {
                                            search_query.clear();
                                        }
                                    }
                                    picked
                                },
                                |right| {
                                let is_builtin = profiles[self.selected_idx].is_builtin;
                                let src = profiles[self.selected_idx].source;
                                let is_read_only =
                                    is_builtin || src != PostProfileSource::UserConfig;
                                let p_id_copy = profiles[self.selected_idx].id.clone();

                                if is_read_only {
                                    let clone_clicked = if is_builtin {
                                        read_only_builtin_banner(
                                            right,
                                            "post profile",
                                            "Clone to Custom .post.toml",
                                        )
                                    } else {
                                        let mut clicked = false;
                                        callout_banner(right, BannerKind::Warn, None, |ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.colored_label(
                                                    tok.warn_fg,
                                                    "Project/external post profile (read-only here) — clone into user config to customize.",
                                                );
                                                if ui
                                                    .small_button("Clone to Custom .post.toml")
                                                    .on_hover_text(
                                                        "Create an editable custom copy in user configuration space",
                                                    )
                                                    .clicked()
                                                {
                                                    clicked = true;
                                                }
                                            });
                                        });
                                        clicked
                                    };
                                    if clone_clicked {
                                        let existing: Vec<String> =
                                            profiles.iter().map(|p| p.id.clone()).collect();
                                        let name_now = profiles[self.selected_idx].name.clone();
                                        self.clone_state.open_with(
                                            allocate_unique_custom_post_id(&p_id_copy, &existing),
                                            format!("{name_now} (Custom)"),
                                        );
                                    }
                                    right.add_space(4.0);
                                }

                                inspector_tab_bar(
                                    right,
                                    &mut self.tab,
                                    &[
                                        (PostProfileTab::GeneralFormat, "General & Format"),
                                        (PostProfileTab::ArcsCyclesComp, "Arcs, Cycles & Comp"),
                                        (PostProfileTab::TemplatesBlocks, "Headers & Footers"),
                                        (PostProfileTab::Rotary, "4th-Axis Rotary"),
                                    ],
                                );
                                right.separator();

                                let mut dirty = false;
                                let prof = &mut profiles[self.selected_idx];
                                right.add_enabled_ui(!is_read_only, |ui| match self.tab {
                                    PostProfileTab::GeneralFormat => {
                                        dirty |= show_general_format_tab(ui, prof);
                                    }
                                    PostProfileTab::ArcsCyclesComp => {
                                        dirty |= show_arcs_cycles_comp_tab(ui, prof);
                                    }
                                    PostProfileTab::TemplatesBlocks => {
                                        dirty |= show_templates_blocks_tab(ui, prof);
                                    }
                                    PostProfileTab::Rotary => {
                                        dirty |= show_rotary_post_tab(ui, prof);
                                    }
                                });

                                if dirty && !is_read_only {
                                    let edited = profiles[self.selected_idx].clone();
                                    let edited_name = edited.name.clone();
                                    match self.execute_post_cmd(
                                        profiles,
                                        PostProfileCommand::SaveUserPostProfile {
                                            profile: Box::new(edited),
                                        },
                                    ) {
                                        Ok(PostProfileOutcome::ProfileSaved {
                                            persisted_path,
                                            ..
                                        }) => {
                                            let dest_str = persisted_path.as_ref().map_or_else(
                                                || "in-memory".to_string(),
                                                |p| p.display().to_string(),
                                            );
                                            self.status_banner = Some((
                                                false,
                                                format!("Saved '{edited_name}' to '{dest_str}'."),
                                            ));
                                            actions.profiles_modified = true;
                                        }
                                        Ok(_) => {}
                                        Err(err) => {
                                            self.status_banner =
                                                Some((true, format!("Save failed: {err}")));
                                        }
                                    }
                                }
                            },
                        );
                        picked
                    },
                )
                .inner;
                self.search_query = search_query;
                if let Some(idx) = clicked_idx {
                    self.selected_idx = idx;
                    self.clone_state.close();
                }
            },
            |ui| {
                modal_footer(
                    ui,
                    |_| {},
                    |ui| {
                        if ui
                            .button("Close")
                            .on_hover_text("Close the Post Profile Inspector")
                            .clicked()
                        {
                            close_clicked = true;
                        }
                    },
                );
            },
        );

        self.open = keep_open && !close_clicked;
        actions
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
                    .text_edit_singleline(&mut p.name)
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
                .on_hover_text("Enable for controllers without native G81/G82/G83/G73 support (such as GRBL 1.1)")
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
    idx: usize,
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
    use chip_post::{PostProfileSource, builtin_post_profiles, load_available_post_profiles_in};
    use chip_project::create_private_temp_extract_dir;

    use super::{PostProfileInspectorModalState, PostProfileTab};

    fn find_text(shape: &egui::Shape, needle: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == needle => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            egui::Shape::Vec(v) => v.iter().find_map(|s| find_text(s, needle)),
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
    fn builtin_post_profiles_are_read_only_and_clone_to_custom_roundtrips_cleanly() {
        let tmp = create_private_temp_extract_dir("chipcutter_m89_post_inspector").unwrap();
        let mut profiles = builtin_post_profiles();

        let mut modal = PostProfileInspectorModalState::new();
        modal.custom_save_dir = Some(tmp.clone());
        modal.open_selecting(&profiles, "grbl");
        assert_eq!(profiles[modal.selected_idx].id, "grbl");

        let ctx = egui::Context::default();
        let mut logs = Vec::new();
        let run_frame = |events: Vec<egui::Event>,
                         modal: &mut PostProfileInspectorModalState,
                         profiles: &mut Vec<chip_post::PostProfile>,
                         logs: &mut Vec<String>| {
            let mut actions = Default::default();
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
                    actions = modal.show(ui.ctx(), profiles, "grbl", logs);
                },
            );
            out.textures_delta.clear();
            (out, actions)
        };

        // Frame 1 (warmup) + Frame 2: click "Clone to Custom .post.toml"
        let _ = run_frame(vec![], &mut modal, &mut profiles, &mut logs);
        let (out1, _) = run_frame(vec![], &mut modal, &mut profiles, &mut logs);
        let clone_btn = out1
            .shapes
            .iter()
            .find_map(|cs| find_text(&cs.shape, "Clone to Custom .post.toml"))
            .expect("Clone to Custom .post.toml button must render");
        let _ = run_frame(click(clone_btn), &mut modal, &mut profiles, &mut logs);
        let (out2, _) = run_frame(vec![], &mut modal, &mut profiles, &mut logs);
        assert!(modal.clone_state.open);

        // Frame 4: click "Create Clone"
        let create_btn = out2
            .shapes
            .iter()
            .find_map(|cs| find_text(&cs.shape, "Create Clone"))
            .expect("Create Clone button must render in clone bar");
        let (_, act_clone) = run_frame(click(create_btn), &mut modal, &mut profiles, &mut logs);
        assert!(act_clone.profiles_modified);
        assert!(!modal.clone_state.open);

        let cloned_prof = &profiles[modal.selected_idx];
        assert!(!cloned_prof.is_builtin);
        assert_eq!(cloned_prof.source, PostProfileSource::UserConfig);
        let cloned_id = cloned_prof.id.clone();
        let saved_path = tmp.join(format!("{cloned_id}.post.toml"));
        assert!(
            saved_path.is_file(),
            "cloned profile must be saved to {}",
            saved_path.display()
        );

        // Switch to Arcs/Cycles tab and toggle expand_drill_cycles on the editable custom profile
        modal.tab = PostProfileTab::ArcsCyclesComp;
        let orig_expand = profiles[modal.selected_idx].expand_drill_cycles;
        let (out3, _) = run_frame(vec![], &mut modal, &mut profiles, &mut logs);
        let expand_pt = out3
            .shapes
            .iter()
            .find_map(|cs| find_text(&cs.shape, "Expand canned drill cycles into G0/G1 moves"))
            .expect("expand_drill_cycles checkbox must render");
        let (_, act_edit) = run_frame(click(expand_pt), &mut modal, &mut profiles, &mut logs);
        assert!(act_edit.profiles_modified);
        assert_eq!(
            profiles[modal.selected_idx].expand_drill_cycles,
            !orig_expand
        );

        // Reload from tmp user dir and verify persisted roundtrip
        let reloaded = load_available_post_profiles_in(Some(&tmp), None);
        let found = reloaded
            .iter()
            .find(|p| p.id == cloned_id)
            .expect("cloned custom post profile must roundtrip from user config dir");
        assert!(!found.is_builtin);
        assert_eq!(found.source, PostProfileSource::UserConfig);
        assert_eq!(found.expand_drill_cycles, !orig_expand);

        let _ = std::fs::remove_dir_all(&tmp);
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

    #[test]
    fn m115_post_profile_inspector_search_filters_and_selects_original_index() {
        let mut profiles = builtin_post_profiles();
        let grbl_idx = profiles
            .iter()
            .position(|p| p.id == "grbl")
            .expect("grbl builtin profile must exist");
        let linuxcnc_idx = profiles
            .iter()
            .position(|p| p.id == "linuxcnc")
            .expect("linuxcnc builtin profile must exist");
        assert_ne!(grbl_idx, linuxcnc_idx);
        let grbl_name = profiles[grbl_idx].name.clone();
        let linuxcnc_name = profiles[linuxcnc_idx].name.clone();

        let mut modal = PostProfileInspectorModalState::new();
        modal.open_selecting(&profiles, "grbl");
        assert_eq!(modal.selected_idx, grbl_idx);

        let ctx = egui::Context::default();
        let mut logs = Vec::new();
        let run_frame = |events: Vec<egui::Event>,
                         modal: &mut PostProfileInspectorModalState,
                         profiles: &mut Vec<chip_post::PostProfile>,
                         logs: &mut Vec<String>| {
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
                    let _ = modal.show(ui.ctx(), profiles, "grbl", logs);
                },
            );
            out.textures_delta.clear();
            out
        };

        // 1. Empty query renders all profiles.
        let _ = run_frame(vec![], &mut modal, &mut profiles, &mut logs);
        let out_all = run_frame(vec![], &mut modal, &mut profiles, &mut logs);
        assert!(
            out_all
                .shapes
                .iter()
                .any(|cs| find_list_row_center(&cs.shape, &grbl_name).is_some())
        );
        assert!(
            out_all
                .shapes
                .iter()
                .any(|cs| find_list_row_center(&cs.shape, &linuxcnc_name).is_some())
        );

        // 2. Filter by case-insensitive id/name hides GRBL from list and shows LinuxCNC; clicking selects original index.
        modal.search_query = "LINUXCNC".to_string();
        let out_filtered = run_frame(vec![], &mut modal, &mut profiles, &mut logs);
        assert!(
            !out_filtered
                .shapes
                .iter()
                .any(|cs| find_list_row_center(&cs.shape, &grbl_name).is_some()),
            "non-matching GRBL profile must be hidden from master list"
        );
        let linux_pt = out_filtered
            .shapes
            .iter()
            .find_map(|cs| find_list_row_center(&cs.shape, &linuxcnc_name))
            .expect("matching LinuxCNC profile must remain visible in master list");
        let _ = run_frame(click(linux_pt), &mut modal, &mut profiles, &mut logs);
        assert_eq!(modal.selected_idx, linuxcnc_idx);

        // 3. Unmatched query renders empty-filter notice cleanly without panicking or losing selection.
        modal.search_query = "zzz_unknown_controller_dialect".to_string();
        let out_empty = run_frame(vec![], &mut modal, &mut profiles, &mut logs);
        assert!(
            out_empty
                .shapes
                .iter()
                .any(|cs| find_text(&cs.shape, "No matching post profiles.").is_some()),
            "empty-filter notice must render for unmatched query"
        );
        assert!(
            !out_empty
                .shapes
                .iter()
                .any(|cs| find_list_row_center(&cs.shape, &linuxcnc_name).is_some())
        );
        assert_eq!(modal.selected_idx, linuxcnc_idx);

        // 4. Clearing the query restores all profiles and preserves selection.
        modal.search_query.clear();
        let out_restored = run_frame(vec![], &mut modal, &mut profiles, &mut logs);
        assert!(
            out_restored
                .shapes
                .iter()
                .any(|cs| find_list_row_center(&cs.shape, &grbl_name).is_some())
        );
        assert!(
            out_restored
                .shapes
                .iter()
                .any(|cs| find_list_row_center(&cs.shape, &linuxcnc_name).is_some())
        );
        assert_eq!(modal.selected_idx, linuxcnc_idx);
    }
}
