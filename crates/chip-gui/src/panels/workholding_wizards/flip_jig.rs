use chip_cad::CadDocument;
use chip_cam::WorkOffsetSlot;
use chip_project::{
    CommandOutcome, FlipAxis, FlipJigConfig, FlipJigPinCount, FlipJigPlan, ProjectCommand,
    ProjectDocument, ProjectSession, QueryContext, STANDARD_PIN_DIAMETERS_MM,
    build_two_sided_flip_jig, next_unique_setup_id_with_base, next_work_offset_slot, pick_pin_tool,
};

use super::{
    FlipJigApplyResult, WorkholdingWizardShell, render_optional_tool_combo,
    render_optional_wcs_combo,
};
use crate::widgets::{
    BannerKind, INPUT_COL_WIDTH, IconKind, ModalFooterAction, drag_length_mm, grid_row,
    inline_banner, inspector_grid, static_card,
};

/// Modal state for the **Two-Sided Flip-Jig Dowel-Pin Wizard**.
pub struct FlipJigWizardModalState {
    pub open: bool,
    pub setup_idx: usize,
    pub config: FlipJigConfig,
    pub setup2_wcs_slot_override: Option<WorkOffsetSlot>,
    pub spoilboard_wcs_slot_override: Option<WorkOffsetSlot>,
    cached_preview: Option<Result<FlipJigPlan, String>>,
    dirty_preview: bool,
}

impl Default for FlipJigWizardModalState {
    fn default() -> Self {
        Self {
            open: false,
            setup_idx: 0,
            config: FlipJigConfig::default(),
            setup2_wcs_slot_override: None,
            spoilboard_wcs_slot_override: None,
            cached_preview: None,
            dirty_preview: true,
        }
    }
}

impl FlipJigWizardModalState {
    pub fn open_for_setup(&mut self, setup_idx: usize) {
        self.setup_idx = setup_idx;
        self.open = true;
        self.dirty_preview = true;
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        doc_session: &mut ProjectSession,
        cad_doc: &CadDocument,
    ) -> Option<FlipJigApplyResult> {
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
        let display_unit = doc_session.doc().display_units;
        let header_label = format!(
            "Source Setup: {}",
            doc_session.doc().setups[self.setup_idx].name
        );
        let can_apply = matches!(self.cached_preview, Some(Ok(_)));
        let preview = &self.cached_preview;
        let config = &mut self.config;
        let s2_override = &mut self.setup2_wcs_slot_override;
        let sb_override = &mut self.spoilboard_wcs_slot_override;
        let dirty_preview = &mut self.dirty_preview;
        let project_ref = doc_session.doc();

        let action = WorkholdingWizardShell {
            id_salt: "chipcutter_flip_jig_wizard_modal",
            title: "Two-Sided Flip-Jig Dowel-Pin Wizard",
            width: 540.0,
            header_icon: IconKind::OrthoCube,
            header_label: &header_label,
            preview_title: "Live Preview & Symmetry Check",
            computing_label: "Computing flip-jig preview…",
            primary_label: "Apply to Project",
            primary_tooltip: "Insert Flip-Jig pin sketch, Op-1 pin op, paired 180° Op-2 Setup, and keep-out pins in a single Undo step",
            primary_enabled: can_apply,
            cancel_tooltip: "Close the Flip-Jig Wizard without modifying the project",
        }
        .show(
            ctx,
            &mut keep_open,
            preview,
            None,
            |ui| {
                if render_flip_jig_config_card(
                    ui,
                    config,
                    s2_override,
                    sb_override,
                    project_ref,
                    display_unit,
                ) {
                    *dirty_preview = true;
                }
            },
            |ui, plan| render_flip_jig_preview_ok(ui, plan, display_unit),
            |_| {},
        );

        let mut result = None;
        if action == ModalFooterAction::Primary && matches!(self.cached_preview, Some(Ok(_))) {
            let s_idx = self.setup_idx;
            let cfg = self.resolved_config(doc_session.doc());
            let qctx = QueryContext::empty().with_primary_cad(cad_doc);
            match doc_session.execute_with_context(
                ProjectCommand::ApplyFlipJigWizard {
                    setup_idx: s_idx,
                    config: Box::new(cfg),
                },
                &qctx,
            ) {
                Ok(CommandOutcome::FlipJigWizardApplied {
                    flip_setup_idx,
                    flip_setup_name,
                    flip_axis,
                    pin_centers_setup1_wcs,
                    max_symmetry_error_mm,
                    ..
                }) => {
                    self.cached_preview = None;
                    keep_open = false;
                    let pin_count = pin_centers_setup1_wcs.len();
                    let flip_code = flip_axis.short_code();
                    result = Some(FlipJigApplyResult {
                        new_setup_idx: flip_setup_idx,
                        log_message: format!(
                            "[WORKHOLDING] Applied Flip-Jig Wizard ({flip_code} · {pin_count} pins · sym err {max_symmetry_error_mm:.2e} mm) -> added '{flip_setup_name}'."
                        ),
                    });
                }
                Ok(_) => {}
                Err(err) => {
                    self.cached_preview = Some(Err(err.to_string()));
                }
            }
        }

        self.open = keep_open;
        result
    }

    fn resolved_config(&self, project: &ProjectDocument) -> FlipJigConfig {
        let hole_dia = self.config.pin_diameter_mm + self.config.pin_fit_clearance_mm;
        let (pin_tool_id, pin_tool_dia) = if let Some(tid) = &self.config.pin_tool_id {
            let dia = project.tool(tid).map(|t| t.geometry.cutting_diameter_mm());
            (Some(tid.clone()), dia)
        } else {
            pick_pin_tool(&project.tools, hole_dia)
        };
        let mut cfg = self.config.clone();
        cfg.pin_tool_id = pin_tool_id;
        cfg.pin_tool_diameter_mm = pin_tool_dia;
        cfg.setup2_id = Some(next_unique_setup_id_with_base(project, "setup_2_flip"));
        cfg.setup2_wcs_slot = self
            .setup2_wcs_slot_override
            .unwrap_or_else(|| next_work_offset_slot(project));
        cfg.spoilboard_setup_id = Some(next_unique_setup_id_with_base(
            project,
            "setup_spoilboard_pins",
        ));
        cfg.spoilboard_wcs_slot = self
            .spoilboard_wcs_slot_override
            .unwrap_or(WorkOffsetSlot::G54);
        cfg
    }

    fn recompute_preview(&mut self, project: &ProjectDocument, cad_doc: &CadDocument) {
        let cfg = self.resolved_config(project);
        self.cached_preview = Some(
            build_two_sided_flip_jig(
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

    /// Dialog-free headless execution of the Flip-Jig Wizard: builds and applies the plan to
    /// `doc_session.doc().setups[setup_idx]` with atomic Undo via `ProjectSession::execute_with_context`
    /// and returns the generated [`FlipJigPlan`].
    pub(crate) fn run_headless(
        &mut self,
        doc_session: &mut ProjectSession,
        cad_doc: &CadDocument,
        setup_idx: usize,
        mut cfg: FlipJigConfig,
    ) -> Result<FlipJigPlan, String> {
        let project = doc_session.doc();
        if setup_idx >= project.setups.len() {
            return Err(format!("invalid setup index {setup_idx}"));
        }
        let hole_dia = cfg.pin_diameter_mm + cfg.pin_fit_clearance_mm;
        if let Some(tid) = &cfg.pin_tool_id {
            if cfg.pin_tool_diameter_mm.is_none() {
                cfg.pin_tool_diameter_mm =
                    project.tool(tid).map(|t| t.geometry.cutting_diameter_mm());
            }
        } else {
            let (tid, dia) = pick_pin_tool(&project.tools, hole_dia);
            cfg.pin_tool_id = tid;
            cfg.pin_tool_diameter_mm = dia;
        }
        if cfg.setup2_id.is_none() {
            cfg.setup2_id = Some(next_unique_setup_id_with_base(project, "setup_2_flip"));
        }
        if cfg.spoilboard_setup_id.is_none() {
            cfg.spoilboard_setup_id = Some(next_unique_setup_id_with_base(
                project,
                "setup_spoilboard_pins",
            ));
        }

        self.setup_idx = setup_idx;
        self.config = cfg.clone();
        self.dirty_preview = false;

        let plan = build_two_sided_flip_jig(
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
                ProjectCommand::ApplyFlipJigWizard {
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

fn render_flip_jig_preview_ok(
    ui: &mut egui::Ui,
    plan: &FlipJigPlan,
    display_unit: chip_math::DisplayUnit,
) {
    inline_banner(
        ui,
        BannerKind::Info,
        format!(
            "180° flip symmetry verified (err = {:.2e} mm < 1e-9 mm) · Min part clearance = {} · Hole Ø = {}",
            plan.max_symmetry_error_mm,
            display_unit.format_length(plan.min_part_clearance_mm),
            display_unit.format_length(plan.hole_diameter_mm),
        ),
    );
    ui.add_space(4.0);
    for (idx, pt) in plan.pin_centers_setup1_wcs.iter().enumerate() {
        ui.monospace(format!(
            "  Pin #{}: X = {}, Y = {} (Op-1 WCS)",
            idx + 1,
            display_unit.format_length(pt.x),
            display_unit.format_length(pt.y),
        ));
    }
    if plan.updated_setup1_stock.is_some() {
        ui.small("Stock margins will expand symmetrically to enclose pin walls.");
    }
    ui.small(format!(
        "Will create: Sketch '{}', Op-1 Pin Drill/Bore, '{}' ({} CylinderKeepOut pins, carryover from Op-1){}.",
        plan.pin_sketch.name,
        plan.setup2_flip.name,
        plan.setup2_flip.fixtures.len(),
        if plan.spoilboard_setup.is_some() {
            ", and 'Spoilboard Dowel Holes' Setup"
        } else {
            ""
        }
    ));
}

fn render_flip_jig_config_card(
    ui: &mut egui::Ui,
    config: &mut FlipJigConfig,
    setup2_wcs_slot_override: &mut Option<WorkOffsetSlot>,
    spoilboard_wcs_slot_override: &mut Option<WorkOffsetSlot>,
    project: &ProjectDocument,
    display_unit: chip_math::DisplayUnit,
) -> bool {
    static_card(ui, Some("Flip Axis & Dowel Pin Geometry"), |ui| {
        let mut changed = false;
        inspector_grid(ui, "flip_jig_wiz_grid", |ui| {
            grid_row(
                ui,
                "Flip Axis",
                Some("Axis around which the workpiece flips 180° between Setup 1 and Setup 2"),
                |ui| {
                    let prev = config.flip_axis;
                    egui::ComboBox::from_id_salt("fj_axis_cb")
                        .width(INPUT_COL_WIDTH + 60.0)
                        .selected_text(config.flip_axis.label())
                        .show_ui(ui, |ui| {
                            for a in FlipAxis::ALL {
                                ui.selectable_value(&mut config.flip_axis, a, a.label())
                                    .on_hover_text(a.label());
                            }
                        })
                        .response
                        .on_hover_text(
                            "Choose X-Axis (front-to-back) or Y-Axis (left-to-right) 180° flip",
                        );
                    if config.flip_axis != prev {
                        changed = true;
                    }
                },
            );

            grid_row(
                ui,
                "Pin Layout",
                Some(
                    "2 pins directly on the flip centerline or 4 mirrored pins symmetrically across it",
                ),
                |ui| {
                    let prev = config.pin_count;
                    egui::ComboBox::from_id_salt("fj_count_cb")
                        .width(INPUT_COL_WIDTH + 60.0)
                        .selected_text(config.pin_count.label())
                        .show_ui(ui, |ui| {
                            for c in FlipJigPinCount::ALL {
                                ui.selectable_value(&mut config.pin_count, c, c.label())
                                    .on_hover_text(c.label());
                            }
                        })
                        .response
                        .on_hover_text("Choose 2 on-axis pins or 4 symmetric mirrored pins");
                    if config.pin_count != prev {
                        changed = true;
                    }
                },
            );

            grid_row(
                ui,
                "Pin Preset",
                Some("Standard metric and imperial dowel pin diameters"),
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for &(lbl, dia) in STANDARD_PIN_DIAMETERS_MM {
                            let active = (config.pin_diameter_mm - dia).abs() < 1e-3;
                            if ui
                                .selectable_label(active, lbl)
                                .on_hover_text(format!("Set nominal dowel pin diameter to {lbl}"))
                                .clicked()
                            {
                                config.pin_diameter_mm = dia;
                                changed = true;
                            }
                        }
                    });
                },
            );

            grid_row(
                ui,
                "Pin Diameter",
                Some("Nominal hardened steel or brass dowel pin diameter"),
                |ui| {
                    if drag_length_mm(
                        ui,
                        "fj_pin_dia",
                        &mut config.pin_diameter_mm,
                        display_unit,
                        1.0,
                        25.0,
                        0.1,
                        INPUT_COL_WIDTH,
                    ) {
                        changed = true;
                    }
                },
            );

            grid_row(
                ui,
                "Fit Clearance",
                Some("Extra hole diameter clearance for slip/press pin fit (default 0.02 mm)"),
                |ui| {
                    if drag_length_mm(
                        ui,
                        "fj_fit_clr",
                        &mut config.pin_fit_clearance_mm,
                        display_unit,
                        0.0,
                        0.5,
                        0.005,
                        INPUT_COL_WIDTH,
                    ) {
                        changed = true;
                    }
                },
            );

            grid_row(
                ui,
                "Edge Margin",
                Some("Minimum clear distance outside target part 2D silhouette + pin radius"),
                |ui| {
                    if drag_length_mm(
                        ui,
                        "fj_edge_margin",
                        &mut config.edge_margin_mm,
                        display_unit,
                        1.0,
                        50.0,
                        0.2,
                        INPUT_COL_WIDTH,
                    ) {
                        changed = true;
                    }
                },
            );

            grid_row(
                ui,
                "Poka-Yoke Offset",
                Some(
                    "Optional asymmetric shift along the flip axis so the flipped part can ONLY seat in the single right orientation",
                ),
                |ui| {
                    if drag_length_mm(
                        ui,
                        "fj_poka_yoke",
                        &mut config.poka_yoke_offset_mm,
                        display_unit,
                        -40.0,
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
                "Stock Pin Depth",
                Some("0 drills through full stock thickness; positive value sets blind hole depth"),
                |ui| {
                    if drag_length_mm(
                        ui,
                        "fj_stock_depth",
                        &mut config.stock_pin_depth_mm,
                        display_unit,
                        0.0,
                        100.0,
                        0.25,
                        INPUT_COL_WIDTH,
                    ) {
                        changed = true;
                    }
                },
            );

            grid_row(
                ui,
                "Spoilboard Depth",
                Some("Depth of mating dowel registration holes drilled into the spoilboard"),
                |ui| {
                    if drag_length_mm(
                        ui,
                        "fj_spoilboard_depth",
                        &mut config.spoilboard_pin_depth_mm,
                        display_unit,
                        2.0,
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
                "Pin Protrusion Above Jig",
                Some(
                    "Height of dowel pins protruding upward above the spoilboard/jig into Setup 2 stock for keep-out collision avoidance",
                ),
                |ui| {
                    if drag_length_mm(
                        ui,
                        "fj_pin_protrusion",
                        &mut config.pin_protrusion_z_mm,
                        display_unit,
                        0.5,
                        60.0,
                        0.25,
                        INPUT_COL_WIDTH,
                    ) {
                        changed = true;
                    }
                },
            );

            grid_row(
                ui,
                "Options",
                Some(
                    "Automatically expand raw stock margins if pins fall outside and emit optional spoilboard setup",
                ),
                |ui| {
                    ui.vertical(|ui| {
                            if ui
                                .checkbox(
                                    &mut config.expand_stock_if_needed,
                                    "Auto-expand stock margins to enclose pins",
                                )
                                .on_hover_text(
                                    "Automatically widen Setup 1 & Setup 2 stock if pins need sacrificial outer margin",
                                )
                                .changed()
                            {
                                changed = true;
                            }
                            if ui
                                .checkbox(
                                    &mut config.include_spoilboard_setup,
                                    "Create 'Spoilboard Dowel Holes' Setup",
                                )
                                .on_hover_text(
                                    "Also add a dedicated Setup & Drill/Bore operation for the spoilboard registration holes",
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        });
                },
            );
        });

        ui.add_space(4.0);
        let auto_s2_slot = next_work_offset_slot(project);
        let hole_dia = config.pin_diameter_mm + config.pin_fit_clearance_mm;
        let (auto_pin_tid, _) = pick_pin_tool(&project.tools, hole_dia);
        let auto_pin_hint = auto_pin_tid
            .as_ref()
            .and_then(|id| project.tool(id))
            .map(|t| format!("T{}", t.tool_number))
            .unwrap_or_else(|| "None".to_string());
        egui::CollapsingHeader::new("Advanced Tool & WCS Overrides")
                .id_salt("fj_adv_overrides")
                .default_open(false)
                .show(ui, |ui| {
                    inspector_grid(ui, "fj_adv_grid", |ui| {
                        grid_row(
                            ui,
                            "Pin Tool",
                            Some(
                                "Optional explicit cutting tool for Op-1 and Spoilboard dowel-pin holes (Auto picks matching drill or smaller endmill)",
                            ),
                            |ui| {
                                if render_optional_tool_combo(
                                    ui,
                                    "fj_pin_tool_cb",
                                    &mut config.pin_tool_id,
                                    &project.tools,
                                    &auto_pin_hint,
                                    "Override the automatically selected dowel-pin drill or boring endmill",
                                ) {
                                    changed = true;
                                }
                            },
                        );
                        grid_row(
                            ui,
                            "Setup 2 WCS",
                            Some(
                                "Work coordinate offset slot assigned to the generated 180-deg flipped Setup 2",
                            ),
                            |ui| {
                                if render_optional_wcs_combo(
                                    ui,
                                    "fj_s2_wcs_cb",
                                    setup2_wcs_slot_override,
                                    auto_s2_slot,
                                    "Override the work offset slot for Setup 2 (defaults to next unused G55..G59)",
                                ) {
                                    if let Some(slot) = *setup2_wcs_slot_override {
                                        config.setup2_wcs_slot = slot;
                                    }
                                    changed = true;
                                }
                            },
                        );
                        if config.include_spoilboard_setup {
                            grid_row(
                                ui,
                                "Spoilboard WCS",
                                Some(
                                    "Work coordinate offset slot assigned to the optional Spoilboard Dowel Holes Setup",
                                ),
                                |ui| {
                                    if render_optional_wcs_combo(
                                        ui,
                                        "fj_sb_wcs_cb",
                                        spoilboard_wcs_slot_override,
                                        WorkOffsetSlot::G54,
                                        "Override the work offset slot for the Spoilboard Dowel Holes Setup (defaults to G54)",
                                    ) {
                                        if let Some(slot) = *spoilboard_wcs_slot_override {
                                            config.spoilboard_wcs_slot = slot;
                                        }
                                        changed = true;
                                    }
                                },
                            );
                        }
                    });
                });

        changed
    })
}
