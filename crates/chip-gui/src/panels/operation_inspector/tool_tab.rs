use chip_cam::{MachinabilityFix, OperationMachinabilityReport};
use chip_machines::MachineDefinition;
use chip_math::DisplayUnit;
use chip_project::ProjectDocument;
use chip_tools::{
    AUTO_MATERIAL_PRESET_ID, CoolantMode, CutterGeometry, CuttingPreset, PresetMatchQuality,
    SPINDLE_RPM_RANGE, Tool, ToolLibrary, chipload_from_feed, compute_radial_chip_thinning,
    evaluate_preset_match, feed_from_chipload, is_auto_material_preset_id,
    match_best_preset_with_quality, rpm_from_surface_speed, surface_speed_from_rpm,
};

use super::machinability_card::{MachinabilityCardCtx, show_machinability_card};
use crate::{
    theme::ThemeTokens,
    widgets::{
        BadgeTone, BannerKind, COMBO_COL_WIDTH, INPUT_COL_WIDTH, badge_pill, drag_feed_mm_min,
        drag_length_mm, grid_row, inline_banner, inspector_grid, preset_reset_controls,
        section_card,
    },
};

pub struct ToolTabCtx<'a> {
    pub project: &'a mut ProjectDocument,
    pub setup_idx: usize,
    pub op_idx: usize,
    pub global_tools: &'a ToolLibrary,
    pub active_machine: Option<&'a MachineDefinition>,
    pub display_unit: DisplayUnit,
    pub lock_chipload: &'a mut bool,
    pub open_tool_manager: &'a mut bool,
    pub open_project_material: &'a mut bool,
    pub materialize_derived_preset: &'a mut bool,
    pub machinability_report: Option<&'a OperationMachinabilityReport>,
    pub machine_name: &'a str,
    pub show_reach_heatmap: &'a mut bool,
    pub force_expand_machinability: bool,
    pub applied_fix: &'a mut Option<MachinabilityFix>,
    pub mutated_label: &'a mut Option<&'static str>,
}

pub fn show_tool_tab(ui: &mut egui::Ui, ctx: ToolTabCtx<'_>) {
    let ToolTabCtx {
        project,
        setup_idx,
        op_idx,
        global_tools,
        active_machine,
        display_unit,
        lock_chipload,
        open_tool_manager,
        open_project_material,
        materialize_derived_preset,
        machinability_report,
        machine_name,
        show_reach_heatmap,
        force_expand_machinability,
        applied_fix,
        mutated_label,
    } = ctx;

    let op_kind = project.setups[setup_idx].operations[op_idx].kind;
    let tok = ThemeTokens::from_ui(ui);
    let preferred_ids = active_machine
        .map(MachineDefinition::preferred_tool_ids)
        .unwrap_or_default();
    let active_machine_max_rpm = active_machine.map(|m| m.spindle.max_rpm);

    section_card(
        ui,
        ("tool_select_card", setup_idx, op_idx),
        "Cutter & Material Preset",
        true,
        |ui| {
            let proj_mat = project.effective_workpiece_material();
            let mat_pill_tip = format!(
                "Workpiece stock material is inherited from Project Properties (Kc {:.0} N/mm2 | us {:.2} J/mm3 | h_min {:.3} mm | {}). Click to edit in Project Inspector.",
                proj_mat.specific_cutting_force_n_mm2,
                proj_mat.specific_cutting_energy_w_s_mm3,
                proj_mat.min_chip_thickness_mm,
                proj_mat.preferred_coolant.label(),
            );
            ui.horizontal(|ui| {
                let pill_btn = egui::Button::new(
                    egui::RichText::new(format!("Project Material: {}", proj_mat.name))
                        .small()
                        .color(tok.text_primary),
                )
                .fill(tok.panel_bg)
                .stroke(egui::Stroke::new(1.0, tok.border))
                .corner_radius(egui::CornerRadius::same(10));
                if ui.add(pill_btn).on_hover_text(mat_pill_tip).clicked() {
                    *open_project_material = true;
                }
            });
            ui.add_space(4.0);

            let cur_tid = project.setups[setup_idx].operations[op_idx].tool_id.clone();
            let mut selected_candidate: Option<Tool> = None;

            inspector_grid(ui, ("tool_select_grid", setup_idx, op_idx), |ui| {
                grid_row(
                    ui,
                    "Active Cutter",
                    Some(
                        "Select a compatible cutter from Project Tools, Preferred Machine Tools, or the Global Tool Library",
                    ),
                    |ui| {
                        let mut project_compat: Vec<&Tool> = Vec::new();
                        let mut preferred_compat: Vec<&Tool> = Vec::new();
                        let mut global_other_compat: Vec<&Tool> = Vec::new();
                        let mut incompat_tools: Vec<&Tool> = Vec::new();
                        for pt in &project.tools {
                            if op_kind.is_compatible_with_tool(pt) {
                                project_compat.push(pt);
                            } else {
                                incompat_tools.push(pt);
                            }
                        }
                        for gt in &global_tools.tools {
                            if project.tools.iter().any(|pt| pt.id == gt.id) {
                                continue;
                            }
                            if op_kind.is_compatible_with_tool(gt) {
                                if preferred_ids.contains(&gt.id) {
                                    preferred_compat.push(gt);
                                } else {
                                    global_other_compat.push(gt);
                                }
                            } else {
                                incompat_tools.push(gt);
                            }
                        }

                        let selected_label = cur_tid
                            .as_ref()
                            .and_then(|id| {
                                project
                                    .tools
                                    .iter()
                                    .chain(global_tools.tools.iter())
                                    .find(|t| &t.id == id)
                            })
                            .map(|t| t.summary_label())
                            .unwrap_or_else(|| "Select a Tool...".to_string());

                        let total_compat = project_compat.len()
                            + preferred_compat.len()
                            + global_other_compat.len();
                        let filter_id =
                            ui.make_persistent_id(("op_tool_filter", setup_idx, op_idx));
                        let show_incompat_id =
                            ui.make_persistent_id(("op_tool_show_incompat", setup_idx, op_idx));

                        egui::ComboBox::from_id_salt(("op_tool_cb", setup_idx, op_idx))
                            .width(COMBO_COL_WIDTH)
                            .truncate()
                            .selected_text(selected_label)
                            .show_ui(ui, |ui| {
                                let mut filter_txt = if total_compat > 6 {
                                    let mut txt = ui
                                        .data_mut(|d| d.get_temp::<String>(filter_id))
                                        .unwrap_or_default();
                                    ui.add(
                                        egui::TextEdit::singleline(&mut txt)
                                            .desired_width(COMBO_COL_WIDTH - 12.0)
                                            .hint_text("Search tools..."),
                                    );
                                    ui.data_mut(|d| d.insert_temp(filter_id, txt.clone()));
                                    ui.separator();
                                    txt
                                } else {
                                    String::new()
                                };
                                filter_txt = filter_txt.trim().to_ascii_lowercase();
                                let matches_filter = |t: &Tool| -> bool {
                                    filter_txt.is_empty()
                                        || t.summary_label()
                                            .to_ascii_lowercase()
                                            .contains(&filter_txt)
                                };

                                let mut rendered_section = false;
                                if !project_compat.is_empty() {
                                    rendered_section = true;
                                    ui.label(
                                        egui::RichText::new("Project Tools")
                                            .small()
                                            .strong()
                                            .color(tok.text_muted),
                                    );
                                    for &candidate in &project_compat {
                                        if !matches_filter(candidate) {
                                            continue;
                                        }
                                        let is_sel = cur_tid.as_ref() == Some(&candidate.id);
                                        if ui
                                            .selectable_label(is_sel, candidate.summary_label())
                                            .on_hover_text(
                                                "Assign this project tool to the operation",
                                            )
                                            .clicked()
                                            && !is_sel
                                        {
                                            selected_candidate = Some(candidate.clone());
                                        }
                                    }
                                }

                                if !preferred_compat.is_empty() {
                                    if rendered_section {
                                        ui.separator();
                                    }
                                    rendered_section = true;
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "Preferred for {machine_name}"
                                        ))
                                        .small()
                                        .strong()
                                        .color(tok.text_muted),
                                    );
                                    for &candidate in &preferred_compat {
                                        if !matches_filter(candidate) {
                                            continue;
                                        }
                                        let is_sel = cur_tid.as_ref() == Some(&candidate.id);
                                        if ui
                                            .selectable_label(is_sel, candidate.summary_label())
                                            .on_hover_text(
                                                "Embed from preferred machine starter set and assign to this operation",
                                            )
                                            .clicked()
                                            && !is_sel
                                        {
                                            selected_candidate = Some(candidate.clone());
                                        }
                                    }
                                }

                                if !global_other_compat.is_empty() {
                                    if rendered_section {
                                        ui.separator();
                                    }
                                    ui.label(
                                        egui::RichText::new("Global Tool Library")
                                            .small()
                                            .strong()
                                            .color(tok.text_muted),
                                    );
                                    for &candidate in &global_other_compat {
                                        if !matches_filter(candidate) {
                                            continue;
                                        }
                                        let is_sel = cur_tid.as_ref() == Some(&candidate.id);
                                        if ui
                                            .selectable_label(is_sel, candidate.summary_label())
                                            .on_hover_text(
                                                "Embed from Global Tool Library and assign to this operation",
                                            )
                                            .clicked()
                                            && !is_sel
                                        {
                                            selected_candidate = Some(candidate.clone());
                                        }
                                    }
                                }

                                if total_compat == 0 {
                                    ui.weak("No compatible cutters found in Global Tool Library.");
                                }

                                if !incompat_tools.is_empty() {
                                    ui.separator();
                                    let mut show_incompat = ui
                                        .data_mut(|d| d.get_temp::<bool>(show_incompat_id))
                                        .unwrap_or(false);
                                    ui.checkbox(
                                        &mut show_incompat,
                                        format!("Show incompatible ({})", incompat_tools.len()),
                                    );
                                    ui.data_mut(|d| {
                                        d.insert_temp(show_incompat_id, show_incompat);
                                    });
                                    if show_incompat {
                                        for &candidate in &incompat_tools {
                                            if !matches_filter(candidate) {
                                                continue;
                                            }
                                            let is_sel = cur_tid.as_ref() == Some(&candidate.id);
                                            if ui
                                                .selectable_label(
                                                    is_sel,
                                                    format!("[Incompat] {}", candidate.summary_label()),
                                                )
                                                .on_hover_text(
                                                    "Warning: this cutter geometry is incompatible with the selected strategy",
                                                )
                                                .clicked()
                                                && !is_sel
                                            {
                                                selected_candidate = Some(candidate.clone());
                                            }
                                        }
                                    }
                                }
                            })
                            .response
                            .on_hover_text("Select cutting tool assigned to this CAM operation");
                        if ui
                            .small_button("Edit...")
                            .on_hover_text(
                                "Open Tool Library Manager to edit cutter geometry or presets",
                            )
                            .clicked()
                        {
                            *open_tool_manager = true;
                        }
                    },
                );

                if let Some(chosen) = selected_candidate.take() {
                    let material = project.effective_workpiece_material();
                    let matched_preset_id = match match_best_preset_with_quality(&chosen, &material)
                    {
                        Some(res)
                            if matches!(
                                res.quality,
                                PresetMatchQuality::Exact | PresetMatchQuality::FamilyFallback
                            ) =>
                        {
                            Some(res.preset.id.clone())
                        }
                        _ => Some(AUTO_MATERIAL_PRESET_ID.to_string()),
                    };
                    project.ensure_tool_embedded(&chosen);
                    let op = &mut project.setups[setup_idx].operations[op_idx];
                    op.tool_id = Some(chosen.id.clone());
                    op.preset_id = matched_preset_id;
                    op.feed_overrides.clear_all();
                    *mutated_label = Some("Assign Tool to Operation");
                }

                let active_tool_opt = project.setups[setup_idx].operations[op_idx]
                    .tool_id
                    .as_ref()
                    .and_then(|id| project.tool(id).cloned());

                if let Some(ref active_tool) = active_tool_opt {
                    match active_tool.geometry {
                        CutterGeometry::TaperedBallEndmill {
                            tip_diameter_mm,
                            taper_angle_deg,
                            flute_length_mm,
                            shank_diameter_mm,
                            ..
                        } => {
                            let upper_d = CutterGeometry::tapered_ball_top_diameter_mm(
                                tip_diameter_mm,
                                taper_angle_deg,
                                flute_length_mm,
                                shank_diameter_mm,
                            );
                            grid_row(
                                ui,
                                "Cutter Profile",
                                Some(
                                    "Tapered ball-nose tip diameter, per-side taper angle, and derived upper cutting diameter",
                                ),
                                |ui| {
                                    badge_pill(ui, "Tapered Ball", BadgeTone::Info);
                                    ui.monospace(format!(
                                        "Tip {} | {:.1} deg/side | Upper {}",
                                        display_unit.format_length(tip_diameter_mm),
                                        taper_angle_deg,
                                        display_unit.format_length(upper_d),
                                    ));
                                },
                            );
                        }
                        CutterGeometry::ChamferMill {
                            tip_diameter_mm,
                            included_angle_deg,
                            ..
                        } => {
                            grid_row(
                                ui,
                                "Cutter Profile",
                                Some(
                                    "Conical chamfer / V-engraving included angle and flat tip diameter",
                                ),
                                |ui| {
                                    badge_pill(ui, "V-Bit / Chamfer", BadgeTone::Info);
                                    ui.monospace(format!(
                                        "{included_angle_deg:.1} deg | Tip {}",
                                        display_unit.format_length(tip_diameter_mm),
                                    ));
                                },
                            );
                        }
                        _ => {}
                    }

                    let raw_pid = project.setups[setup_idx].operations[op_idx]
                        .preset_id
                        .clone();
                    let is_auto_selected = is_auto_material_preset_id(raw_pid.as_deref())
                        || (raw_pid.is_none() && active_tool.presets.is_empty());
                    let active_authored: Option<&CuttingPreset> = if is_auto_selected {
                        None
                    } else {
                        raw_pid
                            .as_deref()
                            .and_then(|pid| active_tool.presets.iter().find(|p| p.id == pid))
                            .or_else(|| active_tool.presets.first())
                    };
                    let current_quality: Option<PresetMatchQuality> =
                        active_authored.map(|p| evaluate_preset_match(p, &proj_mat));

                    let mut matching_presets: Vec<(&CuttingPreset, PresetMatchQuality)> =
                        Vec::new();
                    let mut other_presets: Vec<&CuttingPreset> = Vec::new();
                    for p in &active_tool.presets {
                        let q = evaluate_preset_match(p, &proj_mat);
                        match q {
                            PresetMatchQuality::Exact | PresetMatchQuality::FamilyFallback => {
                                matching_presets.push((p, q));
                            }
                            PresetMatchQuality::Mismatch => other_presets.push(p),
                        }
                    }
                    let has_exact_authored = matching_presets
                        .iter()
                        .any(|(_, q)| *q == PresetMatchQuality::Exact);

                    let auto_label = format!("Auto - Derived from {}", proj_mat.name);
                    let cur_preset_text = if is_auto_selected {
                        auto_label.clone()
                    } else if let Some(p) = active_authored {
                        p.name.clone()
                    } else {
                        auto_label.clone()
                    };

                    grid_row(
                        ui,
                        "Material Preset",
                        Some(
                            "Choose Auto (physics-derived from project material) or an authored cutter preset",
                        ),
                        |ui| {
                            egui::ComboBox::from_id_salt(("op_preset_cb", setup_idx, op_idx))
                                .width(COMBO_COL_WIDTH)
                                .height(340.0)
                                .truncate()
                                .selected_text(&cur_preset_text)
                                .show_ui(ui, |ui| {
                                    if ui
                                        .selectable_label(is_auto_selected, &auto_label)
                                        .on_hover_text(
                                            "Synthesize physics-based RPM, chipload, feedrates, ap, ae, and coolant from the project workpiece material",
                                        )
                                        .clicked()
                                        && !is_auto_selected
                                    {
                                        let op =
                                            &mut project.setups[setup_idx].operations[op_idx];
                                        op.preset_id =
                                            Some(AUTO_MATERIAL_PRESET_ID.to_string());
                                        op.feed_overrides.clear_all();
                                        *mutated_label = Some("Use Derived Material Preset");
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
                                        for (p, q) in &matching_presets {
                                            let is_p = !is_auto_selected
                                                && active_authored
                                                    .is_some_and(|ap| ap.id == p.id);
                                            let tag = if *q == PresetMatchQuality::Exact {
                                                "[Exact]"
                                            } else {
                                                "[Family]"
                                            };
                                            let item_lbl =
                                                format!("{} {} ({})", p.name, tag, p.material);
                                            if ui
                                                .selectable_label(is_p, item_lbl)
                                                .on_hover_text(
                                                    "Load feeds, speeds, and stepover defaults from this matching material preset",
                                                )
                                                .clicked()
                                                && !is_p
                                            {
                                                let op = &mut project.setups[setup_idx]
                                                    .operations[op_idx];
                                                op.preset_id = Some(p.id.clone());
                                                op.feed_overrides.clear_all();
                                                *mutated_label = Some("Change Material Preset");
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
                                        for p in &other_presets {
                                            let is_p = !is_auto_selected
                                                && active_authored
                                                    .is_some_and(|ap| ap.id == p.id);
                                            let item_lbl =
                                                format!("{} [{}]", p.name, p.material);
                                            if ui
                                                .selectable_label(is_p, item_lbl)
                                                .on_hover_text(format!(
                                                    "Warning: targets '{}' rather than project material '{}'",
                                                    p.material, proj_mat.name
                                                ))
                                                .clicked()
                                                && !is_p
                                            {
                                                let op = &mut project.setups[setup_idx]
                                                    .operations[op_idx];
                                                op.preset_id = Some(p.id.clone());
                                                op.feed_overrides.clear_all();
                                                *mutated_label = Some("Change Material Preset");
                                            }
                                        }
                                    }
                                })
                                .response
                                .on_hover_text(
                                    "Choose Auto (Derived) or an authored material cutting preset",
                                );

                            match current_quality {
                                None => {
                                    badge_pill(ui, "Auto", BadgeTone::Info).on_hover_text(format!(
                                        "Dynamically derived from '{}' cutting physics",
                                        proj_mat.name
                                    ));
                                }
                                Some(PresetMatchQuality::Exact) => {
                                    badge_pill(ui, "Matches", BadgeTone::Clean).on_hover_text(
                                        format!(
                                            "Preset matches project material '{}'",
                                            proj_mat.name
                                        ),
                                    );
                                }
                                Some(PresetMatchQuality::FamilyFallback) => {
                                    let p_mat =
                                        active_authored.map_or("Unknown", |p| p.material.as_str());
                                    badge_pill(ui, "Family", BadgeTone::Info).on_hover_text(
                                        format!(
                                            "Using '{p_mat}' preset as a material-family fallback for '{}'",
                                            proj_mat.name
                                        ),
                                    );
                                }
                                Some(PresetMatchQuality::Mismatch) => {
                                    let p_mat =
                                        active_authored.map_or("Unknown", |p| p.material.as_str());
                                    badge_pill(ui, "Mismatch", BadgeTone::Warn).on_hover_text(
                                        format!(
                                            "Preset targets '{p_mat}' which does not match project material '{}'",
                                            proj_mat.name
                                        ),
                                    );
                                }
                            }
                        },
                    );

                    let show_use_derived = matches!(
                        current_quality,
                        Some(PresetMatchQuality::Mismatch | PresetMatchQuality::FamilyFallback)
                    );
                    let show_save_preset = !has_exact_authored
                        && (is_auto_selected
                            || matches!(
                                current_quality,
                                Some(
                                    PresetMatchQuality::Mismatch
                                        | PresetMatchQuality::FamilyFallback
                                )
                            ));
                    if show_use_derived || show_save_preset {
                        grid_row(ui, "", None, |ui| {
                            if show_use_derived
                                && ui
                                    .small_button("Use Derived")
                                    .on_hover_text(format!(
                                        "Switch this operation to Auto (Derived from {}) and clear local feed overrides",
                                        proj_mat.name
                                    ))
                                    .clicked()
                            {
                                let op = &mut project.setups[setup_idx].operations[op_idx];
                                op.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
                                op.feed_overrides.clear_all();
                                *mutated_label = Some("Use Derived Material Preset");
                            }
                            if show_save_preset
                                && ui
                                    .small_button("+ Save Preset")
                                    .on_hover_text(format!(
                                        "Materialize a physics-derived '{}' preset onto this cutter and assign it (undoable)",
                                        proj_mat.name
                                    ))
                                    .clicked()
                            {
                                *materialize_derived_preset = true;
                            }
                        });
                    }

                    grid_row(
                        ui,
                        "RPM Coupling",
                        Some(
                            "Keep chipload per tooth constant when editing Spindle RPM or Surface Speed",
                        ),
                        |ui| {
                            ui.checkbox(lock_chipload, "Lock Chipload")
                                .on_hover_text("Keep chipload per tooth constant by scaling feedrate automatically when RPM or Surface Speed changes");
                            let op = &mut project.setups[setup_idx].operations[op_idx];
                            if !op.feed_overrides.is_all_inherited()
                                && ui
                                    .small_button("Reset")
                                    .on_hover_text(
                                        "Revert all locally overridden feeds/speeds to the material preset",
                                    )
                                    .clicked()
                            {
                                op.feed_overrides.clear_all();
                                *mutated_label = Some("Reset Feed/Speed Overrides");
                            }
                        },
                    );
                }
            });

            let active_check = project.setups[setup_idx].operations[op_idx]
                .tool_id
                .as_ref()
                .and_then(|id| project.tool(id));
            match active_check {
                None => {
                    ui.add_space(4.0);
                    inline_banner(
                        ui,
                        BannerKind::Info,
                        "Assign a tool above to configure cutting presets and coupled SFM/chipload.",
                    );
                }
                Some(t) if !op_kind.is_compatible_with_tool(t) => {
                    ui.add_space(4.0);
                    inline_banner(
                        ui,
                        BannerKind::Error,
                        format!(
                            "'{}' is not compatible with {}!",
                            t.geometry.kind_label(),
                            op_kind.label()
                        ),
                    );
                }
                Some(_) => {}
            }
        },
    );

    let Some(active_tool) = project.setups[setup_idx].operations[op_idx]
        .tool_id
        .as_ref()
        .and_then(|id| project.tool(id).cloned())
    else {
        return;
    };

    let proj_mat = project.effective_workpiece_material();
    let op = &mut project.setups[setup_idx].operations[op_idx];
    let eff =
        op.effective_cutting_params_with_material(&active_tool, &proj_mat, active_machine_max_rpm);
    let preset_baseline = {
        let mut base_op = op.clone();
        base_op.feed_overrides.clear_all();
        base_op.effective_cutting_params_with_material(
            &active_tool,
            &proj_mat,
            active_machine_max_rpm,
        )
    };
    let dia_mm = active_tool.geometry.cutting_diameter_mm();
    let flutes = active_tool.geometry.flutes();

    section_card(
        ui,
        ("tool_spindle_card", setup_idx, op_idx),
        "Coupled Spindle & Surface Speed",
        true,
        |ui| {
            inspector_grid(ui, ("tool_spindle_grid", setup_idx, op_idx), |ui| {
                let mut rpm_val = eff.spindle_rpm;
                let preset_rpm_summary = format!("{:.0} RPM", preset_baseline.spindle_rpm);
                grid_row(
                    ui,
                    "Spindle Speed",
                    Some("Rotational spindle speed (coupled to Surface Speed via cutter diameter)"),
                    |ui| {
                        let r = ui
                            .add(
                                egui::DragValue::new(&mut rpm_val)
                                    .speed(25.0)
                                    .range(SPINDLE_RPM_RANGE)
                                    .suffix(" RPM"),
                            )
                            .on_hover_text(format!(
                                "Spindle rotation speed (RPM); coupled to Surface Speed and Chipload (preset: {preset_rpm_summary})"
                            ));
                        if r.changed() {
                            op.feed_overrides.spindle_rpm = Some(rpm_val);
                            if let (true, Some(fz)) = (
                                *lock_chipload,
                                chipload_from_feed(
                                    eff.spindle_rpm,
                                    flutes,
                                    eff.cutting_feed_mm_min,
                                ),
                            ) {
                                op.feed_overrides.cutting_feed_mm_min =
                                    Some(feed_from_chipload(rpm_val, flutes, fz));
                            }
                            *mutated_label = Some("Adjust Spindle RPM");
                        }
                        if preset_reset_controls(
                            ui,
                            op.feed_overrides.spindle_rpm.is_some(),
                            &preset_rpm_summary,
                        ) {
                            op.feed_overrides.spindle_rpm = None;
                            *mutated_label = Some("Reset Spindle RPM");
                        }
                    },
                );

                let cur_vc_m_min = surface_speed_from_rpm(rpm_val, dia_mm).unwrap_or(0.0);
                let mut vc_disp = display_unit.surface_speed_from_m_min(cur_vc_m_min);
                grid_row(
                    ui,
                    "Surface Speed",
                    Some("Peripheral cutting speed Vc = π · D · RPM"),
                    |ui| {
                        let r = ui
                            .add(
                                egui::DragValue::new(&mut vc_disp)
                                    .speed(1.0)
                                    .range(1.0..=5_000.0)
                                    .suffix(format!(" {}", display_unit.surface_speed_suffix())),
                            )
                            .on_hover_text("Peripheral cutter surface speed (m/min or SFM); automatically updates Spindle RPM");
                        if r.changed() {
                            let new_vc_m = display_unit.surface_speed_to_m_min(vc_disp);
                            if let Some(new_rpm) = rpm_from_surface_speed(new_vc_m, dia_mm) {
                                op.feed_overrides.spindle_rpm = Some(new_rpm);
                                if let (true, Some(fz)) = (
                                    *lock_chipload,
                                    chipload_from_feed(
                                        eff.spindle_rpm,
                                        flutes,
                                        eff.cutting_feed_mm_min,
                                    ),
                                ) {
                                    op.feed_overrides.cutting_feed_mm_min =
                                        Some(feed_from_chipload(new_rpm, flutes, fz));
                                }
                                *mutated_label = Some("Adjust Surface Speed");
                            }
                        }
                    },
                );
            });
        },
    );

    let eff2 =
        op.effective_cutting_params_with_material(&active_tool, &proj_mat, active_machine_max_rpm);
    let cur_fz_mm =
        chipload_from_feed(eff2.spindle_rpm, flutes, eff2.cutting_feed_mm_min).unwrap_or(0.0);

    section_card(
        ui,
        ("tool_feed_card", setup_idx, op_idx),
        "Feedrate, Stepover, & Coolant",
        true,
        |ui| {
            inspector_grid(ui, ("tool_feed_grid", setup_idx, op_idx), |ui| {
                let mut vf_mm = eff2.cutting_feed_mm_min;
                let preset_vf_summary = format!(
                    "{:.1} {}",
                    display_unit.feed_from_mm_min(preset_baseline.cutting_feed_mm_min),
                    display_unit.feed_suffix()
                );
                grid_row(
                    ui,
                    "Cutting Feed",
                    Some("Linear XY cutting feedrate Vf = RPM * flutes * fz"),
                    |ui| {
                        if drag_feed_mm_min(
                            ui,
                            ("op_cut_feed", setup_idx, op_idx),
                            &mut vf_mm,
                            display_unit,
                            1.0,
                            25_000.0,
                            INPUT_COL_WIDTH + 16.0,
                        ) {
                            op.feed_overrides.cutting_feed_mm_min = Some(vf_mm);
                            *mutated_label = Some("Adjust Cutting Feedrate");
                        }
                        if preset_reset_controls(
                            ui,
                            op.feed_overrides.cutting_feed_mm_min.is_some(),
                            &preset_vf_summary,
                        ) {
                            op.feed_overrides.cutting_feed_mm_min = None;
                            *mutated_label = Some("Reset Cutting Feedrate");
                        }
                    },
                );

                let mut fz_disp = display_unit.chipload_from_mm(cur_fz_mm);
                let chipload_lbl = format!("Chipload ({flutes} fl)");
                grid_row(
                    ui,
                    &chipload_lbl,
                    Some("Uncut chip thickness per flute tooth (fz)"),
                    |ui| {
                        let r = ui
                            .add(
                                egui::DragValue::new(&mut fz_disp)
                                    .speed(0.001)
                                    .max_decimals(5)
                                    .range(0.0001..=5.0)
                                    .suffix(format!(" {}", display_unit.chipload_suffix())),
                            )
                            .on_hover_text("Uncut chip thickness per flute tooth; automatically updates Cutting Feed");
                        if r.changed() {
                            let new_fz_mm = display_unit.chipload_to_mm(fz_disp);
                            op.feed_overrides.cutting_feed_mm_min =
                                Some(feed_from_chipload(eff2.spindle_rpm, flutes, new_fz_mm));
                            *mutated_label = Some("Adjust Chipload");
                        }
                    },
                );

                // Lead-In / Lead-Out Feedrate override
                show_feed_override_row(
                    ui,
                    FeedOverrideRowSpec {
                        id_salt: ("op_lead_feed", setup_idx, op_idx),
                        label: "Lead Feed",
                        tooltip: "Feedrate for tangent lead-in and lead-out arc/linear moves",
                        effective_mm_min: eff2.lead_feed_mm_min,
                        preset_mm_min: preset_baseline.lead_feed_mm_min,
                        display_unit,
                        edit_undo_label: "Adjust Lead Feedrate",
                        reset_undo_label: "Reset Lead Feedrate",
                    },
                    &mut op.feed_overrides.lead_feed_mm_min,
                    mutated_label,
                );

                // Ramp Feedrate override
                show_feed_override_row(
                    ui,
                    FeedOverrideRowSpec {
                        id_salt: ("op_ramp_feed", setup_idx, op_idx),
                        label: "Ramp Feed",
                        tooltip: "Feedrate during helical and linear cavity entry ramps",
                        effective_mm_min: eff2.ramp_feed_mm_min,
                        preset_mm_min: preset_baseline.ramp_feed_mm_min,
                        display_unit,
                        edit_undo_label: "Adjust Ramp Feedrate",
                        reset_undo_label: "Reset Ramp Feedrate",
                    },
                    &mut op.feed_overrides.ramp_feed_mm_min,
                    mutated_label,
                );

                // Plunge Feedrate override
                show_feed_override_row(
                    ui,
                    FeedOverrideRowSpec {
                        id_salt: ("op_plunge_feed", setup_idx, op_idx),
                        label: "Plunge Feed",
                        tooltip: "Vertical Z plunge and drilling feedrate",
                        effective_mm_min: eff2.plunge_feed_mm_min,
                        preset_mm_min: preset_baseline.plunge_feed_mm_min,
                        display_unit,
                        edit_undo_label: "Adjust Plunge Feedrate",
                        reset_undo_label: "Reset Plunge Feedrate",
                    },
                    &mut op.feed_overrides.plunge_feed_mm_min,
                    mutated_label,
                );

                // Axial Stepdown override
                let mut ap_mm = eff2.stepdown_mm;
                let preset_ap_str = display_unit.format_length(preset_baseline.stepdown_mm);
                grid_row(
                    ui,
                    "Axial Stepdown",
                    Some(
                        "Per-operation axial depth of cut (ap) override (defaults to material preset)",
                    ),
                    |ui| {
                        if drag_length_mm(
                            ui,
                            ("op_stepdown_ov", setup_idx, op_idx),
                            &mut ap_mm,
                            display_unit,
                            0.01,
                            500.0,
                            0.05,
                            INPUT_COL_WIDTH,
                        ) {
                            op.feed_overrides.stepdown_mm = Some(ap_mm);
                            *mutated_label = Some("Adjust Stepdown Override");
                        }
                        if preset_reset_controls(
                            ui,
                            op.feed_overrides.stepdown_mm.is_some(),
                            &preset_ap_str,
                        ) {
                            op.feed_overrides.stepdown_mm = None;
                            *mutated_label = Some("Reset Stepdown Override");
                        }
                    },
                );

                let mut ae_mm = eff2.stepover_mm;
                let preset_ae_str = display_unit.format_length(preset_baseline.stepover_mm);
                grid_row(
                    ui,
                    "Radial Stepover",
                    Some(
                        "Preset radial width of cut (ae) used for radial chip-thinning diagnostics",
                    ),
                    |ui| {
                        if drag_length_mm(
                            ui,
                            ("op_stepover_ov", setup_idx, op_idx),
                            &mut ae_mm,
                            display_unit,
                            0.01,
                            500.0,
                            0.05,
                            INPUT_COL_WIDTH,
                        ) {
                            op.feed_overrides.stepover_mm = Some(ae_mm);
                            *mutated_label = Some("Adjust Stepover");
                        }
                        if preset_reset_controls(
                            ui,
                            op.feed_overrides.stepover_mm.is_some(),
                            &preset_ae_str,
                        ) {
                            op.feed_overrides.stepover_mm = None;
                            *mutated_label = Some("Reset Stepover");
                        }
                    },
                );

                let mut cool = eff2.coolant;
                grid_row(
                    ui,
                    "Coolant",
                    Some("Post-processor coolant command (M8 flood, M7 mist, air blast, or off)"),
                    |ui| {
                        egui::ComboBox::from_id_salt(("op_cool_cb", setup_idx, op_idx))
                            .width(COMBO_COL_WIDTH)
                            .truncate()
                            .selected_text(cool.label())
                            .show_ui(ui, |ui| {
                                for c in CoolantMode::ALL {
                                    if ui.selectable_value(&mut cool, c, c.label()).changed() {
                                        op.feed_overrides.coolant = Some(cool);
                                        *mutated_label = Some("Change Operation Coolant");
                                    }
                                }
                            });
                        if preset_reset_controls(
                            ui,
                            op.feed_overrides.coolant.is_some(),
                            preset_baseline.coolant.label(),
                        ) {
                            op.feed_overrides.coolant = None;
                            *mutated_label = Some("Reset Operation Coolant");
                        }
                    },
                );
            });

            if let Some(rct) = compute_radial_chip_thinning(
                dia_mm,
                eff2.stepover_mm,
                cur_fz_mm,
                eff2.cutting_feed_mm_min,
            ) {
                ui.add_space(4.0);
                inline_banner(
                    ui,
                    BannerKind::Info,
                    format!(
                        "RCT ({:.0}% engagement): actual hex = {:.4} {} — RCT feed hint: {:.0} {}",
                        (eff2.stepover_mm / dia_mm) * 100.0,
                        display_unit.chipload_from_mm(rct.actual_hex_mm),
                        display_unit.chipload_suffix(),
                        display_unit.feed_from_mm_min(rct.compensated_feed_mm_min),
                        display_unit.feed_suffix(),
                    ),
                );
            }
        },
    );

    if let Some(report) = machinability_report {
        let proj_mat_name = project.effective_workpiece_material().name;
        if let Some(fix) = show_machinability_card(
            ui,
            MachinabilityCardCtx {
                report,
                material_name: &proj_mat_name,
                machine_name,
                setup_idx,
                op_idx,
                show_reach_heatmap,
                force_open: force_expand_machinability,
            },
        ) {
            *applied_fix = Some(fix);
        }
    }
}

struct FeedOverrideRowSpec {
    id_salt: (&'static str, usize, usize),
    label: &'static str,
    tooltip: &'static str,
    effective_mm_min: f64,
    preset_mm_min: f64,
    display_unit: DisplayUnit,
    edit_undo_label: &'static str,
    reset_undo_label: &'static str,
}

fn show_feed_override_row(
    ui: &mut egui::Ui,
    spec: FeedOverrideRowSpec,
    override_slot: &mut Option<f64>,
    mutated_label: &mut Option<&'static str>,
) {
    let u = spec.display_unit;
    let mut val_mm = spec.effective_mm_min;
    let preset_summary = format!(
        "{:.1} {}",
        u.feed_from_mm_min(spec.preset_mm_min),
        u.feed_suffix()
    );

    grid_row(ui, spec.label, Some(spec.tooltip), |ui| {
        if drag_feed_mm_min(
            ui,
            spec.id_salt,
            &mut val_mm,
            u,
            1.0,
            25_000.0,
            INPUT_COL_WIDTH + 16.0,
        ) {
            *override_slot = Some(val_mm);
            *mutated_label = Some(spec.edit_undo_label);
        }
        if preset_reset_controls(ui, override_slot.is_some(), &preset_summary) {
            *override_slot = None;
            *mutated_label = Some(spec.reset_undo_label);
        }
    });
}
