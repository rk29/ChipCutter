//! Bounded `ModalShell` confirmation dialog prompted when saving a Machine Definition that was
//! forked from a built-in preset while one or more open CAM setups still reference that built-in
//! machine (`p64-m6`).

use std::path::PathBuf;

use chip_machines::MachineDefinition;

use crate::{
    app::tabs::TabId,
    theme::ThemeTokens,
    widgets::{BannerKind, ModalShell, inline_banner, modal_footer, primary_button},
};

/// Stable `egui::Id` salt for the bounded Forked Machine Apply-to-Setups confirmation modal.
pub const FORKED_MACHINE_APPLY_WINDOW_ID: &str = "chipcutter_forked_machine_apply_modal";

/// Open CAM project tab and the names of its affected setups currently assigned to the built-in
/// machine that was forked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AffectedProjectSetups {
    pub tab_id: TabId,
    pub project_name: String,
    pub setup_names: Vec<String>,
}

/// Pending confirmation dialog payload shown after saving a forked built-in machine definition.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingForkedMachineApply {
    pub original_builtin_id: String,
    pub original_builtin_name: String,
    pub saved_machine: MachineDefinition,
    pub saved_path: PathBuf,
    pub affected_projects: Vec<AffectedProjectSetups>,
}

/// Resolution chosen by the user in the Apply-to-Setups confirmation modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForkedMachineApplyResolution {
    ApplyToListedSetups,
    KeepCurrentMachine,
}

/// Renders the bounded `ModalShell` confirmation dialog listing every affected setup by name and
/// offering **`Apply to Listed Setups`** vs. **`Keep Current Machine`**.
pub fn show_forked_machine_apply_modal_ui(
    ctx: &egui::Context,
    pending: &PendingForkedMachineApply,
) -> Option<ForkedMachineApplyResolution> {
    let tok = ThemeTokens::from_ctx(ctx);
    let mut keep_open = true;
    let mut apply_clicked = false;
    let mut keep_clicked = false;

    let total_setups: usize = pending
        .affected_projects
        .iter()
        .map(|p| p.setup_names.len())
        .sum();
    let multi_project = pending.affected_projects.len() > 1;

    let _ = ModalShell::new(
        FORKED_MACHINE_APPLY_WINDOW_ID,
        "Apply Custom Machine to Setups?",
    )
    .fixed_width(520.0)
    .resizable(false)
    .show(
        ctx,
        &mut keep_open,
        |ui| {
            inline_banner(
                ui,
                BannerKind::Info,
                format!(
                    "Saved custom machine '{}' (forked from '{}') to {}. Apply it to the {} affected setup(s) below?",
                    pending.saved_machine.name,
                    pending.original_builtin_name,
                    pending.saved_path.display(),
                    total_setups
                ),
            );
            ui.add_space(8.0);
            ui.strong(format!("Affected Setups ({total_setups}):"));
            ui.add_space(4.0);

            egui::Frame::NONE
                .fill(tok.panel_bg)
                .stroke(egui::Stroke::new(1.0, tok.border))
                .corner_radius(egui::CornerRadius::same(4))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_min_width(470.0);
                    egui::ScrollArea::vertical()
                        .id_salt("forked_machine_apply_setups_scroll")
                        .max_height(180.0)
                        .show(ui, |ui| {
                            for proj in &pending.affected_projects {
                                if multi_project {
                                    ui.label(
                                        egui::RichText::new(&proj.project_name)
                                            .strong()
                                            .color(tok.text_secondary),
                                    );
                                }
                                for setup_name in &proj.setup_names {
                                    ui.label(format!("- {setup_name}"));
                                }
                                if multi_project {
                                    ui.add_space(4.0);
                                }
                            }
                        });
                });
        },
        |ui| {
            modal_footer(
                ui,
                |ui| {
                    if ui
                        .button("Keep Current Machine")
                        .on_hover_text(
                            "Leave the listed setups assigned to the built-in machine preset",
                        )
                        .clicked()
                    {
                        keep_clicked = true;
                    }
                },
                |ui| {
                    if primary_button(ui, "Apply to Listed Setups")
                        .on_hover_text(
                            "Assign the newly saved custom machine definition to the listed setups",
                        )
                        .clicked()
                    {
                        apply_clicked = true;
                    }
                },
            );
        },
    );

    if apply_clicked {
        Some(ForkedMachineApplyResolution::ApplyToListedSetups)
    } else if keep_clicked || !keep_open {
        Some(ForkedMachineApplyResolution::KeepCurrentMachine)
    } else {
        None
    }
}
