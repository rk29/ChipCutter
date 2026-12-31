use chip_cam::{EntryStrategy, Operation, OperationKind, RetractPolicy, StrategyParams};
use chip_math::{DVec2, EvalContext};

use crate::widgets::{
    COMBO_COL_WIDTH, EntryLeadInDiagramData, InspectorForm, inspector_grid, section_card,
    show_entry_lead_in_schematic,
};

/// Per-operation visibility flags for the `[Linking]` tab section cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkingTabVisibility {
    pub show_retract_card: bool,
    pub show_entry_card: bool,
    pub show_lead_card: bool,
    pub lead_card_title: &'static str,
}

/// Computes which cards in the `[Linking]` tab apply to `op`.
///
/// On `Pocket2D`, the tangent Lead-In / Lead-Out & Seam card controls finish-wall passes, so it is
/// titled `"Finish Wall Lead-In / Lead-Out & Seam"` and shown iff `finish_wall_pass == true`.
/// Contour-driven strategies (`Contour2D`, `ChamferTrace`, `Deburr3D`, etc.) preserve the standard
/// `"Lead-In / Lead-Out & Seam"` card.
pub fn linking_tab_visibility(op: &Operation) -> LinkingTabVisibility {
    match op.kind {
        OperationKind::Pocket2D => {
            let show_lead_card = match op.strategy.as_ref() {
                Some(StrategyParams::Pocket2D(p)) => p.finish_wall_pass,
                _ => true,
            };
            LinkingTabVisibility {
                show_retract_card: true,
                show_entry_card: true,
                show_lead_card,
                lead_card_title: "Finish Wall Lead-In / Lead-Out & Seam",
            }
        }
        _ => LinkingTabVisibility {
            show_retract_card: true,
            show_entry_card: true,
            show_lead_card: true,
            lead_card_title: "Lead-In / Lead-Out & Seam",
        },
    }
}

pub fn show_linking_tab(
    ui: &mut egui::Ui,
    op: &mut Operation,
    setup_idx: usize,
    op_idx: usize,
    eval_ctx: &EvalContext,
    mutated_label: &mut Option<&'static str>,
) {
    let vis = linking_tab_visibility(op);

    // Procedural Diagram 4: Entry & Lead-In mini-schematic at the top of [Linking].
    let lead_in_enabled = vis.show_lead_card && op.linking.lead_in.enabled;
    let lead_out_enabled = vis.show_lead_card
        && if op.linking.lead_out_same_as_in {
            op.linking.lead_in.enabled
        } else {
            op.linking.lead_out.enabled
        };
    let _ = show_entry_lead_in_schematic(
        ui,
        &EntryLeadInDiagramData {
            entry_mode: op.linking.entry_mode,
            ramp_angle_deg: op.linking.ramp_angle_deg,
            lead_in_enabled,
            lead_in_radius_mm: op.linking.lead_in.horizontal_radius.value_mm,
            lead_out_enabled,
            seam_overlap_mm: if vis.show_lead_card {
                op.linking.seam_overlap.value_mm
            } else {
                0.0
            },
            display_unit: eval_ctx.default_unit,
        },
    );

    if vis.show_retract_card {
        section_card(
            ui,
            ("lnk_retract_card", setup_idx, op_idx),
            "Retract & Stay-Down Policy",
            true,
            |ui| {
                inspector_grid(ui, ("lnk_retract_grid", setup_idx, op_idx), |ui| {
                    let mut f =
                        InspectorForm::new(ui, ("lnk_retract_form", setup_idx, op_idx), eval_ctx);
                    f.set_tip("Control Z clearance level used when linking between cutting passes")
                        .combo(
                            "Retract Policy",
                            &mut op.linking.retract_policy,
                            &RetractPolicy::ALL,
                            RetractPolicy::label,
                            "Change Retract Policy",
                        );
                    f.set_tip(
                        "Maximum link distance kept near the floor before performing a Z retract",
                    )
                    .len(
                        "Max Stay-Down",
                        &mut op.linking.safe_stay_down_distance,
                        "Edit Stay-Down Distance",
                    );
                    if let Some(lbl) = f.take_undo_label() {
                        *mutated_label = Some(lbl);
                    }
                });
            },
        );
    }

    if vis.show_entry_card {
        section_card(
            ui,
            ("lnk_entry_card", setup_idx, op_idx),
            "Ramp & Cavity Entry",
            true,
            |ui| {
                inspector_grid(ui, ("lnk_entry_grid", setup_idx, op_idx), |ui| {
                    let mut f =
                        InspectorForm::new(ui, ("lnk_entry_form", setup_idx, op_idx), eval_ctx);
                    let cur_lbl = op.linking.entry_mode.label();
                    let mut entry_changed = false;
                    f.set_tip(
                        "Closed-cavity entry strategy (helical ramp, linear ramp, direct plunge, or pre-drilled pilot hole)",
                    )
                    .row("Entry Mode", |ui| {
                        egui::ComboBox::from_id_salt(("lnk_ent", setup_idx, op_idx))
                            .width(COMBO_COL_WIDTH)
                            .truncate()
                            .selected_text(cur_lbl)
                            .show_ui(ui, |ui| {
                                for (lbl, mode) in [
                                    ("Helical Ramp", EntryStrategy::HelicalRamp),
                                    ("Linear Profile Ramp", EntryStrategy::LinearRamp),
                                    ("Direct Plunge", EntryStrategy::Plunge),
                                ] {
                                    if ui
                                        .selectable_label(op.linking.entry_mode == mode, lbl)
                                        .on_hover_text(format!("Enter closed pockets using {lbl}"))
                                        .clicked()
                                        && op.linking.entry_mode != mode
                                    {
                                        op.linking.entry_mode = mode;
                                        entry_changed = true;
                                    }
                                }
                                let is_pre_drilled = matches!(
                                    op.linking.entry_mode,
                                    EntryStrategy::PreDrilled { .. }
                                );
                                if ui
                                    .selectable_label(is_pre_drilled, "Pre-Drilled Point")
                                    .on_hover_text(
                                        "Plunge directly at a pre-drilled pilot hole XY coordinate in Setup WCS before feeding into the pocket",
                                    )
                                    .clicked()
                                    && !is_pre_drilled
                                {
                                    op.linking.entry_mode = EntryStrategy::PreDrilled {
                                        point_wcs: DVec2::ZERO,
                                    };
                                    entry_changed = true;
                                }
                            })
                            .response
                            .on_hover_text("Select closed-cavity entry strategy (helical ramp, linear ramp, direct plunge, or pre-drilled point)");
                    });
                    if entry_changed {
                        f.mark_changed("Change Entry Strategy");
                    }
                    if let EntryStrategy::PreDrilled { point_wcs } = &mut op.linking.entry_mode {
                        f.set_tip("Pre-drilled pilot hole X coordinate in Setup WCS")
                            .length_mm(
                                "Pre-Drill X",
                                &mut point_wcs.x,
                                -10_000.0,
                                10_000.0,
                                0.5,
                                "Edit Pre-Drilled Entry Point",
                            );
                        f.set_tip("Pre-drilled pilot hole Y coordinate in Setup WCS")
                            .length_mm(
                                "Pre-Drill Y",
                                &mut point_wcs.y,
                                -10_000.0,
                                10_000.0,
                                0.5,
                                "Edit Pre-Drilled Entry Point",
                            );
                    }
                    f.set_tip("Descent slope angle (°) for helical and linear cavity entry ramps")
                        .angle_deg(
                            "Ramp Angle",
                            &mut op.linking.ramp_angle_deg,
                            0.5,
                            30.0,
                            0.25,
                            "Edit Ramp Angle",
                        );
                    f.set_tip(
                        "Minimum center-path helix diameter before falling back to linear ramp",
                    )
                    .len(
                        "Min Helix Ø",
                        &mut op.linking.min_ramp_diameter,
                        "Edit Min Helix Diameter",
                    );
                    if let Some(lbl) = f.take_undo_label() {
                        *mutated_label = Some(lbl);
                    }
                });
            },
        );
    }

    if vis.show_lead_card {
        section_card(
            ui,
            ("lnk_lead_card", setup_idx, op_idx),
            vis.lead_card_title,
            true,
            |ui| {
                inspector_grid(ui, ("lnk_lead_grid", setup_idx, op_idx), |ui| {
                    let mut f =
                        InspectorForm::new(ui, ("lnk_lead_form", setup_idx, op_idx), eval_ctx);
                    f.set_tip(
                        "Smooth arc/tangent entry onto contour walls to prevent plunge witness marks",
                    )
                    .toggle(
                        "Tangent Lead-In",
                        &mut op.linking.lead_in.enabled,
                        "Toggle Lead-In",
                    );
                    if op.linking.lead_in.enabled {
                        f.set_tip("XY arc radius of the tangent lead-in move").len(
                            "Horiz. Radius",
                            &mut op.linking.lead_in.horizontal_radius,
                            "Edit Lead-In Radius",
                        );
                        f.set_tip("Included XY arc sweep angle (°) of the tangent lead-in move")
                            .angle_deg(
                                "Horiz. Sweep",
                                &mut op.linking.lead_in.horizontal_sweep_deg,
                                0.0,
                                180.0,
                                1.0,
                                "Edit Lead-In Sweep",
                            );
                        f.set_tip(
                            "Straight tangent segment length between horizontal lead arc and wall",
                        )
                        .len(
                            "Linear Tangent",
                            &mut op.linking.lead_in.linear_length,
                            "Edit Lead-In Linear",
                        );
                        f.set_tip(
                            "Vertical Z arc radius blending plunge into horizontal lead move",
                        )
                        .len(
                            "Vert. Radius",
                            &mut op.linking.lead_in.vertical_radius,
                            "Edit Vertical Lead Radius",
                        );
                    }
                    f.set_tip(
                        "Mirror Lead-In arc/tangent geometry symmetrically when exiting contour wall, or uncheck to configure independent lead-out",
                    )
                    .check(
                        "Lead-Out",
                        &mut op.linking.lead_out_same_as_in,
                        "Mirror Lead-In",
                        "Toggle Mirror Lead-Out",
                    );
                    if !op.linking.lead_out_same_as_in {
                        f.set_tip(
                            "Smooth arc/tangent exit off contour walls to prevent dwell witness marks",
                        )
                        .toggle(
                            "Tangent Lead-Out",
                            &mut op.linking.lead_out.enabled,
                            "Toggle Lead-Out",
                        );
                        if op.linking.lead_out.enabled {
                            f.set_tip("XY arc radius of the independent tangent lead-out move")
                                .len(
                                    "Lead-Out Radius",
                                    &mut op.linking.lead_out.horizontal_radius,
                                    "Edit Lead-Out Radius",
                                );
                            f.set_tip(
                                "Included XY arc sweep angle (°) of the independent tangent lead-out move",
                            )
                            .angle_deg(
                                "Lead-Out Sweep",
                                &mut op.linking.lead_out.horizontal_sweep_deg,
                                0.0,
                                180.0,
                                1.0,
                                "Edit Lead-Out Sweep",
                            );
                            f.set_tip(
                                "Straight tangent segment length between wall and horizontal lead-out arc",
                            )
                            .len(
                                "Lead-Out Linear",
                                &mut op.linking.lead_out.linear_length,
                                "Edit Lead-Out Linear",
                            );
                            f.set_tip(
                                "Vertical Z arc radius blending horizontal lead-out into retract",
                            )
                            .len(
                                "Lead-Out Vert. R",
                                &mut op.linking.lead_out.vertical_radius,
                                "Edit Vertical Lead-Out Radius",
                            );
                        }
                    }
                    f.set_tip(
                        "Extra travel past closed contour start point before lead-out to remove seam cusp",
                    )
                    .len(
                        "Seam Overlap",
                        &mut op.linking.seam_overlap,
                        "Edit Seam Overlap",
                    );
                    if let Some(lbl) = f.take_undo_label() {
                        *mutated_label = Some(lbl);
                    }
                });
            },
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_math::DisplayUnit;

    use super::*;

    fn collect_shape_texts(shapes: &[egui::epaint::ClippedShape], out: &mut Vec<String>) {
        fn visit(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => {
                    for s in v {
                        visit(s, out);
                    }
                }
                _ => {}
            }
        }
        for cs in shapes {
            visit(&cs.shape, out);
        }
    }

    fn render_linking_texts(op: &mut Operation) -> String {
        let ctx = egui::Context::default();
        let eval_ctx = EvalContext::new(DisplayUnit::Millimeter);
        let mut mutated = None;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(420.0, 1200.0),
                )),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    show_linking_tab(ui, op, 0, 0, &eval_ctx, &mut mutated);
                });
            },
        );
        out.textures_delta.clear();
        let mut texts = Vec::new();
        collect_shape_texts(&out.shapes, &mut texts);
        texts.join("\n")
    }

    #[test]
    fn linking_tab_visibility_gates_pocket2d_lead_card_on_finish_wall_pass() {
        let mut pkt = Operation::new("op_pkt", "Pocket", OperationKind::Pocket2D);
        // Default Pocket2D has finish_wall_pass == true
        let vis_on = linking_tab_visibility(&pkt);
        assert!(vis_on.show_retract_card);
        assert!(vis_on.show_entry_card);
        assert!(vis_on.show_lead_card);
        assert_eq!(
            vis_on.lead_card_title,
            "Finish Wall Lead-In / Lead-Out & Seam"
        );

        if let StrategyParams::Pocket2D(p) = pkt.strategy_mut() {
            p.finish_wall_pass = false;
        }
        let vis_off = linking_tab_visibility(&pkt);
        assert!(vis_off.show_retract_card);
        assert!(vis_off.show_entry_card);
        assert!(!vis_off.show_lead_card);

        for kind in [
            OperationKind::Contour2D,
            OperationKind::ChamferTrace,
            OperationKind::Deburr3D,
        ] {
            let op = Operation::new("op_c", "Contour", kind);
            let vis = linking_tab_visibility(&op);
            assert!(vis.show_retract_card && vis.show_entry_card && vis.show_lead_card);
            assert_eq!(vis.lead_card_title, "Lead-In / Lead-Out & Seam");
        }
    }

    #[test]
    fn linking_tab_headless_renders_finish_wall_card_conditionally_on_pocket2d() {
        let mut pkt = Operation::new("op_pkt", "Pocket", OperationKind::Pocket2D);
        let texts_on = render_linking_texts(&mut pkt);
        assert!(texts_on.contains("Retract & Stay-Down Policy"));
        assert!(texts_on.contains("Ramp & Cavity Entry"));
        assert!(texts_on.contains("Finish Wall Lead-In / Lead-Out & Seam"));
        assert!(texts_on.contains("Tangent Lead-In"));
        assert!(texts_on.contains("Seam Overlap"));

        if let StrategyParams::Pocket2D(p) = pkt.strategy_mut() {
            p.finish_wall_pass = false;
        }
        let texts_off = render_linking_texts(&mut pkt);
        assert!(texts_off.contains("Retract & Stay-Down Policy"));
        assert!(texts_off.contains("Ramp & Cavity Entry"));
        assert!(!texts_off.contains("Finish Wall Lead-In / Lead-Out & Seam"));
        assert!(!texts_off.contains("Tangent Lead-In"));
        assert!(!texts_off.contains("Seam Overlap"));
    }
}
