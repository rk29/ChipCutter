//! Interactive **Two-Sided Flip-Jig Wizard**, **Vise-to-Fixture-Plate Dowel Flip Wizard**, and
//! **Auto Soft-Jaw Generator Wizard** modals (`chip-gui`, Milestones 63 & 109).
//!
//! Strict two-column layout with universal hover tooltips, shared [`WorkholdingWizardShell`]
//! (built on [`crate::widgets::ModalShell`]), live exact-geometry preview summary, single-step
//! `< 1 ms` Undo on Apply, and native / XDG-portal STL folder export.

mod fixture_plate;
mod flip_jig;
mod soft_jaws;

use chip_cam::WorkOffsetSlot;
use chip_project::FixturePlateApplyReport;
use chip_tools::{Tool, ToolId};

pub use fixture_plate::FixturePlateWizardModalState;
pub use flip_jig::FlipJigWizardModalState;
pub use soft_jaws::SoftJawWizardModalState;

use crate::{
    theme::ThemeTokens,
    widgets::{
        BannerKind, INPUT_COL_WIDTH, IconKind, ModalFooterAction, ModalShell, inline_banner,
        inline_icon, modal_footer, primary_icon_button, static_card,
    },
};

/// Outcome returned when the user applies the Flip-Jig Wizard.
pub struct FlipJigApplyResult {
    pub new_setup_idx: usize,
    pub log_message: String,
}

/// Outcome returned when the user applies the Vise-to-Fixture-Plate Dowel Flip Wizard.
pub struct FixturePlateApplyResult {
    pub focus_setup_idx: usize,
    pub report: FixturePlateApplyReport,
    pub log_message: String,
}

/// Outcome returned when the user applies or exports from the Auto Soft-Jaw Wizard.
pub struct SoftJawApplyResult {
    pub new_setup_idx: Option<usize>,
    pub log_message: String,
}

/// Shared guided wizard modal shell built on [`ModalShell`] with a scrollable configuration body,
/// unified Live Preview (`Ok` / `Err` / `None`) card, optional status banner, and Standard Desktop
/// Footer (`[Cancel]` left of rightmost Primary action, Escape-to-close enabled).
pub(super) struct WorkholdingWizardShell<'a> {
    pub id_salt: &'static str,
    pub title: &'a str,
    pub width: f32,
    pub header_icon: IconKind,
    pub header_label: &'a str,
    pub preview_title: &'a str,
    pub computing_label: &'a str,
    pub primary_label: &'a str,
    pub primary_tooltip: &'a str,
    pub primary_enabled: bool,
    pub cancel_tooltip: &'a str,
}

impl<'a> WorkholdingWizardShell<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn show<P>(
        self,
        ctx: &egui::Context,
        open: &mut bool,
        preview: &Option<Result<P, String>>,
        status_banner: Option<&(String, bool)>,
        add_config: impl FnOnce(&mut egui::Ui),
        add_preview_ok: impl FnOnce(&mut egui::Ui, &P),
        add_footer_left: impl FnOnce(&mut egui::Ui),
    ) -> ModalFooterAction {
        let avail_h = ctx.content_rect().height();
        let max_body_h = (avail_h - 320.0).clamp(380.0, 560.0);
        let default_h = (max_body_h + 260.0).min((avail_h - 40.0).max(480.0));
        let mut action = ModalFooterAction::None;
        let _ = ModalShell::new(self.id_salt, self.title)
            .fixed_width(self.width)
            .default_size([self.width + 24.0, default_h])
            .resizable(false)
            .scrollable_body(Some(max_body_h))
            .show(
                ctx,
                open,
                |ui| {
                    let tok = ThemeTokens::from_ui(ui);
                    ui.horizontal(|ui| {
                        inline_icon(ui, self.header_icon, tok.accent, 15.0);
                        ui.strong(self.header_label);
                    });
                    ui.add_space(4.0);
                    add_config(ui);
                },
                |ui| {
                    static_card(ui, Some(self.preview_title), |ui| match preview {
                        Some(Ok(plan)) => add_preview_ok(ui, plan),
                        Some(Err(err)) => inline_banner(ui, BannerKind::Error, err),
                        None => {
                            ui.weak(self.computing_label);
                        }
                    });
                    if let Some((msg, is_err)) = status_banner {
                        inline_banner(
                            ui,
                            if *is_err {
                                BannerKind::Error
                            } else {
                                BannerKind::Info
                            },
                            msg,
                        );
                        ui.add_space(4.0);
                    }
                    modal_footer(ui, add_footer_left, |ui| {
                        ui.add_enabled_ui(self.primary_enabled, |ui| {
                            if primary_icon_button(
                                ui,
                                IconKind::Sparkles,
                                self.primary_label,
                                self.primary_tooltip,
                            )
                            .clicked()
                            {
                                action = ModalFooterAction::Primary;
                            }
                        });
                        if ui
                            .button("Cancel")
                            .on_hover_text(self.cancel_tooltip)
                            .clicked()
                        {
                            action = ModalFooterAction::Cancel;
                        }
                    });
                },
            );
        if action == ModalFooterAction::Cancel {
            *open = false;
        }
        action
    }
}

pub(super) fn render_optional_tool_combo(
    ui: &mut egui::Ui,
    id_salt: &'static str,
    selected: &mut Option<ToolId>,
    tools: &[Tool],
    auto_hint: &str,
    hover: &str,
) -> bool {
    let prev = selected.clone();
    let sel_text = match selected {
        None => format!("Auto ({auto_hint})"),
        Some(tid) => tools
            .iter()
            .find(|t| &t.id == tid)
            .map(|t| format!("T{} {}", t.tool_number, t.name))
            .unwrap_or_else(|| tid.0.clone()),
    };
    egui::ComboBox::from_id_salt(id_salt)
        .width(INPUT_COL_WIDTH + 60.0)
        .truncate()
        .selected_text(sel_text)
        .show_ui(ui, |ui| {
            ui.selectable_value(selected, None, format!("Auto ({auto_hint})"))
                .on_hover_text(
                    "Automatically pick the best matching tool from the project library",
                );
            for t in tools {
                let lbl = format!("T{} {}", t.tool_number, t.name);
                ui.selectable_value(selected, Some(t.id.clone()), lbl)
                    .on_hover_text(format!("Force tool T{} ({})", t.tool_number, t.name));
            }
        })
        .response
        .on_hover_text(hover);
    *selected != prev
}

pub(super) fn render_optional_wcs_combo(
    ui: &mut egui::Ui,
    id_salt: &'static str,
    selected: &mut Option<WorkOffsetSlot>,
    auto_slot: WorkOffsetSlot,
    hover: &str,
) -> bool {
    let prev = *selected;
    let auto_lbl = format!("Auto ({})", auto_slot.short_code());
    let sel_text = match selected {
        None => auto_lbl.clone(),
        Some(slot) => slot.label().to_string(),
    };
    egui::ComboBox::from_id_salt(id_salt)
        .width(INPUT_COL_WIDTH + 60.0)
        .truncate()
        .selected_text(sel_text)
        .show_ui(ui, |ui| {
            ui.selectable_value(selected, None, auto_lbl)
                .on_hover_text("Automatically select the next unused work offset slot");
            for slot in WorkOffsetSlot::ALL {
                ui.selectable_value(selected, Some(slot), slot.label())
                    .on_hover_text(format!("Force work offset {}", slot.label()));
            }
        })
        .response
        .on_hover_text(hover);
    *selected != prev
}

#[cfg(test)]
mod tests;
