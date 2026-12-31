//! First-class **Machine Definition** document tab UI (`[M]`) rendered directly inside
//! `egui::CentralPanel` with a collapsible read-only Library sidebar, copy-on-write built-in
//! auto-forking on first edit, Preamble & Postamble G-code editing, and unambiguous post-processor
//! source selectors (`p64-m2`).

pub mod preamble_and_post;

use std::path::PathBuf;

use chip_machines::{
    MachineDefinition, MachineRotaryDefaults, MachineToolChangeKind,
    allocate_unique_custom_machine_id,
};
use chip_post::PostProfile;
use chip_tools::PostProfileRef;

use crate::{
    app::machine_post_tabs::MachineEditorTab as MachineEditorDocTab,
    theme::ThemeTokens,
    widgets::{
        BadgeTone, BannerKind, COMBO_COL_WIDTH, InlineCloneAction, badge_pill, callout_banner,
        danger_button, grid_row, inline_banner, inline_clone_bar, inspector_grid,
        optional_text_edit, primary_button, search_input, section_card, split_pane_layout,
    },
};

use self::preamble_and_post::{
    PreambleAndPostActions, render_default_4axis_post_source_row, render_default_post_source_row,
    render_preamble_postamble_card,
};

/// Exact read-only banner shown at the top of any unedited built-in Machine or Post document tab.
pub const BUILTIN_AUTO_FORK_BANNER: &str =
    "Built-in preset (read-only) — your first edit forks a custom copy.";

const MACHINE_TEXT_WIDTH: f32 = COMBO_COL_WIDTH + 90.0;
const MACHINE_COMBO_WIDTH: f32 = COMBO_COL_WIDTH + 40.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MachineEditorTab {
    #[default]
    SpecsKinematics,
    Rotary,
    Tools,
}

/// Read-only context passed from [`crate::app::ChipCutterApp`] to [`show_machine_editor_tab_ui`].
pub struct MachineEditorPanelCtx<'a> {
    pub library_machines: &'a [MachineDefinition],
    pub available_posts: &'a [PostProfile],
    pub active_project_machine_id: &'a str,
    pub default_pref_machine_id: &'a str,
    pub base_post_id: &'a str,
    pub base_post_header: &'a [String],
    pub base_post_footer: &'a [String],
}

/// Actions emitted by [`show_machine_editor_tab_ui`] back to [`crate::app::ChipCutterApp`].
#[derive(Debug, Default)]
pub struct MachineEditorPanelActions {
    /// True when any editable machine parameter changed in this frame.
    pub edited: bool,
    /// Save the active document tab (`Ctrl+S` / `Save`).
    pub save_clicked: bool,
    /// Save the active document tab to a portable `.machine.toml` path (`Save As...`).
    pub save_as_clicked: bool,
    /// Open or focus another machine from the collapsible read-only Library sidebar.
    pub open_library_machine_id: Option<String>,
    /// Explicit inline clone confirmation `(new_id, new_name)`.
    pub clone_confirmed: Option<(String, String)>,
    /// Import a `.machine.toml` file into the user library.
    pub import_file_path: Option<PathBuf>,
    /// Delete the current custom machine from user config space.
    pub delete_custom_clicked: bool,
    /// Assign this machine ID to the active CAM project.
    pub select_project_machine: Option<String>,
    /// Persist this machine ID as the default for new projects.
    pub set_default_machine_id: Option<String>,
    /// Open Tool Library scoped to this machine ID.
    pub open_tool_library_for_machine: Option<String>,
    /// Request switching the 3-axis default post-processor (checked for preamble divergence).
    pub request_switch_post_3axis: Option<PostProfileRef>,
    /// Request switching the 4-axis default post-processor (checked for preamble divergence).
    pub request_switch_post_4axis: Option<PostProfileRef>,
    /// Reset custom preamble/postamble overrides to inherit from the linked post-processor.
    pub reset_to_post_default: bool,
    /// Optional validation error to surface in the tab status banner.
    pub validation_error: Option<String>,
}

/// Renders a single **Machine Definition** document tab (`[M]`) directly inside `CentralPanel`
/// with a collapsible read-only Library sidebar and copy-on-write built-in auto-forking.
pub fn show_machine_editor_tab_ui(
    ui: &mut egui::Ui,
    tab: &mut MachineEditorDocTab,
    ctx_data: MachineEditorPanelCtx<'_>,
) -> MachineEditorPanelActions {
    let mut actions = MachineEditorPanelActions::default();
    let tok = ThemeTokens::from_ui(ui);
    let is_builtin = tab.is_builtin_readonly_view || tab.machine.is_builtin;
    let selected_id = tab.machine.id.clone();
    let selected_name = tab.machine.name.clone();

    // ── Top Document Action Toolbar ──────────────────────────────────────────
    ui.horizontal_wrapped(|ui| {
        let sidebar_lbl = if tab.sidebar_open {
            "Hide Library"
        } else {
            "Show Library"
        };
        if ui
            .button(sidebar_lbl)
            .on_hover_text("Toggle the collapsible read-only Machine Library sidebar")
            .clicked()
        {
            tab.sidebar_open = !tab.sidebar_open;
        }

        ui.separator();

        if ui
            .add_enabled(!is_builtin, egui::Button::new("Save (Ctrl+S)"))
            .on_hover_text("Save this machine definition to disk or your user library")
            .on_disabled_hover_text("Edit any parameter to auto-fork a custom copy first")
            .clicked()
        {
            actions.save_clicked = true;
        }
        if primary_button(ui, "Save As (.machine.toml)...")
            .on_hover_text("Save this machine definition as a portable .machine.toml file")
            .clicked()
        {
            actions.save_as_clicked = true;
        }
        if ui
            .button("Clone to Customize...")
            .on_hover_text(
                "Create an editable, upgrade-safe copy in your user configuration folder.",
            )
            .clicked()
        {
            let existing: Vec<String> = ctx_data
                .library_machines
                .iter()
                .map(|m| m.id.clone())
                .collect();
            tab.clone_state.open_with(
                allocate_unique_custom_machine_id(&selected_id, &existing),
                format!("{selected_name} (Custom)"),
            );
        }
        if ui
            .button("Import (.machine.toml)...")
            .on_hover_text(
                "Import a shared machine definition (and its tool set) into user config space.",
            )
            .clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("ChipCutter Machine", &["toml"])
                .pick_file()
        {
            actions.import_file_path = Some(path);
        }

        ui.separator();

        let is_active_proj = selected_id.eq_ignore_ascii_case(ctx_data.active_project_machine_id);
        if ui
            .add_enabled(!is_active_proj, egui::Button::new("Use in Current Project"))
            .clicked()
        {
            actions.select_project_machine = Some(selected_id.clone());
            tab.status_banner = Some((
                false,
                format!("Active project machine switched to '{selected_name}'."),
            ));
        }

        let is_default_pref = selected_id.eq_ignore_ascii_case(ctx_data.default_pref_machine_id);
        if ui
            .add_enabled(!is_default_pref, egui::Button::new("Set as Default"))
            .on_hover_text("Use this machine by default for newly created projects.")
            .clicked()
        {
            actions.set_default_machine_id = Some(selected_id.clone());
            tab.status_banner = Some((
                false,
                format!("Default machine for new projects set to '{selected_name}'."),
            ));
        }

        let can_delete_user = !is_builtin
            && tab.file_path.is_none()
            && ctx_data
                .library_machines
                .iter()
                .any(|m| !m.is_builtin && m.id.eq_ignore_ascii_case(&selected_id));
        let del_clicked = ui
            .add_enabled_ui(can_delete_user, |ui| {
                danger_button(ui, "Delete Custom")
                    .on_hover_text(
                        "Remove this custom machine definition from your user configuration.",
                    )
                    .on_disabled_hover_text("Built-in presets are read-only and cannot be deleted.")
                    .clicked()
            })
            .inner;
        if del_clicked {
            actions.delete_custom_clicked = true;
        }
    });

    // Optional inline Clone prompt
    if tab.clone_state.open {
        ui.add_space(4.0);
        if let InlineCloneAction::Confirm { id, name } =
            inline_clone_bar(ui, &mut tab.clone_state, "Machine")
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
        badge_pill(ui, "[M]", BadgeTone::Accent);
        ui.strong(&tab.machine.name);
        ui.weak(format!("({})", tab.machine.id));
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
    let list_rows: Vec<MachineSearchRow> = ctx_data
        .library_machines
        .iter()
        .enumerate()
        .map(|(idx, m)| {
            let mut badges = if m.is_builtin {
                "[Built-In]".to_string()
            } else {
                "[Custom]".to_string()
            };
            if m.id
                .eq_ignore_ascii_case(ctx_data.active_project_machine_id)
            {
                badges.push_str("  [Active]");
            }
            if m.id.eq_ignore_ascii_case(ctx_data.default_pref_machine_id) {
                badges.push_str("  [Default]");
            }
            let rotary_tag = m.rotary.as_ref().map_or("3-Axis", |_| "4th-Axis");
            let label = format!(
                "{}\n{}  |  {:.0}x{:.0}x{:.0} mm  |  {:.0}-{:.0} RPM  |  {}  |  {} tools",
                m.name,
                badges,
                m.travel_mm.x_mm,
                m.travel_mm.y_mm,
                m.travel_mm.z_mm,
                m.spindle.min_rpm,
                m.spindle.max_rpm,
                rotary_tag,
                m.tools.len()
            );
            MachineSearchRow {
                idx,
                id: m.id.clone(),
                label,
                name_lc: m.name.to_ascii_lowercase(),
                id_lc: m.id.to_ascii_lowercase(),
                manufacturer_lc: m
                    .manufacturer
                    .as_deref()
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_default(),
                description_lc: m
                    .description
                    .as_deref()
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_default(),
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
                let current_id = tab.machine.id.clone();
                let (picked_id, ()) = split_pane_layout(
                    ui,
                    "machine_tab_split",
                    285.0,
                    220.0,
                    |left| render_library_sidebar(left, &list_rows, &mut search_query, &current_id),
                    |right| {
                        render_single_machine_editor_body(right, tab, &ctx_data, &mut actions);
                    },
                );
                tab.search_query = search_query;
                if let Some(pid) = picked_id
                    && !pid.eq_ignore_ascii_case(&tab.machine.id)
                {
                    actions.open_library_machine_id = Some(pid);
                }
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("machine_tab_editor_only_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        render_single_machine_editor_body(ui, tab, &ctx_data, &mut actions);
                    });
            }
        },
    );

    actions
}

fn render_library_sidebar(
    ui: &mut egui::Ui,
    list_rows: &[MachineSearchRow],
    search_query: &mut String,
    current_id: &str,
) -> Option<String> {
    let pre_q = search_query.trim().to_ascii_lowercase();
    let pre_count = list_rows.iter().filter(|r| r.matches(&pre_q)).count();
    let heading = if pre_q.is_empty() {
        format!("Machine Library ({})", list_rows.len())
    } else {
        format!("Machine Library ({pre_count} / {})", list_rows.len())
    };
    ui.heading(heading);
    ui.weak("Read-only roster — click to open in its own tab.");
    ui.add_space(4.0);
    search_input(
        ui,
        search_query,
        "Filter machines...",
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
            .on_hover_text("Open or focus this CNC machine profile in a workspace document tab")
            .clicked()
        {
            picked = Some(row.id.clone());
        }
    }
    if shown_count == 0 {
        ui.add_space(6.0);
        ui.weak("No matching machines.");
        if ui
            .small_button("Clear filter")
            .on_hover_text("Reset the machine filter to show all machines")
            .clicked()
        {
            search_query.clear();
        }
    }
    picked
}

fn render_single_machine_editor_body(
    right: &mut egui::Ui,
    tab: &mut MachineEditorDocTab,
    ctx_data: &MachineEditorPanelCtx<'_>,
    actions: &mut MachineEditorPanelActions,
) {
    right.horizontal_wrapped(|ui| {
        ui.selectable_value(
            &mut tab.active_sub_tab,
            MachineEditorTab::SpecsKinematics,
            "Specs & Kinematics",
        )
        .on_hover_text(
            "View or edit machine axis travels, spindle RPM limits, feed/rapid limits, default post profile, and preamble/postamble G-code",
        );
        ui.selectable_value(&mut tab.active_sub_tab, MachineEditorTab::Rotary, "4th Axis")
            .on_hover_text(
                "View or edit optional 4th-axis rotary chuck dimensions, slew rate, and 4-axis post profile",
            );
        ui.selectable_value(
            &mut tab.active_sub_tab,
            MachineEditorTab::Tools,
            format!("Tools ({})", tab.machine.tools.len()),
        )
        .on_hover_text("Inspect or copy cutting tools belonging to this CNC machine profile");
    });
    right.separator();

    let mut dirty = false;
    let mut pp_actions = PreambleAndPostActions::default();
    let machine_file_dir = tab
        .file_path
        .as_deref()
        .and_then(std::path::Path::parent)
        .map(std::path::Path::to_path_buf);
    let m_id_copy = tab.machine.id.clone();

    match tab.active_sub_tab {
        MachineEditorTab::SpecsKinematics => {
            render_specs_kinematics_tab(
                right,
                tab,
                ctx_data,
                machine_file_dir.as_deref(),
                &mut dirty,
                &mut pp_actions,
            );
        }
        MachineEditorTab::Rotary => {
            render_rotary_tab(
                right,
                tab,
                ctx_data,
                machine_file_dir.as_deref(),
                &mut dirty,
                &mut pp_actions,
            );
        }
        MachineEditorTab::Tools => {
            render_tools_tab(right, tab, ctx_data, &m_id_copy, &mut dirty, actions);
        }
    }

    if pp_actions.gcode_edited {
        dirty = true;
    }
    if pp_actions.reset_to_post_default {
        actions.reset_to_post_default = true;
    }
    if pp_actions.request_switch_post_3axis.is_some() {
        actions.request_switch_post_3axis = pp_actions.request_switch_post_3axis;
    }
    if pp_actions.request_switch_post_4axis.is_some() {
        actions.request_switch_post_4axis = pp_actions.request_switch_post_4axis;
    }
    if pp_actions.validation_error.is_some() {
        actions.validation_error = pp_actions.validation_error;
    }
    if dirty {
        actions.edited = true;
    }
}

fn render_specs_kinematics_tab(
    right: &mut egui::Ui,
    tab: &mut MachineEditorDocTab,
    ctx_data: &MachineEditorPanelCtx<'_>,
    machine_file_dir: Option<&std::path::Path>,
    dirty: &mut bool,
    pp_actions: &mut PreambleAndPostActions,
) {
    let m = &mut tab.machine;

    section_card(right, "machine_identity_card", "Identity", true, |ui| {
        inspector_grid(ui, "machine_identity_grid", |ui| {
            grid_row(ui, "Machine ID", None, |ui| {
                ui.monospace(&m.id);
            });

            grid_row(
                ui,
                "Display Name",
                Some("Human-readable CNC machine name"),
                |ui| {
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut m.name)
                                .id_salt("machine_display_name_edit")
                                .desired_width(MACHINE_TEXT_WIDTH),
                        )
                        .on_hover_text("Human-readable CNC machine name")
                        .changed()
                    {
                        *dirty = true;
                    }
                },
            );

            grid_row(
                ui,
                "Manufacturer",
                Some("Optional CNC machine builder or vendor name"),
                |ui| {
                    if optional_text_edit(
                        ui,
                        &mut m.manufacturer,
                        "Builder / vendor",
                        MACHINE_TEXT_WIDTH,
                    ) {
                        *dirty = true;
                    }
                },
            );

            grid_row(
                ui,
                "Description",
                Some("Optional multi-line notes or setup remarks saved inside .machine.toml"),
                |ui| {
                    let mut desc = m.description.clone().unwrap_or_default();
                    if ui
                        .add(
                            egui::TextEdit::multiline(&mut desc)
                                .desired_rows(2)
                                .desired_width(MACHINE_TEXT_WIDTH + 40.0)
                                .hint_text("Optional notes about this CNC machine"),
                        )
                        .on_hover_text(
                            "Optional multi-line notes or setup remarks saved inside .machine.toml",
                        )
                        .changed()
                    {
                        m.description = if desc.trim().is_empty() {
                            None
                        } else {
                            Some(desc)
                        };
                        *dirty = true;
                    }
                },
            );
        });
    });

    section_card(
        right,
        "machine_envelope_spindle_card",
        "Work Envelope & Spindle",
        true,
        |ui| {
            inspector_grid(ui, "machine_envelope_spindle_grid", |ui| {
                grid_row(ui, "Travel X / Y / Z (mm)", None, |ui| {
                    *dirty |= ui
                        .add(
                            egui::DragValue::new(&mut m.travel_mm.x_mm)
                                .speed(1.0)
                                .range(10.0..=5000.0)
                                .prefix("X "),
                        )
                        .on_hover_text("Maximum X-axis working envelope travel (mm)")
                        .changed();
                    *dirty |= ui
                        .add(
                            egui::DragValue::new(&mut m.travel_mm.y_mm)
                                .speed(1.0)
                                .range(10.0..=5000.0)
                                .prefix("Y "),
                        )
                        .on_hover_text("Maximum Y-axis working envelope travel (mm)")
                        .changed();
                    *dirty |= ui
                        .add(
                            egui::DragValue::new(&mut m.travel_mm.z_mm)
                                .speed(1.0)
                                .range(10.0..=2000.0)
                                .prefix("Z "),
                        )
                        .on_hover_text("Maximum Z-axis vertical travel (mm)")
                        .changed();
                });

                grid_row(ui, "Spindle RPM (Min / Max)", None, |ui| {
                    *dirty |= ui
                        .add(
                            egui::DragValue::new(&mut m.spindle.min_rpm)
                                .speed(100.0)
                                .range(0.0..=60_000.0),
                        )
                        .on_hover_text("Minimum supported spindle speed (RPM)")
                        .changed();
                    ui.label("to");
                    *dirty |= ui
                        .add(
                            egui::DragValue::new(&mut m.spindle.max_rpm)
                                .speed(100.0)
                                .range(100.0..=100_000.0),
                        )
                        .on_hover_text("Maximum supported spindle speed (RPM)")
                        .changed();
                });

                grid_row(ui, "Spindle Power (W)", None, |ui| {
                    let mut has_power = m.spindle.power_watts.is_some();
                    if ui
                        .checkbox(&mut has_power, "Rated")
                        .on_hover_text("Specify continuous spindle motor power rating in watts")
                        .changed()
                    {
                        m.spindle.power_watts = has_power.then_some(1_500.0);
                        *dirty = true;
                    }
                    if let Some(watts) = &mut m.spindle.power_watts {
                        if ui
                            .add(
                                egui::DragValue::new(watts)
                                    .speed(50.0)
                                    .range(50.0..=50_000.0)
                                    .max_decimals(0)
                                    .suffix(" W"),
                            )
                            .on_hover_text("Continuous spindle motor power rating (watts)")
                            .changed()
                        {
                            *dirty = true;
                        }
                    } else {
                        ui.weak("Unspecified");
                    }
                });

                grid_row(
                    ui,
                    "Collet / Holder",
                    Some("Spindle taper or collet system (e.g., ER11, ER20, ISO20, BT30)"),
                    |ui| {
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut m.spindle.collet_type)
                                    .desired_width(MACHINE_TEXT_WIDTH),
                            )
                            .on_hover_text(
                                "Spindle taper or collet system (e.g., ER11, ER20, ISO20, BT30)",
                            )
                            .changed()
                        {
                            *dirty = true;
                        }
                    },
                );
            });
        },
    );

    section_card(
        right,
        "machine_shanks_card",
        "Supported Shanks",
        true,
        |ui| {
            let mut remove_shank_idx: Option<usize> = None;
            ui.horizontal_wrapped(|ui| {
                if m.spindle.supported_shank_diameters_mm.is_empty() {
                    ui.weak("Any shank diameter (unrestricted)");
                } else {
                    for (s_idx, &dia) in m.spindle.supported_shank_diameters_mm.iter().enumerate() {
                        if ui
                            .small_button(format!("{} mm [x]", format_shank_mm(dia)))
                            .on_hover_text("Click to remove this supported collet shank diameter")
                            .clicked()
                        {
                            remove_shank_idx = Some(s_idx);
                        }
                    }
                }
            });
            if let Some(r_idx) = remove_shank_idx {
                m.spindle.supported_shank_diameters_mm.remove(r_idx);
                *dirty = true;
            }

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::DragValue::new(&mut tab.new_shank_draft_mm)
                        .speed(0.1)
                        .range(0.5..=50.0)
                        .max_decimals(3)
                        .suffix(" mm"),
                )
                .on_hover_text("Custom collet shank diameter to add (mm)");
                if ui
                    .small_button("+ Add Shank")
                    .on_hover_text(
                        "Add the specified shank diameter to this spindle's supported collet list",
                    )
                    .clicked()
                    && tab.new_shank_draft_mm.is_finite()
                    && tab.new_shank_draft_mm > 0.0
                {
                    let exists = m
                        .spindle
                        .supported_shank_diameters_mm
                        .iter()
                        .any(|d| (*d - tab.new_shank_draft_mm).abs() < 1e-3);
                    if !exists {
                        m.spindle
                            .supported_shank_diameters_mm
                            .push(tab.new_shank_draft_mm);
                        m.spindle
                            .supported_shank_diameters_mm
                            .sort_by(f64::total_cmp);
                        *dirty = true;
                    }
                }
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.weak("Presets:");
                for preset in [3.175_f64, 4.0, 6.0, 6.35, 8.0, 12.0] {
                    let present = m
                        .spindle
                        .supported_shank_diameters_mm
                        .iter()
                        .any(|d| (*d - preset).abs() < 1e-3);
                    if ui
                        .selectable_label(present, format!("{} mm", format_shank_mm(preset)))
                        .on_hover_text("Toggle this standard collet shank diameter")
                        .clicked()
                    {
                        if present {
                            m.spindle
                                .supported_shank_diameters_mm
                                .retain(|d| (*d - preset).abs() >= 1e-3);
                        } else {
                            m.spindle.supported_shank_diameters_mm.push(preset);
                            m.spindle
                                .supported_shank_diameters_mm
                                .sort_by(f64::total_cmp);
                        }
                        *dirty = true;
                    }
                }
            });
        },
    );

    section_card(
        right,
        "machine_kinematics_post_card",
        "Tool Change, Kinematics & Post",
        true,
        |ui| {
            inspector_grid(ui, "machine_kinematics_post_grid", |ui| {
                grid_row(ui, "Tool Change", None, |ui| {
                    egui::ComboBox::from_id_salt("machine_tc_combo")
                        .width(MACHINE_COMBO_WIDTH)
                        .selected_text(m.tool_change.label())
                        .show_ui(ui, |ui| {
                            for kind in [
                                MachineToolChangeKind::Manual,
                                MachineToolChangeKind::QuickChange,
                                MachineToolChangeKind::AutomaticAtc,
                            ] {
                                if ui
                                    .selectable_value(&mut m.tool_change, kind, kind.label())
                                    .on_hover_text(
                                        "Select tool-changing capability of this CNC machine",
                                    )
                                    .changed()
                                {
                                    *dirty = true;
                                }
                            }
                        })
                        .response
                        .on_hover_text(
                            "Select manual, quick-change, or automatic tool changer (ATC)",
                        );
                });

                grid_row(ui, "Toolsetter / Probe", None, |ui| {
                    if ui
                        .checkbox(&mut m.has_toolsetter, "Machine has fixed toolsetter")
                        .on_hover_text(
                            "Enable if the machine automatically probes tool length on tool changes",
                        )
                        .changed()
                    {
                        *dirty = true;
                    }
                });

                grid_row(ui, "Max Rapid XY / Z (mm/min)", None, |ui| {
                    *dirty |= ui
                        .add(
                            egui::DragValue::new(&mut m.kinematics.max_rapid_xy_mm_min)
                                .speed(50.0)
                                .range(100.0..=50_000.0)
                                .prefix("XY "),
                        )
                        .on_hover_text(
                            "Maximum XY G0 rapid traverse speed used for cycle-time estimation (mm/min)",
                        )
                        .changed();
                    *dirty |= ui
                        .add(
                            egui::DragValue::new(&mut m.kinematics.max_rapid_z_mm_min)
                                .speed(50.0)
                                .range(50.0..=30_000.0)
                                .prefix("Z "),
                        )
                        .on_hover_text(
                            "Maximum Z G0 rapid traverse speed used for cycle-time estimation (mm/min)",
                        )
                        .changed();
                });

                grid_row(ui, "Max Cut Feed XY / Z (mm/min)", None, |ui| {
                    *dirty |= ui
                        .add(
                            egui::DragValue::new(&mut m.kinematics.max_cut_feed_xy_mm_min)
                                .speed(50.0)
                                .range(50.0..=30_000.0)
                                .prefix("XY "),
                        )
                        .on_hover_text("Maximum XY cutting feed rate (mm/min)")
                        .changed();
                    *dirty |= ui
                        .add(
                            egui::DragValue::new(&mut m.kinematics.max_cut_feed_z_mm_min)
                                .speed(25.0)
                                .range(20.0..=15_000.0)
                                .prefix("Z "),
                        )
                        .on_hover_text("Maximum Z plunge cutting feed rate (mm/min)")
                        .changed();
                });

                grid_row(ui, "Accel / Tool Change Time", None, |ui| {
                    *dirty |= ui
                        .add(
                            egui::DragValue::new(&mut m.kinematics.accel_mm_s2)
                                .speed(10.0)
                                .range(10.0..=20_000.0)
                                .suffix(" mm/s2"),
                        )
                        .on_hover_text(
                            "Nominal axis acceleration for trapezoidal cycle-time estimation (mm/s^2)",
                        )
                        .changed();
                    *dirty |= ui
                        .add(
                            egui::DragValue::new(&mut m.kinematics.tool_change_time_sec)
                                .speed(1.0)
                                .range(0.0..=300.0)
                                .suffix(" s"),
                        )
                        .on_hover_text(
                            "Estimated seconds per tool change added to simulated cycle time",
                        )
                        .changed();
                });

                grid_row(
                    ui,
                    "Junction Deviation",
                    Some(
                        "Corner-blending junction deviation used for cycle-time lookahead estimation (mm)",
                    ),
                    |ui| {
                        *dirty |= ui
                            .add(
                                egui::DragValue::new(&mut m.kinematics.junction_deviation_mm)
                                    .speed(0.005)
                                    .range(0.0..=5.0)
                                    .fixed_decimals(3)
                                    .suffix(" mm"),
                            )
                            .on_hover_text(
                                "Corner-blending junction deviation used for cycle-time lookahead estimation (mm)",
                            )
                            .changed();
                    },
                );

                render_default_post_source_row(
                    ui,
                    m,
                    ctx_data.available_posts,
                    &mut tab.post_source_mode,
                    &mut tab.external_post_path_draft,
                    machine_file_dir,
                    pp_actions,
                );
            });
        },
    );

    render_preamble_postamble_card(
        right,
        &mut tab.machine,
        ctx_data.base_post_id,
        ctx_data.base_post_header,
        ctx_data.base_post_footer,
        &mut tab.preamble_draft,
        &mut tab.postamble_draft,
        pp_actions,
    );
}

fn render_rotary_tab(
    right: &mut egui::Ui,
    tab: &mut MachineEditorDocTab,
    ctx_data: &MachineEditorPanelCtx<'_>,
    machine_file_dir: Option<&std::path::Path>,
    dirty: &mut bool,
    pp_actions: &mut PreambleAndPostActions,
) {
    let m = &mut tab.machine;
    section_card(
        right,
        "machine_rotary_card",
        "4th-Axis Rotary Module",
        true,
        |ui| {
            let mut has_rotary = m.rotary.is_some();
            if ui
                .checkbox(&mut has_rotary, "Equipped with 4th-Axis Rotary Module")
                .changed()
            {
                if has_rotary {
                    m.rotary = Some(MachineRotaryDefaults {
                        axis: "A".to_string(),
                        max_stock_diameter_mm: 92.0,
                        max_stock_length_mm: 200.0,
                        chuck_diameter_mm: 50.0,
                        chuck_length_mm: 20.0,
                        default_post_profile_4axis: Some("grblhal_4axis".to_string()),
                        default_post_profile_4axis_file: None,
                    });
                } else {
                    m.rotary = None;
                }
                *dirty = true;
            }

            if let Some(rot) = &mut m.rotary {
                ui.add_space(6.0);
                inspector_grid(ui, "machine_rotary_grid", |ui| {
                    grid_row(ui, "Rotary Axis", None, |ui| {
                        *dirty |= ui
                            .selectable_value(&mut rot.axis, "A".to_string(), "A-Axis (around X)")
                            .changed();
                        *dirty |= ui
                            .selectable_value(&mut rot.axis, "B".to_string(), "B-Axis (around Y)")
                            .changed();
                    });

                    grid_row(ui, "Max Stock Diameter / Length", None, |ui| {
                        *dirty |= ui
                            .add(
                                egui::DragValue::new(&mut rot.max_stock_diameter_mm)
                                    .speed(1.0)
                                    .range(5.0..=500.0)
                                    .prefix("D ")
                                    .suffix(" mm"),
                            )
                            .on_hover_text("Maximum stock swing diameter over the rotary bed (mm)")
                            .changed();
                        *dirty |= ui
                            .add(
                                egui::DragValue::new(&mut rot.max_stock_length_mm)
                                    .speed(1.0)
                                    .range(10.0..=2000.0)
                                    .prefix("L ")
                                    .suffix(" mm"),
                            )
                            .on_hover_text(
                                "Maximum cylindrical stock length between chuck and tailstock (mm)",
                            )
                            .changed();
                    });

                    grid_row(ui, "Chuck Diameter / Length", None, |ui| {
                        *dirty |= ui
                            .add(
                                egui::DragValue::new(&mut rot.chuck_diameter_mm)
                                    .speed(1.0)
                                    .range(10.0..=300.0)
                                    .prefix("D ")
                                    .suffix(" mm"),
                            )
                            .on_hover_text(
                                "Outer diameter of the rotary chuck jaws used for collision checks (mm)",
                            )
                            .changed();
                        *dirty |= ui
                            .add(
                                egui::DragValue::new(&mut rot.chuck_length_mm)
                                    .speed(1.0)
                                    .range(0.0..=200.0)
                                    .prefix("L ")
                                    .suffix(" mm"),
                            )
                            .on_hover_text(
                                "Axial length of the rotary chuck body protruding along the rotary axis (mm)",
                            )
                            .changed();
                    });

                    grid_row(ui, "Max Rotary Slew", None, |ui| {
                        *dirty |= ui
                            .add(
                                egui::DragValue::new(&mut m.kinematics.max_rotary_rate_deg_min)
                                    .speed(100.0)
                                    .range(60.0..=36_000.0)
                                    .suffix(" deg/min"),
                            )
                            .on_hover_text(
                                "Maximum angular slew speed of the 4th-axis rotary table (deg/min)",
                            )
                            .changed();
                    });

                    render_default_4axis_post_source_row(
                        ui,
                        rot,
                        ctx_data.available_posts,
                        &mut tab.post_4axis_source_mode,
                        &mut tab.external_post_4axis_path_draft,
                        machine_file_dir,
                        pp_actions,
                    );
                });
            } else {
                ui.add_space(4.0);
                ui.weak(
                    "3-axis configuration. Enable above to configure 4th-axis rotary stock envelope, chuck collision geometry, and default 4-axis post profile.",
                );
            }
        },
    );
}

fn render_tools_tab(
    right: &mut egui::Ui,
    tab: &mut MachineEditorDocTab,
    ctx_data: &MachineEditorPanelCtx<'_>,
    m_id_copy: &str,
    dirty: &mut bool,
    actions: &mut MachineEditorPanelActions,
) {
    let mut copy_from_idx_and_tool: Option<(usize, usize)> = None;
    section_card(
        right,
        "machine_tools_card",
        "Machine Tool Set",
        true,
        |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button("Open in Tool Library ->")
                    .on_hover_text(
                        "Open the Tool Library Manager focused on this machine's tool set",
                    )
                    .clicked()
                {
                    actions.open_tool_library_for_machine = Some(m_id_copy.to_string());
                }
                if ctx_data.library_machines.len() > 1 {
                    if tab.copy_source_machine_idx >= ctx_data.library_machines.len() {
                        tab.copy_source_machine_idx = 0;
                    }
                    ui.separator();
                    ui.label("Copy tool from:");
                    egui::ComboBox::from_id_salt("copy_tool_src_machine")
                        .selected_text(&ctx_data.library_machines[tab.copy_source_machine_idx].name)
                        .show_ui(ui, |ui| {
                            for (i, other) in ctx_data.library_machines.iter().enumerate() {
                                ui.selectable_value(
                                    &mut tab.copy_source_machine_idx,
                                    i,
                                    &other.name,
                                )
                                .on_hover_text("Choose source machine to copy a cutting tool from");
                            }
                        });
                    ui.menu_button("+ Add Tool", |ui| {
                        for (t_idx, tool) in ctx_data.library_machines[tab.copy_source_machine_idx]
                            .tools
                            .iter()
                            .enumerate()
                        {
                            if ui
                                .button(format!("T{} {}", tool.tool_number, tool.name))
                                .on_hover_text("Copy this tool and its presets into this machine")
                                .clicked()
                            {
                                copy_from_idx_and_tool = Some((tab.copy_source_machine_idx, t_idx));
                                ui.close();
                            }
                        }
                    });
                }
            });
            ui.add_space(6.0);
            if tab.machine.tools.is_empty() {
                ui.weak("No preferred tools assigned to this machine.");
            } else {
                for tool in &tab.machine.tools {
                    ui.label(format!(
                    "T{:<2}  {}  --  {} | D{:.3} mm | LOC {:.1} mm | Shank D{:.3} mm ({} preset{})",
                    tool.tool_number,
                    tool.name,
                    tool.geometry.kind_label(),
                    tool.geometry.cutting_diameter_mm(),
                    tool.geometry.flute_length_mm(),
                    tool.geometry.shank_diameter_mm(),
                    tool.presets.len(),
                    if tool.presets.len() == 1 { "" } else { "s" }
                ));
                }
            }
        },
    );

    if let Some((src_m_idx, src_t_idx)) = copy_from_idx_and_tool
        && let Some(src_tool) = ctx_data
            .library_machines
            .get(src_m_idx)
            .and_then(|m| m.tools.get(src_t_idx))
    {
        let mut copied = src_tool.clone();
        let dst = &mut tab.machine;
        let next_t = dst.tools.iter().map(|t| t.tool_number).max().unwrap_or(0) + 1;
        copied.tool_number = next_t;
        copied.length_offset_number = next_t;
        copied.diameter_offset_number = next_t;
        if dst.tools.iter().any(|t| t.id == copied.id) {
            copied.id = chip_tools::ToolId(format!("{}_t{next_t}", copied.id.0));
        }
        dst.tools.push(copied);
        dst.sort_tools_deterministically();
        *dirty = true;
    }
}

struct MachineSearchRow {
    #[allow(dead_code)]
    idx: usize,
    id: String,
    label: String,
    name_lc: String,
    id_lc: String,
    manufacturer_lc: String,
    description_lc: String,
}

impl MachineSearchRow {
    fn matches(&self, query_lc: &str) -> bool {
        query_lc.is_empty()
            || self.name_lc.contains(query_lc)
            || self.id_lc.contains(query_lc)
            || self.manufacturer_lc.contains(query_lc)
            || self.description_lc.contains(query_lc)
    }
}

fn format_shank_mm(dia_mm: f64) -> String {
    let raw = format!("{dia_mm:.3}");
    raw.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests;
