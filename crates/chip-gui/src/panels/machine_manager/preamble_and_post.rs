//! Default Post-Processor zero-ambiguity source selector (`PresetId` vs. external `.post.toml`
//! `File`), machine Preamble & Postamble G-code editor card, and bounded post-switch divergence
//! confirmation modal (`p64-m2`).

use std::path::Path;

use chip_machines::MachineDefinition;
use chip_post::{PostProfile, is_builtin_post_id};
use chip_project::PreambleSource;
use chip_tools::{POST_FILE_SUFFIX, PostProfileRef};

use crate::{
    app::machine_post_tabs::{PendingPostSwitchDivergence, PostRefSourceMode},
    theme::ThemeTokens,
    widgets::{
        BadgeTone, BannerKind, COMBO_COL_WIDTH, ModalShell, badge_pill, danger_button, grid_row,
        inline_banner, inspector_grid, modal_footer, primary_button, section_card,
    },
};

const MACHINE_COMBO_WIDTH: f32 = COMBO_COL_WIDTH + 40.0;

/// Stable `egui::Id` salt for the bounded Post-Switch Divergence Confirmation modal.
pub const POST_SWITCH_DIVERGENCE_WINDOW_ID: &str = "chipcutter_post_switch_divergence_modal";

/// Actions emitted by the Post-Processor source selector and Preamble/Postamble card.
#[derive(Debug, Default)]
pub struct PreambleAndPostActions {
    /// Requested switch of the machine's 3-axis default post-processor reference.
    pub request_switch_post_3axis: Option<PostProfileRef>,
    /// Requested switch of the machine's 4-axis default post-processor reference.
    pub request_switch_post_4axis: Option<PostProfileRef>,
    /// True when the user edited the preamble or postamble G-code text.
    pub gcode_edited: bool,
    /// True when the user clicked `Reset to Post Default`.
    pub reset_to_post_default: bool,
    /// Optional validation error message to display in the tab status banner.
    pub validation_error: Option<String>,
}

/// Resolution chosen by the user in the bounded Post-Switch Divergence Confirmation modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostSwitchDivergenceResolution {
    OverwriteWithNewPost,
    KeepCustomGCode,
    Cancel,
}

/// Renders the zero-ambiguity 3-axis Default Post-Processor row inside the Machine Editor's
/// Kinematics & Post card (`[Built-in Preset]` / `[Library Preset]` vs. `[External File: <path>]`,
/// with explicit `Select Preset...` and `Link .post.toml File...` controls).
#[allow(clippy::too_many_arguments)]
pub(super) fn render_default_post_source_row(
    ui: &mut egui::Ui,
    machine: &MachineDefinition,
    available_posts: &[PostProfile],
    source_mode: &mut PostRefSourceMode,
    external_path_draft: &mut String,
    machine_file_dir: Option<&Path>,
    actions: &mut PreambleAndPostActions,
) {
    let is_external = machine.default_post_profile_file.is_some();
    let badge_text = if let Some(ref rel) = machine.default_post_profile_file {
        format!("[External File: {rel}]")
    } else if is_builtin_post_id(&machine.default_post_profile) {
        "[Built-in Preset]".to_string()
    } else {
        "[Library Preset]".to_string()
    };
    let badge_tone = if is_external {
        BadgeTone::Info
    } else if is_builtin_post_id(&machine.default_post_profile) {
        BadgeTone::Neutral
    } else {
        BadgeTone::Accent
    };

    grid_row(
        ui,
        "Post Source",
        Some(
            "Choose either a library preset ID or an explicit external .post.toml file path (never both)",
        ),
        |ui| {
            ui.horizontal_wrapped(|ui| {
                badge_pill(ui, &badge_text, badge_tone);
                ui.add_space(4.0);
                if ui
                    .selectable_label(
                        *source_mode == PostRefSourceMode::LibraryPreset,
                        "Select Preset...",
                    )
                    .on_hover_text("Link to a built-in or user-library post-processor preset ID")
                    .clicked()
                {
                    *source_mode = PostRefSourceMode::LibraryPreset;
                    if machine.default_post_profile_file.is_some() {
                        let fallback_id = available_posts
                            .iter()
                            .find(|p| p.id == "grbl")
                            .or_else(|| available_posts.first())
                            .map_or_else(|| "grbl".to_string(), |p| p.id.clone());
                        if let Ok(r) = PostProfileRef::preset_id(fallback_id) {
                            actions.request_switch_post_3axis = Some(r);
                        }
                    }
                }
                if ui
                    .selectable_label(
                        *source_mode == PostRefSourceMode::ExternalFile,
                        "Link .post.toml File...",
                    )
                    .on_hover_text(
                        "Link to an explicit portable .post.toml file path relative to this machine file",
                    )
                    .clicked()
                {
                    *source_mode = PostRefSourceMode::ExternalFile;
                    if external_path_draft.trim().is_empty() {
                        *external_path_draft = machine
                            .default_post_profile_file
                            .clone()
                            .unwrap_or_else(|| "../posts/shop.post.toml".to_string());
                    }
                }
            });
        },
    );

    match *source_mode {
        PostRefSourceMode::LibraryPreset => {
            grid_row(
                ui,
                "Default Post Profile",
                Some("Built-in or user-library post-processor preset ID"),
                |ui| {
                    let cur_id = if machine.default_post_profile.is_empty() {
                        "(none)"
                    } else {
                        machine.default_post_profile.as_str()
                    };
                    egui::ComboBox::from_id_salt("machine_post_combo")
                        .width(MACHINE_COMBO_WIDTH)
                        .selected_text(cur_id)
                        .show_ui(ui, |ui| {
                            for p in available_posts {
                                let is_sel = machine.default_post_profile_file.is_none()
                                    && machine.default_post_profile.eq_ignore_ascii_case(&p.id);
                                if ui
                                    .selectable_label(is_sel, format!("{} ({})", p.name, p.id))
                                    .on_hover_text("Assign this post-processor as the machine default")
                                    .clicked()
                                    && !is_sel
                                {
                                    match PostProfileRef::preset_id(&p.id) {
                                        Ok(r) => actions.request_switch_post_3axis = Some(r),
                                        Err(e) => actions.validation_error = Some(e.to_string()),
                                    }
                                }
                            }
                        })
                        .response
                        .on_hover_text(
                            "Default G-code post-processor profile applied to new Setups on this machine",
                        );
                },
            );
        }
        PostRefSourceMode::ExternalFile => {
            grid_row(
                ui,
                "External .post.toml",
                Some("Relative path to a .post.toml file (e.g., ../posts/shop.post.toml)"),
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let edit = ui
                            .add(
                                egui::TextEdit::singleline(external_path_draft)
                                    .id_salt("machine_ext_post_path_edit")
                                    .desired_width(MACHINE_COMBO_WIDTH)
                                    .hint_text("../posts/custom.post.toml"),
                            )
                            .on_hover_text(
                                "Explicit relative .post.toml path; clears preset ID automatically",
                            );
                        let enter =
                            edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if ui
                            .small_button("Browse...")
                            .on_hover_text("Pick a .post.toml file on disk")
                            .clicked()
                            && let Some(picked) = rfd::FileDialog::new()
                                .add_filter("ChipCutter Post Profile", &["toml"])
                                .pick_file()
                        {
                            let rel = relativize_profile_path(machine_file_dir, &picked);
                            *external_path_draft = rel;
                            match PostProfileRef::file_from_machine(external_path_draft.trim()) {
                                Ok(r) => actions.request_switch_post_3axis = Some(r),
                                Err(e) => actions.validation_error = Some(e.to_string()),
                            }
                        }
                        if ui
                            .small_button("Apply File Link")
                            .on_hover_text(
                                "Link this .post.toml file as the default post-processor",
                            )
                            .clicked()
                            || enter
                        {
                            let raw = external_path_draft.trim();
                            if !raw.ends_with(POST_FILE_SUFFIX) {
                                actions.validation_error = Some(format!(
                                    "External post path must end with '{POST_FILE_SUFFIX}'."
                                ));
                            } else {
                                match PostProfileRef::file_from_machine(raw) {
                                    Ok(r) => actions.request_switch_post_3axis = Some(r),
                                    Err(e) => actions.validation_error = Some(e.to_string()),
                                }
                            }
                        }
                    });
                },
            );
        }
    }
}

/// Renders the zero-ambiguity 4-axis Default Post-Processor row inside the 4th-Axis Rotary card.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_default_4axis_post_source_row(
    ui: &mut egui::Ui,
    rot: &chip_machines::MachineRotaryDefaults,
    available_posts: &[PostProfile],
    source_mode: &mut PostRefSourceMode,
    external_path_draft: &mut String,
    machine_file_dir: Option<&Path>,
    actions: &mut PreambleAndPostActions,
) {
    let is_external = rot.default_post_profile_4axis_file.is_some();
    let cur_p4 = rot
        .default_post_profile_4axis
        .as_deref()
        .unwrap_or("linuxcnc_4axis");
    let badge_text = if let Some(ref rel) = rot.default_post_profile_4axis_file {
        format!("[External File: {rel}]")
    } else if is_builtin_post_id(cur_p4) {
        "[Built-in Preset]".to_string()
    } else {
        "[Library Preset]".to_string()
    };

    grid_row(ui, "4-Axis Post Source", None, |ui| {
        ui.horizontal_wrapped(|ui| {
            badge_pill(
                ui,
                &badge_text,
                if is_external {
                    BadgeTone::Info
                } else {
                    BadgeTone::Neutral
                },
            );
            if ui
                .selectable_label(
                    *source_mode == PostRefSourceMode::LibraryPreset,
                    "Select Preset...",
                )
                .clicked()
            {
                *source_mode = PostRefSourceMode::LibraryPreset;
            }
            if ui
                .selectable_label(
                    *source_mode == PostRefSourceMode::ExternalFile,
                    "Link .post.toml File...",
                )
                .clicked()
            {
                *source_mode = PostRefSourceMode::ExternalFile;
                if external_path_draft.trim().is_empty() {
                    *external_path_draft = rot
                        .default_post_profile_4axis_file
                        .clone()
                        .unwrap_or_else(|| "../posts/shop_4axis.post.toml".to_string());
                }
            }
        });
    });

    match *source_mode {
        PostRefSourceMode::LibraryPreset => {
            grid_row(ui, "Default 4-Axis Post", None, |ui| {
                egui::ComboBox::from_id_salt("machine_4ax_post_combo")
                    .width(MACHINE_COMBO_WIDTH)
                    .selected_text(cur_p4)
                    .show_ui(ui, |ui| {
                        for p in available_posts.iter().filter(|p| p.rotary.enabled) {
                            let is_sel =
                                rot.default_post_profile_4axis_file.is_none() && cur_p4 == p.id;
                            if ui
                                .selectable_label(is_sel, format!("{} ({})", p.name, p.id))
                                .on_hover_text(
                                    "Select default 4-axis post-processor for this machine",
                                )
                                .clicked()
                                && !is_sel
                            {
                                match PostProfileRef::preset_id(&p.id) {
                                    Ok(r) => actions.request_switch_post_4axis = Some(r),
                                    Err(e) => actions.validation_error = Some(e.to_string()),
                                }
                            }
                        }
                    });
            });
        }
        PostRefSourceMode::ExternalFile => {
            grid_row(ui, "External 4-Axis .post.toml", None, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(external_path_draft)
                            .id_salt("machine_ext_post_4ax_path_edit")
                            .desired_width(MACHINE_COMBO_WIDTH)
                            .hint_text("../posts/custom_4axis.post.toml"),
                    );
                    if ui.small_button("Browse...").clicked()
                        && let Some(picked) = rfd::FileDialog::new()
                            .add_filter("ChipCutter Post Profile", &["toml"])
                            .pick_file()
                    {
                        *external_path_draft = relativize_profile_path(machine_file_dir, &picked);
                        match PostProfileRef::file_from_machine(external_path_draft.trim()) {
                            Ok(r) => actions.request_switch_post_4axis = Some(r),
                            Err(e) => actions.validation_error = Some(e.to_string()),
                        }
                    }
                    if ui.small_button("Apply File Link").clicked() {
                        match PostProfileRef::file_from_machine(external_path_draft.trim()) {
                            Ok(r) => actions.request_switch_post_4axis = Some(r),
                            Err(e) => actions.validation_error = Some(e.to_string()),
                        }
                    }
                });
            });
        }
    }
}

/// Renders the **Preamble & Postamble G-Code** section card inside a Machine Definition document tab.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_preamble_postamble_card(
    ui: &mut egui::Ui,
    machine: &mut MachineDefinition,
    base_post_id: &str,
    base_post_header: &[String],
    base_post_footer: &[String],
    preamble_draft: &mut String,
    postamble_draft: &mut String,
    actions: &mut PreambleAndPostActions,
) {
    let source = if machine.has_custom_program_gcode() {
        PreambleSource::CustomOverride
    } else {
        PreambleSource::InheritedFromPost
    };
    let (badge_text, badge_tone) = match source {
        PreambleSource::InheritedFromPost => (
            format!("[Inherited from {base_post_id}]"),
            BadgeTone::Neutral,
        ),
        PreambleSource::CustomOverride => ("[Custom Override]".to_string(), BadgeTone::Warn),
    };

    section_card(
        ui,
        "machine_preamble_postamble_card",
        "Preamble & Postamble G-Code",
        true,
        |ui| {
            ui.horizontal_wrapped(|ui| {
                badge_pill(ui, &badge_text, badge_tone);
                ui.add_space(6.0);
                if ui
                    .add_enabled(
                        machine.has_custom_program_gcode(),
                        egui::Button::new("Reset to Post Default").small(),
                    )
                    .on_hover_text(
                        "Clear custom machine preamble/postamble overrides and inherit lines from the linked post-processor",
                    )
                    .on_disabled_hover_text("Already inheriting preamble and postamble from the linked post-processor")
                    .clicked()
                {
                    actions.reset_to_post_default = true;
                }
            });
            ui.add_space(6.0);

            inspector_grid(ui, "machine_preamble_postamble_grid", |ui| {
                grid_row(
                    ui,
                    "Preamble (Header)",
                    Some(
                        "G-code lines emitted at the start of every program (one block per line; editing overrides the post-processor default)",
                    ),
                    |ui| {
                        let resp = ui
                            .add(
                                egui::TextEdit::multiline(preamble_draft)
                                    .id_salt("machine_preamble_edit")
                                    .code_editor()
                                    .desired_rows(4)
                                    .desired_width(360.0),
                            )
                            .on_hover_text(
                                "Program header G-code lines (one per line). Editing a built-in machine auto-forks a custom copy.",
                            );
                        if resp.changed() {
                            if let Some(err) = validate_multiline_gcode(preamble_draft, "Preamble")
                            {
                                actions.validation_error = Some(err);
                            } else {
                                let lines = split_gcode_lines(preamble_draft);
                                if lines == base_post_header
                                    && machine.program_header_override.is_none()
                                {
                                    // Unchanged from inherited default
                                } else {
                                    machine.program_header_override = Some(lines);
                                    actions.gcode_edited = true;
                                }
                            }
                        }
                    },
                );

                grid_row(
                    ui,
                    "Postamble (Footer)",
                    Some(
                        "G-code lines emitted at the end of every program (one block per line; editing overrides the post-processor default)",
                    ),
                    |ui| {
                        let resp = ui
                            .add(
                                egui::TextEdit::multiline(postamble_draft)
                                    .id_salt("machine_postamble_edit")
                                    .code_editor()
                                    .desired_rows(4)
                                    .desired_width(360.0),
                            )
                            .on_hover_text(
                                "Program footer G-code lines (one per line). Editing a built-in machine auto-forks a custom copy.",
                            );
                        if resp.changed() {
                            if let Some(err) =
                                validate_multiline_gcode(postamble_draft, "Postamble")
                            {
                                actions.validation_error = Some(err);
                            } else {
                                let lines = split_gcode_lines(postamble_draft);
                                if lines == base_post_footer
                                    && machine.program_footer_override.is_none()
                                {
                                    // Unchanged from inherited default
                                } else {
                                    machine.program_footer_override = Some(lines);
                                    actions.gcode_edited = true;
                                }
                            }
                        }
                    },
                );
            });
        },
    );
}

/// Renders the bounded `ModalShell` confirmation dialog when switching a machine's default
/// post-processor while custom preamble/postamble G-code diverges from the previous post defaults.
pub fn show_post_switch_divergence_modal_ui(
    ctx: &egui::Context,
    pending: &PendingPostSwitchDivergence,
) -> Option<PostSwitchDivergenceResolution> {
    let tok = ThemeTokens::from_ctx(ctx);
    let mut keep_open = true;
    let mut cancel_clicked = false;
    let mut keep_clicked = false;
    let mut overwrite_clicked = false;

    let _ = ModalShell::new(
        POST_SWITCH_DIVERGENCE_WINDOW_ID,
        "Post-Processor Preamble / Postamble Conflict",
    )
    .fixed_width(580.0)
    .resizable(false)
    .show(
        ctx,
        &mut keep_open,
        |ui| {
            inline_banner(
                ui,
                BannerKind::Warn,
                format!(
                    "Switching default post-processor from '{}' to '{}', but this machine has custom Preamble / Postamble G-code that differs from '{}' defaults.",
                    pending.current_post_id, pending.new_post_id, pending.current_post_id
                ),
            );
            ui.add_space(8.0);

            egui::ScrollArea::vertical()
                .id_salt("post_switch_divergence_diff_scroll")
                .max_height(240.0)
                .show(ui, |ui| {
                    ui.columns(2, |cols| {
                        cols[0].strong("Current Custom Machine G-Code");
                        cols[0].add_space(4.0);
                        cols[0].label(
                            egui::RichText::new("Preamble:")
                                .small()
                                .color(tok.text_muted),
                        );
                        render_gcode_block_preview(
                            &mut cols[0],
                            &tok,
                            &pending.divergence.current_header,
                        );
                        cols[0].add_space(4.0);
                        cols[0].label(
                            egui::RichText::new("Postamble:")
                                .small()
                                .color(tok.text_muted),
                        );
                        render_gcode_block_preview(
                            &mut cols[0],
                            &tok,
                            &pending.divergence.current_footer,
                        );

                        cols[1].strong(format!("New Post Defaults ({})", pending.new_post_id));
                        cols[1].add_space(4.0);
                        cols[1].label(
                            egui::RichText::new("Preamble:")
                                .small()
                                .color(tok.text_muted),
                        );
                        render_gcode_block_preview(
                            &mut cols[1],
                            &tok,
                            &pending.divergence.new_post_header,
                        );
                        cols[1].add_space(4.0);
                        cols[1].label(
                            egui::RichText::new("Postamble:")
                                .small()
                                .color(tok.text_muted),
                        );
                        render_gcode_block_preview(
                            &mut cols[1],
                            &tok,
                            &pending.divergence.new_post_footer,
                        );
                    });
                });
        },
        |ui| {
            modal_footer(
                ui,
                |ui| {
                    if ui
                        .button("Cancel")
                        .on_hover_text("Abort switching post-processor and keep current settings")
                        .clicked()
                    {
                        cancel_clicked = true;
                    }
                },
                |ui| {
                    if ui
                        .button("Keep Custom G-Code")
                        .on_hover_text(
                            "Switch post-processor while keeping this machine's custom preamble and postamble",
                        )
                        .clicked()
                    {
                        keep_clicked = true;
                    }
                    if danger_button(ui, "Overwrite with New Post G-Code")
                        .on_hover_text(
                            "Switch post-processor and reset preamble/postamble to inherit the new post's defaults",
                        )
                        .clicked()
                    {
                        overwrite_clicked = true;
                    }
                    let _ = primary_button;
                },
            );
        },
    );

    if overwrite_clicked {
        Some(PostSwitchDivergenceResolution::OverwriteWithNewPost)
    } else if keep_clicked {
        Some(PostSwitchDivergenceResolution::KeepCustomGCode)
    } else if cancel_clicked || !keep_open {
        Some(PostSwitchDivergenceResolution::Cancel)
    } else {
        None
    }
}

fn render_gcode_block_preview(ui: &mut egui::Ui, tok: &ThemeTokens, lines: &[String]) {
    let text = if lines.is_empty() {
        "(empty)".to_string()
    } else {
        lines.join("\n")
    };
    egui::Frame::NONE
        .fill(tok.panel_bg)
        .stroke(egui::Stroke::new(1.0, tok.border))
        .corner_radius(egui::CornerRadius::same(4))
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            ui.set_min_width(240.0);
            ui.label(egui::RichText::new(text).monospace().small());
        });
}

/// Joins G-code lines for multiline `TextEdit` display.
#[must_use]
pub fn join_gcode_lines(lines: &[String]) -> String {
    lines.join("\n")
}

/// Splits multiline `TextEdit` text into clean G-code lines (`\r` stripped).
#[must_use]
pub fn split_gcode_lines(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    text.split('\n')
        .map(|l| l.trim_end_matches('\r').to_string())
        .collect()
}

fn validate_multiline_gcode(text: &str, label: &str) -> Option<String> {
    for (idx, line) in text.split('\n').enumerate() {
        let clean = line.trim_end_matches('\r');
        if clean.chars().any(char::is_control) {
            return Some(format!(
                "{label} line {} contains forbidden ASCII control characters.",
                idx + 1
            ));
        }
    }
    None
}

fn relativize_profile_path(base_dir: Option<&Path>, picked: &Path) -> String {
    if let Some(base) = base_dir {
        if let Ok(rel) = picked.strip_prefix(base) {
            return rel.to_string_lossy().replace('\\', "/");
        }
        if let Some(parent) = base.parent()
            && let Ok(rel) = picked.strip_prefix(parent)
        {
            return format!("../{}", rel.to_string_lossy().replace('\\', "/"));
        }
    }
    picked
        .file_name()
        .map(|f| format!("../posts/{}", f.to_string_lossy()))
        .unwrap_or_else(|| picked.to_string_lossy().replace('\\', "/"))
}
