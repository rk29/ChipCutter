//! Interactive **Vise-to-Fixture-Plate Dowel Flip Wizard** modal (`chip-gui`, Milestone 109).
//!
//! Strict two-column layout with universal hover tooltips, live exact-geometry preview summary
//! (`N × pitch` spacing, flip-invariance check, pin & clamp grid coordinates, stock expansion),
//! single-step atomic Undo on Apply, and dialog-free headless execution for `headless_fixture_plate`.

use chip_cad::CadDocument;
use chip_cam::{FixtureGridPattern, FixturePlatePreset, PinWcsZDatum, WorkOffsetSlot};
use chip_project::{
    FixturePlateApplyReport, FixturePlateWorkflowConfig, FixturePlateWorkflowPlan, FlipAxis,
    FlipJigPinCount, ProjectDocument, UndoHistory, apply_fixture_plate_workflow_plan,
    build_fixture_plate_workflow, next_unique_setup_id_with_base, next_work_offset_slot,
    pick_flat_endmill_id, pick_pin_tool,
};

use super::{
    FixturePlateApplyResult, edit_length_mm, render_optional_tool_combo, render_optional_wcs_combo,
};
use crate::{
    theme::ThemeTokens,
    widgets::{
        BannerKind, INPUT_COL_WIDTH, IconKind, grid_row, inline_banner, inline_icon,
        inspector_grid, primary_icon_button, static_card,
    },
};

/// Modal state for the **Vise-to-Fixture-Plate Dowel Flip Wizard**.
pub struct FixturePlateWizardModalState {
    pub open: bool,
    pub setup_idx: usize,
    pub config: FixturePlateWorkflowConfig,
    pub vise_prep_wcs_slot_override: Option<WorkOffsetSlot>,
    pub setup2_wcs_slot_override: Option<WorkOffsetSlot>,
    cached_preview: Option<Result<FixturePlateWorkflowPlan, String>>,
    dirty_preview: bool,
}

impl Default for FixturePlateWizardModalState {
    fn default() -> Self {
        Self {
            open: false,
            setup_idx: 0,
            config: FixturePlateWorkflowConfig::default(),
            vise_prep_wcs_slot_override: None,
            setup2_wcs_slot_override: None,
            cached_preview: None,
            dirty_preview: true,
        }
    }
}

impl FixturePlateWizardModalState {
    pub fn open_for_setup(&mut self, setup_idx: usize) {
        self.setup_idx = setup_idx;
        self.open = true;
        self.dirty_preview = true;
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        history: &mut UndoHistory,
    ) -> Option<FixturePlateApplyResult> {
        if !self.open {
            return None;
        }
        if project.setups.is_empty() {
            self.open = false;
            return None;
        }
        if self.setup_idx >= project.setups.len() {
            self.setup_idx = 0;
        }

        if self.dirty_preview {
            self.recompute_preview(project, cad_doc);
        }

        let mut keep_open = self.open;
        let mut apply_clicked = false;
        let mut close_clicked = false;
        let display_unit = project.display_units;

        egui::Window::new("Vise-to-Fixture-Plate Dowel Flip Wizard")
            .id(egui::Id::unique("chipcutter_fixture_plate_wizard_modal"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(570.0)
            .open(&mut keep_open)
            .show(ctx, |ui| {
                let tok = ThemeTokens::from_ui(ui);
                ui.set_min_width(540.0);

                ui.horizontal(|ui| {
                    inline_icon(ui, IconKind::Fixture, tok.accent, 15.0);
                    ui.strong(format!(
                        "Source Setup (Setup 1): {}",
                        project.setups[self.setup_idx].name
                    ));
                });
                ui.add_space(4.0);

                egui::ScrollArea::vertical()
                    .max_height(360.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        self.render_config_card(ui, project, display_unit);
                    });

                ui.add_space(5.0);
                self.render_preview_card(ui, display_unit);

                ui.add_space(6.0);
                ui.separator();
                ui.horizontal(|ui| {
                    let can_apply = matches!(self.cached_preview, Some(Ok(_)));
                    ui.add_enabled_ui(can_apply, |ui| {
                        if primary_icon_button(
                            ui,
                            IconKind::Sparkles,
                            "Apply to Project",
                            "Insert Setup 0 vise dowel prep (optional), Setup 1 modular plate + pins/clamps + probed-pin WCS + ops, and 180°-flipped Setup 2 in a single Undo step",
                        )
                        .clicked()
                        {
                            apply_clicked = true;
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button("Cancel")
                            .on_hover_text(
                                "Close the Vise-to-Fixture-Plate Wizard without modifying the project",
                            )
                            .clicked()
                        {
                            close_clicked = true;
                        }
                    });
                });
            });

        if close_clicked {
            keep_open = false;
        }

        let mut result = None;
        if apply_clicked && let Some(Ok(plan)) = self.cached_preview.take() {
            history.record_before_edit("Apply Fixture-Plate Dowel Flip Wizard", None, project);
            let s_idx = self.setup_idx;
            let pin_count = plan.pin_grid_coords.len();
            let clamp_count = plan.clamp_grid_coords.len();
            let pitch_mm = plan.grid_pitch_mm;
            let pin_spacing_mm = plan.pin_spacing_mm;
            let flip_code = plan.flip_axis.short_code();
            let max_err = plan.max_flip_alignment_error_mm;
            if let Ok(report) = apply_fixture_plate_workflow_plan(project, s_idx, plan) {
                keep_open = false;
                let s1_name = project
                    .setups
                    .get(report.setup1_idx)
                    .map_or("Setup 1", |s| s.name.as_str());
                let s2_name = project
                    .setups
                    .get(report.setup2_idx)
                    .map_or("Setup 2", |s| s.name.as_str());
                let vise_note = if report.vise_prep_setup_idx.is_some() {
                    " + Setup 0 Vise Prep"
                } else {
                    ""
                };
                result = Some(FixturePlateApplyResult {
                    focus_setup_idx: report.setup1_idx,
                    report,
                    log_message: format!(
                        "[WORKHOLDING] Applied Fixture-Plate Dowel Flip Wizard ({flip_code} · pitch {pitch_mm:.2} mm · {pin_count} pins @ {pin_spacing_mm:.2} mm · {clamp_count} clamps · err {max_err:.2e} mm) -> '{s1_name}' & '{s2_name}'{vise_note}."
                    ),
                });
            }
        }

        self.open = keep_open;
        result
    }

    fn render_config_card(
        &mut self,
        ui: &mut egui::Ui,
        project: &ProjectDocument,
        display_unit: chip_math::DisplayUnit,
    ) {
        static_card(
            ui,
            Some("Modular Fixture Plate & Flip Configuration"),
            |ui| {
                let mut changed = false;
                inspector_grid(ui, "fp_wiz_grid", |ui| {
                    grid_row(
                        ui,
                        "Plate Preset",
                        Some(
                            "Standard SMW metric, imperial, micro, or custom modular tooling plate",
                        ),
                        |ui| {
                            let prev = self.config.plate_preset;
                            egui::ComboBox::from_id_salt("fpw_preset_cb")
                                .width(INPUT_COL_WIDTH + 90.0)
                                .truncate()
                                .selected_text(self.config.plate_preset.label())
                                .show_ui(ui, |ui| {
                                    for p in FixturePlatePreset::ALL {
                                        ui.selectable_value(
                                            &mut self.config.plate_preset,
                                            p,
                                            p.label(),
                                        )
                                        .on_hover_text(p.label());
                                    }
                                })
                                .response
                                .on_hover_text("Select modular fixture plate preset");
                            if self.config.plate_preset != prev {
                                let defaults = FixturePlateWorkflowConfig::for_preset(
                                    self.config.plate_preset,
                                );
                                self.config.hole_pattern = defaults.hole_pattern;
                                self.config.pin_diameter_mm = defaults.pin_diameter_mm;
                                self.config.pin_protrusion_mm = defaults.pin_protrusion_mm;
                                self.config.pin_bore_depth_mm = defaults.pin_bore_depth_mm;
                                self.config.pin_clearance_from_part_mm =
                                    defaults.pin_clearance_from_part_mm;
                                self.config.grid_pitch_mm = None;
                                self.config.plate_width_x_mm = None;
                                self.config.plate_depth_y_mm = None;
                                self.config.plate_thickness_mm = None;
                                changed = true;
                            }
                        },
                    );

                    grid_row(
                        ui,
                        "Hole Pattern",
                        Some(
                            "Rectangular (checkerboard, combined, rows) or staggered (+½ pitch X & Y) hole pattern",
                        ),
                        |ui| {
                            let mut pat = self
                                .config
                                .hole_pattern
                                .unwrap_or_else(|| self.config.plate_preset.default_pattern());
                            let prev = pat;
                            egui::ComboBox::from_id_salt("fpw_pattern_cb")
                                .width(INPUT_COL_WIDTH + 90.0)
                                .truncate()
                                .selected_text(pat.label())
                                .show_ui(ui, |ui| {
                                    for k in FixtureGridPattern::ALL {
                                        ui.selectable_value(&mut pat, k, k.label())
                                            .on_hover_text(k.label());
                                    }
                                })
                                .response
                                .on_hover_text("Select plate grid hole layout rule");
                            if pat != prev {
                                self.config.hole_pattern = Some(pat);
                                changed = true;
                            }
                        },
                    );

                    if self.config.plate_preset == FixturePlatePreset::Custom {
                        let mut pitch = self
                            .config
                            .grid_pitch_mm
                            .unwrap_or_else(|| self.config.plate_preset.default_pitch_mm());
                        grid_row(
                            ui,
                            "Custom Pitch",
                            Some("Custom center-to-center hole spacing on the modular plate"),
                            |ui| {
                                if edit_length_mm(
                                    ui,
                                    &mut pitch,
                                    4.0..=100.0,
                                    0.5,
                                    2,
                                    display_unit,
                                    "",
                                    "Custom grid pitch",
                                ) {
                                    self.config.grid_pitch_mm = Some(pitch);
                                    changed = true;
                                }
                            },
                        );
                    }

                    grid_row(
                        ui,
                        "Flip Axis",
                        Some(
                            "Axis around which the workpiece flips 180° between Setup 1 and Setup 2",
                        ),
                        |ui| {
                            let prev = self.config.flip_axis;
                            egui::ComboBox::from_id_salt("fpw_axis_cb")
                                .width(INPUT_COL_WIDTH + 90.0)
                                .selected_text(self.config.flip_axis.label())
                                .show_ui(ui, |ui| {
                                    for a in FlipAxis::ALL {
                                        ui.selectable_value(
                                            &mut self.config.flip_axis,
                                            a,
                                            a.label(),
                                        )
                                        .on_hover_text(a.label());
                                    }
                                })
                                .response
                                .on_hover_text("Select 180° flip axis (X or Y)");
                            if self.config.flip_axis != prev {
                                changed = true;
                            }
                        },
                    );

                    grid_row(
                        ui,
                        "Dowel Pins",
                        Some("2 flip-invariant pins on centerline or 4 symmetric mirrored pins"),
                        |ui| {
                            let prev = self.config.pin_count;
                            egui::ComboBox::from_id_salt("fpw_pincount_cb")
                                .width(INPUT_COL_WIDTH + 90.0)
                                .selected_text(self.config.pin_count.label())
                                .show_ui(ui, |ui| {
                                    for c in FlipJigPinCount::ALL {
                                        ui.selectable_value(
                                            &mut self.config.pin_count,
                                            c,
                                            c.label(),
                                        )
                                        .on_hover_text(c.label());
                                    }
                                })
                                .response
                                .on_hover_text(
                                    "Choose 2 on-axis pins or 4 symmetric mirrored pins",
                                );
                            if self.config.pin_count != prev {
                                changed = true;
                            }
                        },
                    );

                    grid_row(
                        ui,
                        "Bolt-Down Clamps",
                        Some(
                            "Number of low-profile grid-snapped bolt-down clamps to auto-place on threaded holes",
                        ),
                        |ui| {
                            ui.horizontal(|ui| {
                                for count in [0u8, 2u8, 4u8] {
                                    if ui
                                        .selectable_label(
                                            self.config.clamp_count == count,
                                            format!("{count}"),
                                        )
                                        .on_hover_text(format!(
                                            "Auto-place {count} low-profile bolt-down clamp(s)"
                                        ))
                                        .clicked()
                                        && self.config.clamp_count != count
                                    {
                                        self.config.clamp_count = count;
                                        changed = true;
                                    }
                                }
                            });
                        },
                    );

                    grid_row(
                        ui,
                        "Pin Diameter",
                        Some("Nominal precision ground dowel pin diameter"),
                        |ui| {
                            if edit_length_mm(
                                ui,
                                &mut self.config.pin_diameter_mm,
                                1.5..=20.0,
                                0.1,
                                2,
                                display_unit,
                                "",
                                "Nominal locating dowel pin diameter",
                            ) {
                                changed = true;
                            }
                        },
                    );

                    grid_row(
                        ui,
                        "Pin Protrusion",
                        Some(
                            "Height of locating dowel pins protruding above the fixture plate top",
                        ),
                        |ui| {
                            if edit_length_mm(
                                ui,
                                &mut self.config.pin_protrusion_mm,
                                1.0..=30.0,
                                0.25,
                                2,
                                display_unit,
                                "",
                                "Pin height above plate top surface",
                            ) {
                                if self.config.pin_bore_depth_mm
                                    < self.config.pin_protrusion_mm + 0.5
                                {
                                    self.config.pin_bore_depth_mm =
                                        self.config.pin_protrusion_mm + 1.5;
                                }
                                changed = true;
                            }
                        },
                    );

                    grid_row(
                        ui,
                        "Pin Bore Depth",
                        Some(
                            "Pre-bored dowel hole depth in stock (must be >= Pin Protrusion + 0.5 mm)",
                        ),
                        |ui| {
                            if edit_length_mm(
                                ui,
                                &mut self.config.pin_bore_depth_mm,
                                1.5..=50.0,
                                0.25,
                                2,
                                display_unit,
                                "",
                                "Dowel bore depth into rough billet",
                            ) {
                                changed = true;
                            }
                        },
                    );

                    grid_row(
                        ui,
                        "Pin Part Clearance",
                        Some("Minimum radial clearance outside the target part 2D silhouette"),
                        |ui| {
                            if edit_length_mm(
                                ui,
                                &mut self.config.pin_clearance_from_part_mm,
                                1.0..=40.0,
                                0.25,
                                2,
                                display_unit,
                                "",
                                "Minimum clearance from pin outer wall to part contour",
                            ) {
                                changed = true;
                            }
                        },
                    );

                    grid_row(
                        ui,
                        "Workflow Options",
                        Some(
                            "Toggle Vise Prep (Setup 0), Probed-Pin WCS, Localized Facing, Holding Tabs, and Probe Macro",
                        ),
                        |ui| {
                            ui.vertical(|ui| {
                            if ui
                                .checkbox(
                                    &mut self.config.include_vise_prep_setup,
                                    "Include Setup 0 (Vise Dowel-Prep for rough stock)",
                                )
                                .on_hover_text(
                                    "Pre-bore exact N × grid_pitch dowel holes in a machinist vise before transferring to the fixture plate",
                                )
                                .changed()
                            {
                                changed = true;
                            }
                            if ui
                                .checkbox(
                                    &mut self.config.anchor_wcs_to_reference_pin,
                                    "Anchor Setup 1 & 2 WCS to Probed Pin 1",
                                )
                                .on_hover_text(
                                    "Set WCS X0 Y0 directly on Pin 1 (uncheck to keep part/stock WCS with Pin 1 offset callouts)",
                                )
                                .changed()
                            {
                                changed = true;
                            }
                            if ui
                                .checkbox(
                                    &mut self.config.include_localized_facing,
                                    "Localized Facing Window (clear of pins & clamps)",
                                )
                                .on_hover_text(
                                    "Generate a Setup 1 Facing op constrained to a safe rectangular window inside pins & clamps",
                                )
                                .changed()
                            {
                                changed = true;
                            }
                            if ui
                                .checkbox(
                                    &mut self.config.include_perimeter_tabs,
                                    "Perimeter Holding Tabs (Contour2D)",
                                )
                                .on_hover_text(
                                    "Generate a Setup 1 outer profile contour with automatic holding tabs to retain the part",
                                )
                                .changed()
                            {
                                changed = true;
                            }
                            if ui
                                .checkbox(
                                    &mut self.config.include_setup2_hat_facing,
                                    "Setup 2 Bottom Hat-Removal Facing",
                                )
                                .on_hover_text(
                                    "Generate a Setup 2 facing op to remove bottom stock allowance after flipping",
                                )
                                .changed()
                            {
                                changed = true;
                            }
                            if ui
                                .checkbox(
                                    &mut self.config.emit_probe_datum_macro,
                                    "Emit Probe Macro Header in G-Code",
                                )
                                .on_hover_text(
                                    "Emit optional controller probing macro block for Reference Pin 1 in G-code output",
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        });
                        },
                    );

                    if self.config.anchor_wcs_to_reference_pin {
                        grid_row(
                            ui,
                            "Pin WCS Z Datum",
                            Some("Z = 0 touch-off surface when WCS XY is anchored to Pin 1"),
                            |ui| {
                                let prev = self.config.z_datum;
                                egui::ComboBox::from_id_salt("fpw_zdatum_cb")
                                    .width(INPUT_COL_WIDTH + 60.0)
                                    .selected_text(self.config.z_datum.label())
                                    .show_ui(ui, |ui| {
                                        for zd in PinWcsZDatum::ALL {
                                            ui.selectable_value(
                                                &mut self.config.z_datum,
                                                zd,
                                                zd.label(),
                                            )
                                            .on_hover_text(zd.label());
                                        }
                                    })
                                    .response
                                    .on_hover_text("Select Z0 touch-off plane for probed-pin WCS");
                                if self.config.z_datum != prev {
                                    changed = true;
                                }
                            },
                        );
                    }
                });

                ui.add_space(4.0);
                let auto_s2_slot = next_work_offset_slot(project);
                let hole_dia = self.config.pin_diameter_mm + self.config.pin_fit_clearance_mm;
                let (auto_pin_tid, _) = pick_pin_tool(&project.tools, hole_dia);
                let auto_pin_hint = auto_pin_tid
                    .as_ref()
                    .and_then(|id| project.tool(id))
                    .map(|t| format!("T{}", t.tool_number))
                    .unwrap_or_else(|| "None".to_string());
                let auto_mill_tid = pick_flat_endmill_id(&project.tools);
                let auto_mill_hint = auto_mill_tid
                    .as_ref()
                    .and_then(|id| project.tool(id))
                    .map(|t| format!("T{}", t.tool_number))
                    .unwrap_or_else(|| "None".to_string());

                egui::CollapsingHeader::new("Advanced Tool & WCS Overrides")
                    .id_salt("fpw_adv_overrides")
                    .default_open(false)
                    .show(ui, |ui| {
                        inspector_grid(ui, "fpw_adv_grid", |ui| {
                            grid_row(
                                ui,
                                "Pin Bore Tool",
                                Some("Optional tool override for Setup 0 dowel hole boring"),
                                |ui| {
                                    if render_optional_tool_combo(
                                        ui,
                                        "fpw_pin_tool_cb",
                                        &mut self.config.pin_tool_id,
                                        &project.tools,
                                        &auto_pin_hint,
                                        "Override automatic pin drill/endmill selection",
                                    ) {
                                        changed = true;
                                    }
                                },
                            );
                            grid_row(
                                ui,
                                "Milling Tool",
                                Some("Optional flat endmill override for facing & tabbed contour"),
                                |ui| {
                                    if render_optional_tool_combo(
                                        ui,
                                        "fpw_mill_tool_cb",
                                        &mut self.config.milling_tool_id,
                                        &project.tools,
                                        &auto_mill_hint,
                                        "Override automatic milling endmill selection",
                                    ) {
                                        changed = true;
                                    }
                                },
                            );
                            if self.config.include_vise_prep_setup {
                                grid_row(
                                    ui,
                                    "Setup 0 WCS",
                                    Some("Work offset slot for Setup 0 (Vise Dowel-Prep)"),
                                    |ui| {
                                        if render_optional_wcs_combo(
                                            ui,
                                            "fpw_s0_wcs_cb",
                                            &mut self.vise_prep_wcs_slot_override,
                                            WorkOffsetSlot::G54,
                                            "Override Setup 0 work offset slot (defaults to G54)",
                                        ) {
                                            if let Some(slot) = self.vise_prep_wcs_slot_override {
                                                self.config.vise_prep_wcs_slot = slot;
                                            }
                                            changed = true;
                                        }
                                    },
                                );
                            }
                            grid_row(
                                ui,
                                "Setup 2 WCS",
                                Some("Work offset slot for 180°-flipped Setup 2"),
                                |ui| {
                                    if render_optional_wcs_combo(
                                        ui,
                                        "fpw_s2_wcs_cb",
                                        &mut self.setup2_wcs_slot_override,
                                        auto_s2_slot,
                                        "Override Setup 2 work offset slot",
                                    ) {
                                        if let Some(slot) = self.setup2_wcs_slot_override {
                                            self.config.setup2_wcs_slot = slot;
                                        }
                                        changed = true;
                                    }
                                },
                            );
                        });
                    });

                if changed {
                    self.dirty_preview = true;
                }
            },
        );
    }

    fn render_preview_card(&self, ui: &mut egui::Ui, display_unit: chip_math::DisplayUnit) {
        static_card(
            ui,
            Some("Live Preview · Grid Spacing & Flip-Invariance Check"),
            |ui| match &self.cached_preview {
                Some(Ok(plan)) => {
                    let pitch_mult =
                        (plan.pin_spacing_mm / plan.grid_pitch_mm.max(1e-6)).round() as i64;
                    inline_banner(
                        ui,
                        BannerKind::Info,
                        format!(
                            "Flip-invariant grid verified (err = {:.2e} mm) · Pin spacing = {} ({pitch_mult} × {}) · Bore Ø = {}",
                            plan.max_flip_alignment_error_mm,
                            display_unit.format_length(plan.pin_spacing_mm),
                            display_unit.format_length(plan.grid_pitch_mm),
                            display_unit.format_length(plan.pin_hole_diameter_mm),
                        ),
                    );
                    ui.add_space(4.0);
                    let s1_pins: Vec<String> = plan
                        .pin_grid_coords
                        .iter()
                        .enumerate()
                        .map(|(i, c)| {
                            let tag = if i == 0 { " [Ref]" } else { "" };
                            format!("P{}({},{}){tag}", i + 1, c.col, c.row)
                        })
                        .collect();
                    ui.monospace(format!("Setup 1 Pins:   {}", s1_pins.join("  ")));
                    let s2_pins: Vec<String> = plan
                        .setup2_pin_grid_coords
                        .iter()
                        .enumerate()
                        .map(|(i, c)| format!("P{}({},{})", i + 1, c.col, c.row))
                        .collect();
                    ui.monospace(format!("Setup 2 Pins:   {}", s2_pins.join("  ")));
                    if !plan.clamp_grid_coords.is_empty() {
                        let s1_clamps: Vec<String> = plan
                            .clamp_grid_coords
                            .iter()
                            .enumerate()
                            .map(|(i, c)| format!("C{}({},{})", i + 1, c.col, c.row))
                            .collect();
                        ui.monospace(format!("Setup 1 Clamps: {}", s1_clamps.join("  ")));
                    }
                    ui.small(format!(
                        "Min part clearance: pins = {}{}",
                        display_unit.format_length(plan.min_pin_part_clearance_mm),
                        if plan.min_clamp_part_clearance_mm.is_finite() {
                            format!(
                                ", clamps = {}",
                                display_unit.format_length(plan.min_clamp_part_clearance_mm)
                            )
                        } else {
                            String::new()
                        },
                    ));
                    if plan.expanded_stock.is_some() {
                        ui.small(
                            "Raw stock XY will expand symmetrically to enclose pre-bored dowel pin walls.",
                        );
                    }
                    for w in &plan.warnings {
                        inline_banner(ui, BannerKind::Warn, w);
                    }
                }
                Some(Err(err)) => {
                    inline_banner(ui, BannerKind::Error, err);
                }
                None => {
                    ui.weak("Computing fixture-plate flip preview…");
                }
            },
        );
    }

    fn recompute_preview(&mut self, project: &ProjectDocument, cad_doc: &CadDocument) {
        let mut cfg = self.config.clone();
        if let Some(tid) = &cfg.pin_tool_id {
            cfg.pin_tool_diameter_mm = project.tool(tid).map(|t| t.geometry.cutting_diameter_mm());
        }
        if let Some(tid) = &cfg.milling_tool_id {
            cfg.milling_tool_diameter_mm =
                project.tool(tid).map(|t| t.geometry.cutting_diameter_mm());
        }
        cfg.vise_prep_setup_id = Some(next_unique_setup_id_with_base(
            project,
            "setup_0_vise_dowel_prep",
        ));
        cfg.vise_prep_wcs_slot = self
            .vise_prep_wcs_slot_override
            .unwrap_or(WorkOffsetSlot::G54);
        cfg.setup2_id = Some(next_unique_setup_id_with_base(
            project,
            "setup_2_plate_flip",
        ));
        cfg.setup2_wcs_slot = self
            .setup2_wcs_slot_override
            .unwrap_or_else(|| next_work_offset_slot(project));

        self.cached_preview = Some(
            build_fixture_plate_workflow(
                cad_doc,
                &project.setups[self.setup_idx],
                &project.sketches,
                &project.tools,
                project.display_units,
                &cfg,
            )
            .map_err(|e| e.to_string()),
        );
        self.dirty_preview = false;
    }

    /// Dialog-free headless execution of the Vise-to-Fixture-Plate Dowel Flip Wizard: builds and
    /// applies the plan to `project.setups[setup_idx]` with atomic Undo and returns the resulting
    /// [`FixturePlateApplyReport`].
    pub(crate) fn run_headless(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        setup_idx: usize,
        mut cfg: FixturePlateWorkflowConfig,
        history: &mut UndoHistory,
    ) -> Result<FixturePlateApplyReport, String> {
        if setup_idx >= project.setups.len() {
            return Err(format!("invalid setup index {setup_idx}"));
        }
        if cfg.vise_prep_setup_id.is_none() {
            cfg.vise_prep_setup_id = Some(next_unique_setup_id_with_base(
                project,
                "setup_0_vise_dowel_prep",
            ));
        }
        if cfg.setup2_id.is_none() {
            cfg.setup2_id = Some(next_unique_setup_id_with_base(
                project,
                "setup_2_plate_flip",
            ));
        }

        self.setup_idx = setup_idx;
        self.config = cfg.clone();
        self.dirty_preview = false;

        let plan = build_fixture_plate_workflow(
            cad_doc,
            &project.setups[setup_idx],
            &project.sketches,
            &project.tools,
            project.display_units,
            &cfg,
        )
        .map_err(|e| {
            let msg = e.to_string();
            self.cached_preview = Some(Err(msg.clone()));
            msg
        })?;

        self.cached_preview = Some(Ok(plan.clone()));
        history.record_before_edit("Apply Fixture-Plate Dowel Flip Wizard", None, project);
        apply_fixture_plate_workflow_plan(project, setup_idx, plan).map_err(|e| e.to_string())
    }
}
