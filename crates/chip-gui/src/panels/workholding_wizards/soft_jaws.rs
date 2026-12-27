use chip_cad::CadDocument;
use chip_cam::{ViseClampAxis, WorkOffsetSlot};
use chip_project::{
    CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession, QueryContext,
    SoftJawBoltPattern, SoftJawConfig, SoftJawOutputMode, SoftJawPlan, build_soft_jaw_plan,
    next_unique_setup_id_with_base, next_work_offset_slot, pick_flat_endmill_id,
};

use super::{
    SoftJawApplyResult, WorkholdingWizardShell, render_optional_tool_combo,
    render_optional_wcs_combo,
};
use crate::widgets::{
    BannerKind, INPUT_COL_WIDTH, IconKind, ModalFooterAction, drag_length_mm, grid_row,
    inline_banner, inspector_grid, static_card,
};

/// Modal state for the **Auto Soft-Jaw Generator Wizard**.
pub struct SoftJawWizardModalState {
    pub open: bool,
    pub setup_idx: usize,
    pub config: SoftJawConfig,
    pub wcs_slot_override: Option<WorkOffsetSlot>,
    bolt_preset_idx: usize,
    custom_spacing_mm: f64,
    custom_bolt_dia_mm: f64,
    custom_cbore_dia_mm: f64,
    custom_cbore_depth_mm: f64,
    cached_preview: Option<Result<SoftJawPlan, String>>,
    status_banner: Option<(String, bool)>,
    dirty_preview: bool,
}

impl Default for SoftJawWizardModalState {
    fn default() -> Self {
        Self {
            open: false,
            setup_idx: 0,
            config: SoftJawConfig::default(),
            wcs_slot_override: None,
            bolt_preset_idx: 2, // Milo 4"
            custom_spacing_mm: 63.5,
            custom_bolt_dia_mm: 8.5,
            custom_cbore_dia_mm: 14.0,
            custom_cbore_depth_mm: 8.5,
            cached_preview: None,
            status_banner: None,
            dirty_preview: true,
        }
    }
}

impl SoftJawWizardModalState {
    pub fn open_for_setup(&mut self, setup_idx: usize) {
        self.setup_idx = setup_idx;
        self.open = true;
        self.status_banner = None;
        self.dirty_preview = true;
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        doc_session: &mut ProjectSession,
        cad_doc: &CadDocument,
    ) -> Option<SoftJawApplyResult> {
        if !self.open {
            return None;
        }
        if doc_session.doc().setups.is_empty() {
            self.open = false;
            return None;
        }
        if self.setup_idx >= doc_session.doc().setups.len() {
            self.setup_idx = 0;
        }

        if self.dirty_preview {
            self.recompute_preview(doc_session.doc(), cad_doc);
        }

        let mut keep_open = self.open;
        let mut export_stl_clicked = false;
        let mut config_changed = false;
        let display_unit = doc_session.doc().display_units;
        let header_label = format!(
            "Target Part Setup: {}",
            doc_session.doc().setups[self.setup_idx].name
        );
        let has_setup = matches!(
            &self.cached_preview,
            Some(Ok(p)) if p.machining_setup.is_some()
        );
        let has_stl = matches!(
            &self.cached_preview,
            Some(Ok(p)) if p.fixed_jaw_stl.is_some() && p.movable_jaw_stl.is_some()
        );
        let project_ref = doc_session.doc();

        let action = WorkholdingWizardShell {
            id_salt: "chipcutter_soft_jaw_wizard_modal",
            title: "Auto Soft-Jaw Generator Wizard",
            width: 560.0,
            header_icon: IconKind::Pocket2D,
            header_label: &header_label,
            preview_title: "Live Pocket & STL Preview",
            computing_label: "Computing soft-jaw silhouette & pockets…",
            primary_label: "Apply to Project",
            primary_tooltip: "Add the 'Soft Jaws — Fixed & Movable' CNC Setup + Pocket Sketch in a single Undo step",
            primary_enabled: has_setup,
            cancel_tooltip: "Close the Auto Soft-Jaw Wizard",
        }
        .show(
            ctx,
            &mut keep_open,
            &self.cached_preview,
            self.status_banner.as_ref(),
            |ui| {
                config_changed = render_soft_jaw_config_card(
                    ui,
                    &mut self.config,
                    &mut self.wcs_slot_override,
                    &mut self.bolt_preset_idx,
                    &mut self.custom_spacing_mm,
                    &mut self.custom_bolt_dia_mm,
                    &mut self.custom_cbore_dia_mm,
                    &mut self.custom_cbore_depth_mm,
                    project_ref,
                    display_unit,
                );
            },
            |ui, plan| render_soft_jaw_preview_ok(ui, plan, display_unit),
            |ui| {
                ui.add_enabled_ui(has_stl, |ui| {
                    if ui
                        .button("Export Soft Jaws (.stl)…")
                        .on_hover_text(
                            "Choose a folder to export watertight 3D-printable fixed_jaw.stl and movable_jaw.stl",
                        )
                        .clicked()
                    {
                        export_stl_clicked = true;
                    }
                });
            },
        );
        if config_changed {
            self.sync_bolt_pattern();
            self.dirty_preview = true;
        }

        let mut result = None;
        if export_stl_clicked
            && let Some(Ok(plan)) = &self.cached_preview
            && let (Some(fixed_bytes), Some(movable_bytes)) =
                (&plan.fixed_jaw_stl, &plan.movable_jaw_stl)
            && let Some(dir) = rfd::FileDialog::new()
                .set_title("Export Soft Jaws (fixed_jaw.stl & movable_jaw.stl)")
                .pick_folder()
        {
            let fixed_path = dir.join("fixed_jaw.stl");
            let movable_path = dir.join("movable_jaw.stl");
            match std::fs::write(&fixed_path, fixed_bytes)
                .and_then(|()| std::fs::write(&movable_path, movable_bytes))
            {
                Ok(()) => {
                    let msg = format!(
                        "Exported fixed_jaw.stl ({} tris) & movable_jaw.stl ({} tris) to {}",
                        plan.fixed_jaw_triangle_count,
                        plan.movable_jaw_triangle_count,
                        dir.display()
                    );
                    self.status_banner = Some((msg.clone(), false));
                    result = Some(SoftJawApplyResult {
                        new_setup_idx: None,
                        log_message: format!("[WORKHOLDING] {msg}"),
                    });
                }
                Err(err) => {
                    self.status_banner = Some((format!("STL export failed: {err}"), true));
                }
            }
        }

        if action == ModalFooterAction::Primary && has_setup {
            let s_idx = self.setup_idx;
            let cfg = self.resolved_config(doc_session.doc());
            let qctx = QueryContext::empty().with_primary_cad(cad_doc);
            match doc_session.execute_with_context(
                ProjectCommand::ApplySoftJawWizard {
                    setup_idx: s_idx,
                    config: Box::new(cfg),
                },
                &qctx,
            ) {
                Ok(CommandOutcome::SoftJawWizardApplied {
                    jaw_setup_idx: Some(new_setup_idx),
                    jaw_setup_name,
                    grip_depth_mm,
                    part_clearance_mm,
                    ..
                }) => {
                    let sj_name = jaw_setup_name
                        .unwrap_or_else(|| doc_session.doc().setups[new_setup_idx].name.clone());
                    self.cached_preview = None;
                    keep_open = false;
                    result = Some(SoftJawApplyResult {
                        new_setup_idx: Some(new_setup_idx),
                        log_message: format!(
                            "[WORKHOLDING] Applied Auto Soft-Jaw Wizard -> added '{sj_name}' (grip={grip_depth_mm:.2} mm, clearance={part_clearance_mm:.2} mm)."
                        ),
                    });
                }
                Ok(_) => {}
                Err(err) => {
                    self.status_banner = Some((err.to_string(), true));
                }
            }
        }

        self.open = keep_open;
        result
    }

    fn sync_bolt_pattern(&mut self) {
        self.config.mounting_bolt_pattern = match self.bolt_preset_idx {
            0 => SoftJawBoltPattern::None,
            1 => SoftJawBoltPattern::Kurt6Inch,
            2 => SoftJawBoltPattern::Milo4Inch,
            3 => SoftJawBoltPattern::CarveraModVise,
            4 => SoftJawBoltPattern::InceptionLowProfile,
            _ => SoftJawBoltPattern::Custom {
                spacing_mm: self.custom_spacing_mm,
                bolt_dia_mm: self.custom_bolt_dia_mm,
                cbore_dia_mm: self.custom_cbore_dia_mm.max(self.custom_bolt_dia_mm),
                cbore_depth_mm: self.custom_cbore_depth_mm,
            },
        };
    }

    fn resolved_config(&mut self, project: &ProjectDocument) -> SoftJawConfig {
        self.sync_bolt_pattern();
        let auto_tool_id = pick_flat_endmill_id(&project.tools);
        let mut cfg = self.config.clone();
        if cfg.roughing_tool_id.is_none() {
            cfg.roughing_tool_id = auto_tool_id.clone();
        }
        if cfg.finishing_tool_id.is_none() {
            cfg.finishing_tool_id = auto_tool_id;
        }
        cfg.setup_id = Some(next_unique_setup_id_with_base(project, "setup_soft_jaws"));
        cfg.wcs_slot = self
            .wcs_slot_override
            .unwrap_or_else(|| next_work_offset_slot(project));
        cfg
    }

    fn recompute_preview(&mut self, project: &ProjectDocument, cad_doc: &CadDocument) {
        let cfg = self.resolved_config(project);
        self.cached_preview = Some(
            build_soft_jaw_plan(
                cad_doc,
                &project.setups[self.setup_idx],
                &project.sketches,
                project.display_units,
                &cfg,
            )
            .map_err(|e| e.to_string()),
        );
        self.dirty_preview = false;
    }

    /// Dialog-free headless execution of the Auto Soft-Jaw Wizard: builds the [`SoftJawPlan`],
    /// applies any generated CNC machining setup to `doc_session` with atomic Undo via
    /// `ProjectSession::execute_with_context`, and returns the full plan (including optional
    /// watertight STL bytes).
    pub(crate) fn run_headless(
        &mut self,
        doc_session: &mut ProjectSession,
        cad_doc: &CadDocument,
        setup_idx: usize,
        mut cfg: SoftJawConfig,
    ) -> Result<SoftJawPlan, String> {
        let project = doc_session.doc();
        if setup_idx >= project.setups.len() {
            return Err(format!("invalid setup index {setup_idx}"));
        }
        let auto_tool_id = pick_flat_endmill_id(&project.tools);
        if cfg.roughing_tool_id.is_none() {
            cfg.roughing_tool_id = auto_tool_id.clone();
        }
        if cfg.finishing_tool_id.is_none() {
            cfg.finishing_tool_id = auto_tool_id;
        }
        if cfg.setup_id.is_none() {
            cfg.setup_id = Some(next_unique_setup_id_with_base(project, "setup_soft_jaws"));
        }

        self.setup_idx = setup_idx;
        self.config = cfg.clone();
        self.dirty_preview = false;

        let plan = build_soft_jaw_plan(
            cad_doc,
            &project.setups[setup_idx],
            &project.sketches,
            project.display_units,
            &cfg,
        )
        .map_err(|e| {
            let msg = e.to_string();
            self.cached_preview = Some(Err(msg.clone()));
            msg
        })?;

        let qctx = QueryContext::empty().with_primary_cad(cad_doc);
        doc_session
            .execute_with_context(
                ProjectCommand::ApplySoftJawWizard {
                    setup_idx,
                    config: Box::new(cfg),
                },
                &qctx,
            )
            .map_err(|e| {
                let msg = e.to_string();
                self.cached_preview = Some(Err(msg.clone()));
                msg
            })?;
        self.cached_preview = Some(Ok(plan.clone()));
        Ok(plan)
    }
}

fn render_soft_jaw_preview_ok(
    ui: &mut egui::Ui,
    plan: &SoftJawPlan,
    display_unit: chip_math::DisplayUnit,
) {
    inline_banner(
        ui,
        BannerKind::Info,
        format!(
            "Grip depth = {} · Clearance = {} · {} corner relief(s) · Fixed pocket = {:.1} mm², Movable pocket = {:.1} mm²",
            display_unit.format_length(plan.grip_depth_mm),
            display_unit.format_length(plan.part_clearance_mm),
            plan.corner_relief_count,
            plan.fixed_pocket_2d.total_area_mm2(),
            plan.movable_pocket_2d.total_area_mm2(),
        ),
    );
    if plan.fixed_jaw_stl.is_some() && plan.movable_jaw_stl.is_some() {
        ui.small(format!(
            "Watertight STLs ready: fixed_jaw.stl ({} tris) & movable_jaw.stl ({} tris).",
            plan.fixed_jaw_triangle_count, plan.movable_jaw_triangle_count
        ));
    }
    if let Some(sj) = &plan.machining_setup {
        ui.small(format!(
            "CNC Setup ready: '{}' ({} operations: Facing, Pocket2D, Contour2D Finish).",
            sj.name,
            sj.operations.len()
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn render_soft_jaw_config_card(
    ui: &mut egui::Ui,
    config: &mut SoftJawConfig,
    wcs_slot_override: &mut Option<WorkOffsetSlot>,
    bolt_preset_idx: &mut usize,
    custom_spacing_mm: &mut f64,
    custom_bolt_dia_mm: &mut f64,
    custom_cbore_dia_mm: &mut f64,
    custom_cbore_depth_mm: &mut f64,
    project: &ProjectDocument,
    display_unit: chip_math::DisplayUnit,
) -> bool {
    static_card(ui, Some("Soft-Jaw Dimensions, Fit, & Bolt Pattern"), |ui| {
        let mut changed = false;
        inspector_grid(ui, "soft_jaw_wiz_grid", |ui| {
            grid_row(
                ui,
                "Clamp Axis",
                Some("WCS axis along which the fixed and movable soft jaws clamp the part"),
                |ui| {
                    let prev = config.clamp_axis;
                    egui::ComboBox::from_id_salt("sj_axis_cb")
                        .width(INPUT_COL_WIDTH + 60.0)
                        .selected_text(config.clamp_axis.label())
                        .show_ui(ui, |ui| {
                            for a in ViseClampAxis::ALL {
                                ui.selectable_value(&mut config.clamp_axis, a, a.label())
                                    .on_hover_text(a.label());
                            }
                        })
                        .response
                        .on_hover_text("Select front/rear (Y) or left/right (X) vise jaw axis");
                    if config.clamp_axis != prev {
                        changed = true;
                    }
                },
            );

            grid_row(
                ui,
                "Output Mode",
                Some(
                    "Generate a CNC aluminum soft-jaw machining setup, 3D-printable STL files, or both",
                ),
                |ui| {
                    let prev = config.output_mode;
                    egui::ComboBox::from_id_salt("sj_out_cb")
                        .width(INPUT_COL_WIDTH + 60.0)
                        .selected_text(config.output_mode.label())
                        .show_ui(ui, |ui| {
                            for m in SoftJawOutputMode::ALL {
                                ui.selectable_value(&mut config.output_mode, m, m.label())
                                    .on_hover_text(m.label());
                            }
                        })
                        .response
                        .on_hover_text("Select CNC setup output, 3D-printable STL export, or both");
                    if config.output_mode != prev {
                        changed = true;
                    }
                },
            );

            grid_row(
                ui,
                "Jaw Width",
                Some("Length of each soft jaw plate along the non-clamping axis"),
                |ui| {
                    if drag_length_mm(
                        ui,
                        "sj_jaw_width",
                        &mut config.jaw_width_mm,
                        display_unit,
                        20.0,
                        400.0,
                        0.5,
                        INPUT_COL_WIDTH,
                    ) {
                        changed = true;
                    }
                },
            );

            grid_row(
                ui,
                "Jaw Depth",
                Some("Front-to-back thickness of each soft jaw plate along clamping axis"),
                |ui| {
                    if drag_length_mm(
                        ui,
                        "sj_jaw_depth",
                        &mut config.jaw_depth_mm,
                        display_unit,
                        10.0,
                        150.0,
                        0.5,
                        INPUT_COL_WIDTH,
                    ) {
                        changed = true;
                    }
                },
            );

            grid_row(
                ui,
                "Jaw Height",
                Some("Total vertical height of each soft jaw blank"),
                |ui| {
                    if drag_length_mm(
                        ui,
                        "sj_jaw_height",
                        &mut config.jaw_height_mm,
                        display_unit,
                        12.0,
                        150.0,
                        0.5,
                        INPUT_COL_WIDTH,
                    ) {
                        changed = true;
                    }
                },
            );

            grid_row(
                ui,
                "Jaw Spacer Gap",
                Some(
                    "Closed spacer gap placed between fixed and movable jaws during machining/clamping",
                ),
                |ui| {
                    if drag_length_mm(
                        ui,
                        "sj_jaw_gap",
                        &mut config.jaw_gap_mm,
                        display_unit,
                        0.0,
                        40.0,
                        0.25,
                        INPUT_COL_WIDTH,
                    ) {
                        changed = true;
                    }
                },
            );

            grid_row(
                ui,
                "Grip Depth",
                Some("Vertical pocket step depth cut into the top of the soft jaws"),
                |ui| {
                    if drag_length_mm(
                        ui,
                        "sj_grip_depth",
                        &mut config.grip_depth_mm,
                        display_unit,
                        0.5,
                        60.0,
                        0.2,
                        INPUT_COL_WIDTH,
                    ) {
                        changed = true;
                    }
                },
            );

            grid_row(
                ui,
                "Grip Band Bottom Offset",
                Some(
                    "Height above part bottom where the soft-jaw clamping silhouette Z-band starts (0 = from part bottom)",
                ),
                |ui| {
                    if drag_length_mm(
                        ui,
                        "sj_z_band_offset",
                        &mut config.z_band_bottom_offset_mm,
                        display_unit,
                        0.0,
                        150.0,
                        0.25,
                        INPUT_COL_WIDTH,
                    ) {
                        changed = true;
                    }
                },
            );

            grid_row(
                ui,
                "Part Clearance",
                Some(
                    "Radial slip-fit clearance around part silhouette (0.05 mm aluminum, 0.15 mm 3D-printed)",
                ),
                |ui| {
                    ui.horizontal(|ui| {
                        if drag_length_mm(
                            ui,
                            "sj_part_clearance",
                            &mut config.part_clearance_mm,
                            display_unit,
                            0.0,
                            2.0,
                            0.01,
                            INPUT_COL_WIDTH,
                        ) {
                            changed = true;
                        }
                        if ui
                            .small_button("Al 0.05")
                            .on_hover_text(
                                "Set 0.05 mm precision slip fit for CNC-machined aluminum jaws",
                            )
                            .clicked()
                        {
                            config.part_clearance_mm = 0.05;
                            changed = true;
                        }
                        if ui
                            .small_button("3DP 0.15")
                            .on_hover_text("Set 0.15 mm slip fit for FDM/SLA 3D-printed jaws")
                            .clicked()
                        {
                            config.part_clearance_mm = 0.15;
                            changed = true;
                        }
                    });
                },
            );

            grid_row(
                ui,
                "Corner Relief R",
                Some(
                    "Dogbone corner relief radius at sharp convex corners so square parts seat flat without binding",
                ),
                |ui| {
                    if drag_length_mm(
                        ui,
                        "sj_corner_relief",
                        &mut config.corner_relief_radius_mm,
                        display_unit,
                        0.0,
                        12.0,
                        0.1,
                        INPUT_COL_WIDTH,
                    ) {
                        changed = true;
                    }
                },
            );

            grid_row(
                ui,
                "Bolt Pattern",
                Some(
                    "Horizontal vise mounting bolt + counterbore pattern cut into 3D-printable STL jaws",
                ),
                |ui| {
                    let presets = [
                        (0usize, SoftJawBoltPattern::None.label()),
                        (1usize, SoftJawBoltPattern::Kurt6Inch.label()),
                        (2usize, SoftJawBoltPattern::Milo4Inch.label()),
                        (3usize, SoftJawBoltPattern::CarveraModVise.label()),
                        (4usize, SoftJawBoltPattern::InceptionLowProfile.label()),
                        (5usize, "Custom Bolt Pattern"),
                    ];
                    let prev_idx = *bolt_preset_idx;
                    let sel_lbl = presets
                        .iter()
                        .find(|(i, _)| *i == *bolt_preset_idx)
                        .map_or("Custom", |(_, l)| *l);
                    egui::ComboBox::from_id_salt("sj_bolt_cb")
                        .width(INPUT_COL_WIDTH + 60.0)
                        .selected_text(sel_lbl)
                        .show_ui(ui, |ui| {
                            for (i, lbl) in presets {
                                ui.selectable_value(bolt_preset_idx, i, lbl)
                                    .on_hover_text(lbl);
                            }
                        })
                        .response
                        .on_hover_text("Select standard vise mounting bolt pattern or Custom");
                    if *bolt_preset_idx != prev_idx {
                        changed = true;
                    }
                },
            );

            if *bolt_preset_idx == 5 {
                grid_row(
                    ui,
                    "Custom Spacing / Dia",
                    Some("Custom 2-bolt center spacing and bolt/counterbore diameters"),
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.weak("C-C");
                            changed |= drag_length_mm(
                                ui,
                                "sj_custom_spacing",
                                custom_spacing_mm,
                                display_unit,
                                10.0,
                                300.0,
                                0.5,
                                66.0,
                            );
                            ui.weak("Dia");
                            changed |= drag_length_mm(
                                ui,
                                "sj_custom_bolt_dia",
                                custom_bolt_dia_mm,
                                display_unit,
                                2.0,
                                25.0,
                                0.1,
                                62.0,
                            );
                            ui.weak("CB");
                            changed |= drag_length_mm(
                                ui,
                                "sj_custom_cbore_dia",
                                custom_cbore_dia_mm,
                                display_unit,
                                3.0,
                                35.0,
                                0.1,
                                62.0,
                            );
                        });
                    },
                );
                grid_row(
                    ui,
                    "Custom C'Bore Depth",
                    Some(
                        "Socket-head counterbore pocket depth cut into the rear face of each soft jaw",
                    ),
                    |ui| {
                        changed |= drag_length_mm(
                            ui,
                            "sj_custom_cbore_depth",
                            custom_cbore_depth_mm,
                            display_unit,
                            0.0,
                            80.0,
                            0.1,
                            INPUT_COL_WIDTH,
                        );
                    },
                );
            }
        });

        ui.add_space(4.0);
        let auto_sj_slot = next_work_offset_slot(project);
        let auto_em_hint = pick_flat_endmill_id(&project.tools)
            .as_ref()
            .and_then(|id| project.tool(id))
            .map(|t| format!("T{}", t.tool_number))
            .unwrap_or_else(|| "None".to_string());
        egui::CollapsingHeader::new("Advanced Tool & WCS Overrides")
                .id_salt("sj_adv_overrides")
                .default_open(false)
                .show(ui, |ui| {
                    inspector_grid(ui, "sj_adv_grid", |ui| {
                        grid_row(
                            ui,
                            "Roughing Tool",
                            Some(
                                "Optional explicit tool for Facing & Pocket2D roughing on the generated soft-jaw Setup",
                            ),
                            |ui| {
                                if render_optional_tool_combo(
                                    ui,
                                    "sj_rough_tool_cb",
                                    &mut config.roughing_tool_id,
                                    &project.tools,
                                    &auto_em_hint,
                                    "Override the automatically selected flat endmill for soft-jaw roughing",
                                ) {
                                    changed = true;
                                }
                            },
                        );
                        grid_row(
                            ui,
                            "Finishing Tool",
                            Some(
                                "Optional explicit tool for Contour2D wall finishing on the generated soft-jaw Setup",
                            ),
                            |ui| {
                                if render_optional_tool_combo(
                                    ui,
                                    "sj_finish_tool_cb",
                                    &mut config.finishing_tool_id,
                                    &project.tools,
                                    &auto_em_hint,
                                    "Override the automatically selected flat endmill for soft-jaw finishing",
                                ) {
                                    changed = true;
                                }
                            },
                        );
                        grid_row(
                            ui,
                            "Soft-Jaw WCS",
                            Some("Work coordinate offset slot assigned to the generated soft-jaw CNC Setup"),
                            |ui| {
                                if render_optional_wcs_combo(
                                    ui,
                                    "sj_wcs_cb",
                                    wcs_slot_override,
                                    auto_sj_slot,
                                    "Override the work offset slot for the soft-jaw CNC Setup (defaults to next unused G55..G59)",
                                ) {
                                    if let Some(slot) = *wcs_slot_override {
                                        config.wcs_slot = slot;
                                    }
                                    changed = true;
                                }
                            },
                        );
                    });
                });

        changed
    })
}
