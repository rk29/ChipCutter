use chip_cam::{Operation, OperationKind, VCarveClearingKind, VCarveInlayMode, VCarveParams};
use chip_math::ParamLength;
use chip_tools::{
    AUTO_MATERIAL_PRESET_ID, PresetMatchQuality, Tool, ToolId, WorkpieceMaterialProfile,
    is_auto_material_preset_id,
};

use super::PassItemCtx;
use crate::{
    theme::ThemeTokens,
    widgets::{BadgeTone, BannerKind, COMBO_COL_WIDTH, badge_pill, inline_banner, section_card},
};

/// Authored preset entry for a Stage 1 flat-clearing cutter candidate.
#[derive(Debug, Clone)]
pub struct ClearingPresetOption {
    pub id: String,
    pub name: String,
    pub material: String,
    pub quality: PresetMatchQuality,
}

/// Stage 1 flat-clearing cutter candidate and its available cutting presets.
#[derive(Debug, Clone)]
pub struct ClearingToolCandidate {
    pub id: ToolId,
    pub label: String,
    pub tool: Tool,
    pub presets: Vec<ClearingPresetOption>,
    pub best_preset_id: String,
}

pub(super) struct VCarveParamsUiCtx<'a> {
    pub p: &'a mut VCarveParams,
    pub clearing_tool_candidates: &'a [ClearingToolCandidate],
    pub proj_mat: &'a WorkpieceMaterialProfile,
    pub active_machine_max_rpm: Option<f64>,
    pub item: PassItemCtx<'a>,
}

pub(super) fn show_vcarve_params(ui: &mut egui::Ui, ctx: VCarveParamsUiCtx<'_>) {
    let VCarveParamsUiCtx {
        p,
        clearing_tool_candidates,
        proj_mat,
        active_machine_max_rpm,
        mut item,
    } = ctx;
    let (setup_idx, op_idx) = item.ids();
    let tok = ThemeTokens::from_ui(ui);

    section_card(
        ui,
        ("vc_strategy_card", setup_idx, op_idx),
        "V-Carve Strategy",
        true,
        |ui| {
            let mut has_flat_depth = p.flat_depth.is_some();
            item.grid(ui, "vc_strategy_grid", |f| {
                if f.set_tip("Clamp V-bit medial-axis carving at a flat floor depth (d_flat) for wide letters and V-inlays")
                    .row("Flat Floor Limit", |ui| {
                        ui.checkbox(&mut has_flat_depth, "Limit Max Depth")
                            .on_hover_text("Clamp V-bit depth at a flat floor (d_flat) for wide letters, signs, and V-inlays")
                            .changed()
                    })
                {
                    p.flat_depth = if has_flat_depth {
                        Some(ParamLength::from_mm(3.0))
                    } else {
                        None
                    };
                    f.mark_changed("Toggle V-Carve Flat Depth");
                }

                if let Some(fd) = &mut p.flat_depth {
                    f.set_tip("Maximum flat pocket floor depth (d_flat) measured below Top Height");
                    f.len("Flat Depth", fd, "Edit V-Carve Flat Depth");
                    f.set_tip("Stepover used by the V-bit when clearing tight flat floor corners");
                    f.len("V-Bit Stepover", &mut p.vbit_flat_stepover, "Edit V-Bit Flat Stepover");
                }
            });

            if p.flat_depth.is_none() {
                ui.add_space(4.0);
                inline_banner(
                    ui,
                    BannerKind::Info,
                    "Full-depth medial-axis V-carving: V-bit follows Voronoi bisectors with depth proportional to local stroke width.",
                );
            }
        },
    );

    if p.flat_depth.is_some() {
        section_card(
            ui,
            ("vc_clearance_card", setup_idx, op_idx),
            "Two-Stage Flat Area Clearance",
            true,
            |ui| {
                let current_lbl = match &p.clearing_tool_id {
                    None => "None (V-Bit Clears All)".to_string(),
                    Some(cid) => clearing_tool_candidates
                        .iter()
                        .find(|cand| &cand.id == cid)
                        .map_or_else(|| cid.0.clone(), |cand| cand.label.clone()),
                };

                item.grid(ui, "vc_clearance_grid", |f| {
                    if let Some(undo) = f
                        .set_tip("Optional flat/bull-nose endmill for Stage 1 bulk flat-floor pocketing before Stage 2 V-bit bevels")
                        .row("Clearing Tool", |ui| {
                            let mut changed = None;
                            egui::ComboBox::from_id_salt(("vc_clear_tool", setup_idx, op_idx))
                                .selected_text(current_lbl)
                                .width(COMBO_COL_WIDTH)
                                .truncate()
                                .show_ui(ui, |ui| {
                                    let is_none = p.clearing_tool_id.is_none();
                                    if ui
                                        .selectable_label(is_none, "None (V-Bit Clears All Flats)")
                                        .on_hover_text("Clear flat pocket areas using only the primary V-bit")
                                        .clicked()
                                        && !is_none
                                    {
                                        p.clearing_tool_id = None;
                                        p.clearing_preset_id = None;
                                        changed = Some("Clear V-Carve Secondary Tool");
                                    }
                                    for cand in clearing_tool_candidates {
                                        let is_sel = p.clearing_tool_id.as_ref() == Some(&cand.id);
                                        if ui
                                            .selectable_label(is_sel, &cand.label)
                                            .on_hover_text("Use this flat/bull-nose endmill to clear wide flat interiors before the V-bit pass")
                                            .clicked()
                                            && !is_sel
                                        {
                                            p.clearing_tool_id = Some(cand.id.clone());
                                            p.clearing_preset_id =
                                                Some(cand.best_preset_id.clone());
                                            changed = Some("Select V-Carve Secondary Clearing Tool");
                                        }
                                    }
                                })
                                .response
                                .on_hover_text("Optional secondary flat endmill for Stage 1 flat-area clearance before V-bit beveling");
                            changed
                        })
                    {
                        f.mark_changed(undo);
                    }

                    if let Some(cid) = p.clearing_tool_id.as_ref() {
                        let clearing_cand = clearing_tool_candidates
                            .iter()
                            .find(|cand| &cand.id == cid);
                        let tool_presets = clearing_cand
                            .map(|cand| cand.presets.as_slice())
                            .unwrap_or(&[]);
                        let is_auto_clearing = p.clearing_preset_id.is_none()
                            || is_auto_material_preset_id(p.clearing_preset_id.as_deref());
                        let active_clearing_preset = if is_auto_clearing {
                            None
                        } else {
                            p.clearing_preset_id
                                .as_deref()
                                .and_then(|pid| tool_presets.iter().find(|opt| opt.id == pid))
                        };
                        let auto_lbl = format!("Auto - Derived from {}", proj_mat.name);
                        let cur_preset_lbl = if is_auto_clearing {
                            auto_lbl.clone()
                        } else if let Some(opt) = active_clearing_preset {
                            opt.name.clone()
                        } else {
                            p.clearing_preset_id
                                .clone()
                                .unwrap_or_else(|| auto_lbl.clone())
                        };
                        let matching_presets: Vec<&ClearingPresetOption> = tool_presets
                            .iter()
                            .filter(|opt| {
                                matches!(
                                    opt.quality,
                                    PresetMatchQuality::Exact | PresetMatchQuality::FamilyFallback
                                )
                            })
                            .collect();
                        let other_presets: Vec<&ClearingPresetOption> = tool_presets
                            .iter()
                            .filter(|opt| opt.quality == PresetMatchQuality::Mismatch)
                            .collect();

                        if f.set_tip(
                            "Material cutting preset used for Stage 1 flat-clearing tool RPM, feedrates, stepdown, and coolant",
                        )
                        .row("Clearing Preset", |ui| {
                            let mut changed = false;
                            egui::ComboBox::from_id_salt(("vc_clear_preset", setup_idx, op_idx))
                                .selected_text(&cur_preset_lbl)
                                .width(COMBO_COL_WIDTH)
                                .height(340.0)
                                .truncate()
                                .show_ui(ui, |ui| {
                                    if ui
                                        .selectable_label(is_auto_clearing, &auto_lbl)
                                        .on_hover_text(
                                            "Synthesize physics-derived Stage 1 cutting parameters from the project workpiece material",
                                        )
                                        .clicked()
                                        && !is_auto_clearing
                                    {
                                        p.clearing_preset_id =
                                            Some(AUTO_MATERIAL_PRESET_ID.to_string());
                                        changed = true;
                                    }
                                    if !matching_presets.is_empty() {
                                        ui.separator();
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "Matching {}",
                                                proj_mat.name
                                            ))
                                            .small()
                                            .strong()
                                            .color(tok.text_muted),
                                        );
                                        for opt in &matching_presets {
                                            let is_sel = !is_auto_clearing
                                                && p.clearing_preset_id.as_deref()
                                                    == Some(opt.id.as_str());
                                            let tag = if opt.quality == PresetMatchQuality::Exact {
                                                "[Exact]"
                                            } else {
                                                "[Family]"
                                            };
                                            let lbl = format!(
                                                "{} {} ({})",
                                                opt.name, tag, opt.material
                                            );
                                            if ui
                                                .selectable_label(is_sel, lbl)
                                                .on_hover_text(
                                                    "Use this matching material preset for Stage 1 flat-area clearance",
                                                )
                                                .clicked()
                                                && !is_sel
                                            {
                                                p.clearing_preset_id = Some(opt.id.clone());
                                                changed = true;
                                            }
                                        }
                                    }
                                    if !other_presets.is_empty() {
                                        ui.separator();
                                        ui.label(
                                            egui::RichText::new("Other Materials")
                                                .small()
                                                .strong()
                                                .color(tok.text_muted),
                                        );
                                        for opt in &other_presets {
                                            let is_sel = !is_auto_clearing
                                                && p.clearing_preset_id.as_deref()
                                                    == Some(opt.id.as_str());
                                            let lbl = format!("{} [{}]", opt.name, opt.material);
                                            if ui
                                                .selectable_label(is_sel, lbl)
                                                .on_hover_text(format!(
                                                    "Warning: targets '{}' rather than project material '{}'",
                                                    opt.material, proj_mat.name
                                                ))
                                                .clicked()
                                                && !is_sel
                                            {
                                                p.clearing_preset_id = Some(opt.id.clone());
                                                changed = true;
                                            }
                                        }
                                    }
                                })
                                .response
                                .on_hover_text(
                                    "Select Auto (Derived) or an authored material cutting preset for the Stage 1 flat-clearing tool",
                                );

                            match active_clearing_preset.map(|opt| opt.quality) {
                                None => {
                                    badge_pill(ui, "Auto", BadgeTone::Info).on_hover_text(format!(
                                        "Stage 1 clearing feeds derived from '{}'",
                                        proj_mat.name
                                    ));
                                }
                                Some(PresetMatchQuality::Exact) => {
                                    badge_pill(ui, "Matches", BadgeTone::Clean).on_hover_text(
                                        format!(
                                            "Clearing preset matches '{}'",
                                            proj_mat.name
                                        ),
                                    );
                                }
                                Some(PresetMatchQuality::FamilyFallback) => {
                                    badge_pill(ui, "Family", BadgeTone::Info).on_hover_text(
                                        format!(
                                            "Material-family fallback preset for '{}'",
                                            proj_mat.name
                                        ),
                                    );
                                }
                                Some(PresetMatchQuality::Mismatch) => {
                                    badge_pill(ui, "Mismatch", BadgeTone::Warn).on_hover_text(
                                        format!(
                                            "Clearing preset does not match '{}'",
                                            proj_mat.name
                                        ),
                                    );
                                }
                            }
                            changed
                        }) {
                            f.mark_changed("Change V-Carve Clearing Preset");
                        }

                        if let Some(cand) = clearing_cand {
                            let mut eval_op =
                                Operation::new("_vc_stage1_eval", "Stage 1", OperationKind::Pocket2D);
                            eval_op.tool_id = Some(cand.id.clone());
                            eval_op.preset_id = Some(if is_auto_clearing {
                                AUTO_MATERIAL_PRESET_ID.to_string()
                            } else {
                                p.clearing_preset_id
                                    .clone()
                                    .unwrap_or_else(|| AUTO_MATERIAL_PRESET_ID.to_string())
                            });
                            let eff = eval_op.effective_cutting_params_with_material(
                                &cand.tool,
                                proj_mat,
                                active_machine_max_rpm,
                            );
                            let u = item.eval_ctx.default_unit;
                            let summary = format!(
                                "{:.0} RPM | {:.0} {} | ap {} | ae {} | {}",
                                eff.spindle_rpm,
                                u.feed_from_mm_min(eff.cutting_feed_mm_min),
                                u.feed_suffix(),
                                u.format_length(eff.stepdown_mm),
                                u.format_length(eff.stepover_mm),
                                eff.coolant.label(),
                            );
                            f.set_tip(
                                "Live effective Stage 1 clearing RPM, cutting feed, stepdown, stepover, and coolant",
                            )
                            .row("Clearing Feeds", |ui| {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(summary).small().color(tok.text_muted),
                                    )
                                    .truncate(),
                                );
                                false
                            });
                        }

                        if f.set_tip("Clearing toolpath pattern for flat interior regions")
                            .row("Stage 1 Pattern", |ui| {
                                let mut changed = false;
                                for kind in VCarveClearingKind::ALL {
                                    if ui
                                        .selectable_value(&mut p.clearing_strategy, kind, kind.label())
                                        .on_hover_text(format!("Clear flat V-carve pockets using {}", kind.label()))
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                }
                                changed
                            })
                        {
                            f.mark_changed("Change V-Carve Clearing Strategy");
                        }
                        f.set_tip("Radial stock left by Stage 1 clearing tool for seamless Stage 2 V-bit wall blending");
                        f.len("Blend Allowance", &mut p.clearing_radial_allowance, "Edit V-Carve Clearing Allowance");
                    }
                });
            },
        );
    }

    section_card(
        ui,
        ("vc_inlay_card", setup_idx, op_idx),
        "Mated Male V-Inlay Plug",
        true,
        |ui| {
            let is_male = matches!(p.inlay_mode, VCarveInlayMode::MalePlug { .. });
            let mut sel_male = is_male;

            item.grid(ui, "vc_inlay_grid", |f| {
                if let Some(undo) = f
                    .set_tip("Machine standard female V-cavity or a mirrored raised male plug with tapered wall engagement")
                    .row("Inlay Mode", |ui| {
                        let mut changed = None;
                        if ui.selectable_value(&mut sel_male, false, "Female Cavity").clicked()
                            && is_male
                        {
                            p.inlay_mode = VCarveInlayMode::Disabled;
                            changed = Some("Set V-Carve Female Cavity Mode");
                        }
                        if ui
                            .selectable_value(&mut sel_male, true, "Male Plug")
                            .on_hover_text("Generates a mirrored raised male V-inlay plug with bevel engagement (start_depth) + bottom glue gap")
                            .clicked()
                            && !is_male
                        {
                            if p.flat_depth.is_none() {
                                p.flat_depth = Some(ParamLength::from_mm(3.0));
                            }
                            p.inlay_mode = VCarveInlayMode::MalePlug {
                                start_depth: ParamLength::from_mm(2.0),
                                glue_gap_bottom: ParamLength::from_mm(1.0),
                                border_margin: ParamLength::from_mm(5.0),
                                auto_mirror_x: true,
                            };
                            changed = Some("Enable V-Inlay Male Plug Mode");
                        }
                        changed
                    })
                {
                    f.mark_changed(undo);
                }

                if let VCarveInlayMode::MalePlug {
                    start_depth,
                    glue_gap_bottom,
                    border_margin,
                    auto_mirror_x,
                } = &mut p.inlay_mode
                {
                    f.set_tip("Axial engagement depth (start_depth) where male bevel mates into female cavity");
                    f.len("Start Depth", start_depth, "Edit V-Inlay Start Depth");
                    f.set_tip("Clearance gap beneath mated plug tip for glue squeeze-out");
                    f.len("Bottom Glue Gap", glue_gap_bottom, "Edit V-Inlay Glue Gap");
                    f.set_tip("Cleared frame width machined around the raised male inlay plug");
                    f.len("Border Margin", border_margin, "Edit V-Inlay Border Margin");
                    f.set_tip("Automatically mirror artwork across X so plug flips face-down into female pocket");
                    f.check("Mirror Artwork", auto_mirror_x, "Mirror X", "Toggle V-Inlay Auto Mirror X");
                }
            });

            if let VCarveInlayMode::MalePlug {
                start_depth,
                glue_gap_bottom,
                ..
            } = &p.inlay_mode
            {
                let total_mm = start_depth.value_mm + glue_gap_bottom.value_mm;
                ui.add_space(4.0);
                inline_banner(
                    ui,
                    BannerKind::Info,
                    format!(
                        "Male plug pocket floor: {} (engagement + glue gap).",
                        item.eval_ctx.default_unit.format_length(total_mm)
                    ),
                );
            }
        },
    );
}
