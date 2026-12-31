pub mod avoid_card;
mod cutting_area_cards;
pub mod geometry_tab;
pub mod heights_tab;
pub mod linking_tab;
pub mod machinability_card;
pub mod passes_tab;
pub mod tool_tab;
pub mod toolpath_inspector_card;
#[cfg(test)]
mod toolpath_inspector_tests;

use chip_cad::CadDocument;
use chip_cam::{
    BoundaryPreviewOverlay, ExtractedSelectionSummary, MachinabilityFix, OperationStatus,
    ResolvedHeights, ResolvedSetup, SharedAvoidRegion, SurfaceMesh3D, ToolOperationClass,
    cutter_supports_operation,
};
use chip_machines::MachineDefinition;
use chip_math::{DVec3, EvalContext};
use chip_project::{CommandOutcome, ProjectCommand, ProjectSession};
use chip_tools::{
    AUTO_MATERIAL_PRESET_ID, PresetMatchQuality, Tool, ToolLibrary, evaluate_preset_match,
    match_best_preset_with_quality,
};

use self::avoid_card::{AvoidCardAction, AvoidCardSetupView};
use crate::{
    panels::{
        GeometryPickTarget, OperationTab, ViewportPickMode, browser::default_pick_mode_for_op,
    },
    theme::ThemeTokens,
    widgets::{
        BannerKind, IconKind, OpSummaryStripAction, OpSummaryStripData, callout_banner,
        empty_inspector_notice, inline_banner, inline_icon, inspector_scroll_area,
        inspector_tab_bar, show_op_summary_strip, static_card,
    },
};

/// Side-effect actions emitted by [`show_operation_inspector`] back to the host shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationInspectorAction {
    /// User clicked `+ New Sketch` inside the empty-state `2D Sketch Layers & Quick Select` card.
    CreateSketch,
    /// User clicked the read-only `Project Material: <name>` pill in `[Tool]` to inspect/edit
    /// the project-level workpiece material.
    OpenProjectMaterial,
}

/// Context passed to [`show_operation_inspector`].
pub struct OperationInspectorCtx<'a> {
    pub doc_session: &'a mut ProjectSession,
    pub setup_idx: usize,
    pub op_idx: usize,
    pub global_tools: &'a ToolLibrary,
    pub active_machine: Option<&'a MachineDefinition>,
    pub cad_doc: Option<&'a CadDocument>,
    pub resolved_setup: Option<&'a ResolvedSetup>,
    pub surface_mesh: Option<&'a SurfaceMesh3D>,
    pub boundary_preview: Option<&'a BoundaryPreviewOverlay>,
    pub selected_face_normal_wcs: Option<DVec3>,
    pub extracted: Option<Result<&'a ExtractedSelectionSummary, &'a str>>,
    pub tab: &'a mut OperationTab,
    pub pick_mode: &'a mut ViewportPickMode,
    pub pick_target: &'a mut GeometryPickTarget,
    pub editing_shared_avoid_id: &'a mut Option<String>,
    pub lock_chipload: &'a mut bool,
    pub show_z_planes: &'a mut bool,
    pub show_reach_heatmap: &'a mut bool,
    pub force_expand_machinability: bool,
    pub auto_rotate_indexed_op: &'a mut bool,
    pub open_tool_manager: &'a mut bool,
    pub sim_engine: chip_sim::SimEngineKind,
}

/// Renders the standardized 5-tab **Operation Inspector** (`[Tool]`, `[Geometry]`, `[Heights]`, `[Passes]`, `[Linking]`).
pub fn show_operation_inspector(
    ui: &mut egui::Ui,
    ctx: OperationInspectorCtx<'_>,
) -> Option<OperationInspectorAction> {
    show_operation_inspector_with_machinability(ui, ctx, None)
}

/// Renders the standardized 5-tab **Operation Inspector**, reusing `cached_machinability` when
/// supplied so steady-state frames avoid redundant B-Rep extraction and physics recomputation.
pub fn show_operation_inspector_with_machinability(
    ui: &mut egui::Ui,
    ctx: OperationInspectorCtx<'_>,
    cached_machinability: Option<&chip_cam::OperationMachinabilityReport>,
) -> Option<OperationInspectorAction> {
    show_operation_inspector_with_reports(ui, ctx, cached_machinability, None)
}

/// Renders the standardized 5-tab **Operation Inspector** along with optional cached machinability
/// and Tool B2 [`chip_cam::ToolpathInspectionReport`] (queried via `ProjectQuery::InspectToolpath`).
pub fn show_operation_inspector_with_reports(
    ui: &mut egui::Ui,
    ctx: OperationInspectorCtx<'_>,
    cached_machinability: Option<&chip_cam::OperationMachinabilityReport>,
    toolpath_inspection: Option<&Result<chip_cam::ToolpathInspectionReport, String>>,
) -> Option<OperationInspectorAction> {
    let OperationInspectorCtx {
        doc_session,
        setup_idx,
        op_idx,
        global_tools,
        active_machine,
        cad_doc,
        resolved_setup,
        surface_mesh,
        boundary_preview,
        selected_face_normal_wcs,
        extracted,
        tab,
        pick_mode,
        pick_target,
        editing_shared_avoid_id,
        lock_chipload,
        show_z_planes,
        show_reach_heatmap,
        force_expand_machinability,
        auto_rotate_indexed_op,
        open_tool_manager,
        sim_engine,
    } = ctx;

    if setup_idx >= doc_session.doc().setups.len()
        || op_idx >= doc_session.doc().setups[setup_idx].operations.len()
    {
        empty_inspector_notice(ui, "No Operation selected.");
        return None;
    }

    let project = doc_session.doc();
    let display_unit = project.display_units;
    // Draft only the single active Operation (and shared avoid regions only on the Geometry tab)
    // so idle 60 FPS frames perform zero `ProjectDocument` clones and never bypass `ProjectSession`!
    let pre_op = project.setups[setup_idx].operations[op_idx].clone();
    let mut op_draft = pre_op.clone();
    let mut shared_avoid_draft: Vec<SharedAvoidRegion> = if *tab == OperationTab::Geometry {
        project.avoid_regions.clone()
    } else {
        Vec::new()
    };
    let name_edit_id = ui.make_persistent_id(("op_name_edit", setup_idx, op_idx, &pre_op.id));
    let name_draft_id = ui.make_persistent_id(("op_name_draft", setup_idx, op_idx, &pre_op.id));
    let cmd_err_id = ui.make_persistent_id(("op_cmd_err", setup_idx, op_idx, &pre_op.id));
    let name_had_focus = ui.ctx().memory(|m| m.has_focus(name_edit_id));
    let mut name_draft = if name_had_focus {
        ui.ctx()
            .data_mut(|d| d.get_temp::<String>(name_draft_id))
            .unwrap_or_else(|| pre_op.name.clone())
    } else {
        pre_op.name.clone()
    };
    let mut cmd_err = ui.ctx().data_mut(|d| d.get_temp::<String>(cmd_err_id));

    let mut mutated_label: Option<&'static str> = None;
    let mut shared_mutated_label: Option<(&'static str, String)> = None;
    let mut deferred_avoid_action: Option<AvoidCardAction> = None;
    let mut applied_machinability_fix: Option<MachinabilityFix> = None;
    let mut pending_assign_tool: Option<Tool> = None;
    let mut switch_to_tool_tab = false;
    let mut create_sketch_requested = false;
    let mut open_project_material_requested = false;
    let mut materialize_derived_preset_requested = false;

    let op_kind = op_draft.kind;
    let op_is_adaptive = op_draft.is_adaptive_2d();
    let tok = ThemeTokens::from_ui(ui);

    // Resolve heights, tool telemetry, rotary radii, and machinability before the pinned header
    // card so the Operation Summary & Health Strip stays live across all five tabs.
    let mut eval_ctx = resolved_setup
        .map(|rs| rs.eval_context(display_unit))
        .unwrap_or_else(|| EvalContext::new(display_unit));

    let active_tool_ref = op_draft
        .tool_id
        .as_ref()
        .and_then(|tid| project.tool(tid).or_else(|| global_tools.tool(tid)));
    if let Some(tool) = active_tool_ref {
        tool.populate_eval_context(&mut eval_ctx);
    }

    let (inf_top, inf_bot) = match extracted {
        Some(Ok(sum)) => {
            eval_ctx.set_var("feature_top_z", sum.inferred_top_z_wcs);
            eval_ctx.set_var("feature_bottom_z", sum.inferred_bottom_z_wcs);
            if let Some(hd) = sum.primary_hole_diameter_mm {
                eval_ctx.set_var("hole_d", hd);
            }
            (sum.inferred_top_z_wcs, sum.inferred_bottom_z_wcs)
        }
        _ => {
            let st = resolved_setup.map_or(16.0, |rs| rs.stock.aabb_wcs().max.z);
            let mt = resolved_setup.map_or(15.0, |rs| rs.model_aabb_wcs.max.z);
            (st, mt)
        }
    };

    let mut evaluated_heights_for_rotary = op_draft.heights.clone();
    evaluated_heights_for_rotary.reevaluate(&eval_ctx);
    let resolved_heights = resolved_setup.and_then(|rs| {
        ResolvedHeights::resolve(
            &evaluated_heights_for_rotary,
            &rs.model_aabb_wcs,
            &rs.stock.aabb_wcs(),
            rs.clearance_z_wcs,
            rs.retract_z_wcs,
            inf_top,
            inf_bot,
        )
        .ok()
    });
    let summary_rotary_radii = if op_kind.is_rotary_native()
        && let Some(rot) = resolved_setup.and_then(|rs| rs.rotary)
        && let Some(rh) = &resolved_heights
    {
        Some(rot.resolve_radial_bounds(
            evaluated_heights_for_rotary.top.reference,
            evaluated_heights_for_rotary.top.offset.value_mm,
            rh.top_z_wcs,
            rh.bottom_z_wcs,
        ))
    } else {
        None
    };

    let proj_mat_summary = project.effective_workpiece_material();
    let active_machine_max_rpm = active_machine.map(|m| m.spindle.max_rpm);
    let (summary_rpm, summary_feed) = active_tool_ref
        .map(|t| {
            let eff = op_draft.effective_cutting_params_with_material(
                t,
                &proj_mat_summary,
                active_machine_max_rpm,
            );
            (Some(eff.spindle_rpm), Some(eff.cutting_feed_mm_min))
        })
        .unwrap_or((None, None));

    let owned_machinability_report = if cached_machinability.is_none()
        && (matches!(*tab, OperationTab::Tool | OperationTab::Passes) || active_tool_ref.is_some())
    {
        machinability_card::evaluate_operation_machinability(
            project,
            setup_idx,
            op_idx,
            global_tools,
            active_machine,
            resolved_setup,
            cad_doc,
        )
    } else {
        None
    };
    let summary_machinability = cached_machinability.or(owned_machinability_report.as_ref());
    let machinability_report = if matches!(*tab, OperationTab::Tool | OperationTab::Passes) {
        summary_machinability
    } else {
        None
    };

    let summary_force_mach_id =
        ui.make_persistent_id(("op_summary_force_mach", setup_idx, op_idx, &pre_op.id));
    let mut force_expand_machinability_effective = force_expand_machinability
        || ui
            .ctx()
            .data_mut(|d| d.remove_temp::<bool>(summary_force_mach_id))
            .unwrap_or(false);

    static_card(ui, None, |ui| {
        ui.horizontal(|ui| {
            inline_icon(
                ui,
                IconKind::for_operation(op_kind, op_is_adaptive),
                tok.accent,
                15.0,
            );
            ui.strong(op_kind.label());
            let resp = ui
                .add(
                    egui::TextEdit::singleline(&mut name_draft)
                        .id(name_edit_id)
                        .desired_width(ui.available_width().max(80.0)),
                )
                .on_hover_text(
                    "Operation display name shown in the CAM Browser and posted G-code comments",
                );
            if resp.changed() {
                cmd_err = None;
            }
            let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));
            let enter_pressed = ui.input(|i| i.key_pressed(egui::Key::Enter));
            if resp.lost_focus() && esc_pressed {
                name_draft = pre_op.name.clone();
            } else if (resp.lost_focus() || (resp.has_focus() && enter_pressed))
                && name_draft != pre_op.name
            {
                op_draft.name = name_draft.clone();
                mutated_label = Some("Rename Operation");
            }
        });
        if let Some(err_msg) = &cmd_err {
            ui.add_space(4.0);
            inline_banner(ui, BannerKind::Error, err_msg);
        }
        ui.add_space(4.0);
        let summary_action = show_op_summary_strip(
            ui,
            &OpSummaryStripData {
                op: &op_draft,
                active_tool: active_tool_ref,
                effective_rpm: summary_rpm,
                effective_feed_mm_min: summary_feed,
                resolved_heights: resolved_heights.as_ref(),
                rotary_radii: summary_rotary_radii,
                machinability_severity: summary_machinability.map(|r| r.severity),
                display_unit,
            },
        );
        match summary_action {
            OpSummaryStripAction::None => {}
            OpSummaryStripAction::JumpToTool => {
                *tab = OperationTab::Tool;
                *pick_mode = ViewportPickMode::InspectEntity;
                *pick_target = GeometryPickTarget::CuttingArea;
                *editing_shared_avoid_id = None;
            }
            OpSummaryStripAction::JumpToGeometry => {
                *tab = OperationTab::Geometry;
                *pick_mode = default_pick_mode_for_op(setup_idx, op_idx, op_kind, *tab);
            }
            OpSummaryStripAction::JumpToToolMachinability => {
                *tab = OperationTab::Tool;
                *pick_mode = ViewportPickMode::InspectEntity;
                *pick_target = GeometryPickTarget::CuttingArea;
                *editing_shared_avoid_id = None;
                force_expand_machinability_effective = true;
                ui.ctx()
                    .data_mut(|d| d.insert_temp(summary_force_mach_id, true));
            }
        }
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(2.0);
        if inspector_tab_bar(
            ui,
            tab,
            &[
                (OperationTab::Tool, "Tool"),
                (OperationTab::Geometry, "Geometry"),
                (OperationTab::Heights, "Heights"),
                (OperationTab::Passes, "Passes"),
                (OperationTab::Linking, "Linking"),
            ],
        ) {
            if *tab == OperationTab::Geometry {
                *pick_mode = default_pick_mode_for_op(setup_idx, op_idx, op_kind, *tab);
            } else {
                *pick_mode = ViewportPickMode::InspectEntity;
                *pick_target = GeometryPickTarget::CuttingArea;
                *editing_shared_avoid_id = None;
            }
        }
    });

    if let OperationStatus::NeedsRepick { message } = op_draft.runtime_status.clone() {
        callout_banner(
            ui,
            BannerKind::Warn,
            Some("CAD Feature Needs Re-Pick"),
            |ui| {
                ui.label(&message);
                ui.add_space(4.0);
                if ui
                .button("Clear Orphaned & Re-Pick in 3D")
                .on_hover_text(
                    "Clears orphaned selections and activates 3D picking while preserving tool, speeds/feeds, heights, passes, and tabs.",
                )
                .clicked()
            {
                op_draft.selections.clear();
                *tab = OperationTab::Geometry;
                *pick_mode = default_pick_mode_for_op(
                    setup_idx,
                    op_idx,
                    op_kind,
                    OperationTab::Geometry,
                );
                mutated_label = Some("Clear Orphaned Feature for Re-Pick");
            }
            },
        );
        ui.add_space(5.0);
    }

    let machine_name = active_machine
        .map(|m| m.name.as_str())
        .unwrap_or("Generic 3/4-Axis CNC Mill");
    let primary_hole_diameter_mm = extracted
        .and_then(|res| res.ok())
        .and_then(|sum| sum.primary_hole_diameter_mm);

    inspector_scroll_area(
        ui,
        ("operation_inspector_scroll", setup_idx, op_idx, *tab as u8),
        |ui| {
            match *tab {
                OperationTab::Tool => tool_tab::show_tool_tab(
                    ui,
                    tool_tab::ToolTabCtx {
                        project,
                        op: &mut op_draft,
                        setup_idx,
                        op_idx,
                        global_tools,
                        active_machine,
                        display_unit,
                        lock_chipload,
                        open_tool_manager,
                        open_project_material: &mut open_project_material_requested,
                        materialize_derived_preset: &mut materialize_derived_preset_requested,
                        pending_assign_tool: &mut pending_assign_tool,
                        machinability_report,
                        machine_name,
                        show_reach_heatmap,
                        force_expand_machinability: force_expand_machinability_effective,
                        applied_fix: &mut applied_machinability_fix,
                        mutated_label: &mut mutated_label,
                    },
                ),
                OperationTab::Geometry => {
                    let active_tool = op_draft
                        .tool_id
                        .as_ref()
                        .and_then(|tid| project.tool(tid).or_else(|| global_tools.tool(tid)))
                        .cloned();
                    let avoid_setup_view = AvoidCardSetupView::from_project(project, setup_idx);
                    geometry_tab::show_geometry_tab(
                        ui,
                        geometry_tab::GeometryTabCtx {
                            op: &mut op_draft,
                            shared_avoid_regions: &mut shared_avoid_draft,
                            avoid_setup_view: &avoid_setup_view,
                            sketches: &project.sketches,
                            setup_idx,
                            op_idx,
                            display_unit,
                            eval_ctx: &eval_ctx,
                            cad_doc,
                            resolved_setup,
                            active_tool: active_tool.as_ref(),
                            surface_mesh,
                            resolved_heights: resolved_heights.as_ref(),
                            boundary_preview,
                            extracted,
                            pick_mode,
                            pick_target,
                            editing_shared_avoid_id,
                            mutated_label: &mut mutated_label,
                            shared_mutated_label: &mut shared_mutated_label,
                            deferred_avoid_action: &mut deferred_avoid_action,
                            create_sketch_requested: &mut create_sketch_requested,
                        },
                    );
                }
                OperationTab::Heights => heights_tab::show_heights_tab(
                    ui,
                    heights_tab::HeightsTabCtx {
                        op: &mut op_draft,
                        setup_idx,
                        op_idx,
                        display_unit,
                        eval_ctx: &eval_ctx,
                        resolved_setup,
                        inf_top,
                        inf_bot,
                        show_z_planes,
                        mutated_label: &mut mutated_label,
                    },
                ),
                OperationTab::Passes => {
                    let preceding_ops: Vec<(String, String)> = project.setups[setup_idx].operations
                        [..op_idx]
                        .iter()
                        .filter(|o| !o.suppressed)
                        .map(|o| (o.id.clone(), o.name.clone()))
                        .collect();
                    let assigned_tool_geom = op_draft
                        .tool_id
                        .as_ref()
                        .and_then(|tid| project.tool(tid).or_else(|| global_tools.tool(tid)))
                        .map(|t| t.geometry.clone());
                    let proj_mat = project.effective_workpiece_material();
                    let active_machine_max_rpm = active_machine.map(|m| m.spindle.max_rpm);
                    let tool_feed_preview = op_draft
                        .tool_id
                        .as_ref()
                        .and_then(|tid| project.tool(tid).or_else(|| global_tools.tool(tid)))
                        .map(|t| {
                            let eff = op_draft.effective_cutting_params_with_material(
                                t,
                                &proj_mat,
                                active_machine_max_rpm,
                            );
                            (t.geometry.cutting_diameter_mm(), eff.cutting_feed_mm_min)
                        });
                    let resolved_thread_depth_mm = resolved_heights
                        .as_ref()
                        .map(|rh| {
                            let axial_stock = op_draft.passes.stock_to_leave_axial.value_mm;
                            rh.top_z_wcs - (rh.bottom_z_wcs + axial_stock)
                        })
                        .or_else(|| {
                            extracted.and_then(|res| {
                                res.ok().map(|sum| {
                                    let axial_stock = op_draft.passes.stock_to_leave_axial.value_mm;
                                    sum.inferred_top_z_wcs
                                        - (sum.inferred_bottom_z_wcs + axial_stock)
                                })
                            })
                        });
                    let preferred_ids = active_machine
                        .map(MachineDefinition::preferred_tool_ids)
                        .unwrap_or_default();
                    let mut clearing_tool_candidates: Vec<passes_tab::ClearingToolCandidate> =
                        Vec::new();
                    let ordered_clearing_sources = project
                        .tools
                        .iter()
                        .chain(
                            global_tools
                                .tools
                                .iter()
                                .filter(|t| preferred_ids.contains(&t.id)),
                        )
                        .chain(
                            global_tools
                                .tools
                                .iter()
                                .filter(|t| !preferred_ids.contains(&t.id)),
                        );
                    for t in ordered_clearing_sources {
                        if cutter_supports_operation(
                            &t.geometry,
                            ToolOperationClass::VCarveFlatClearance,
                        ) && !clearing_tool_candidates.iter().any(|cand| cand.id == t.id)
                        {
                            let presets = t
                                .presets
                                .iter()
                                .map(|p| passes_tab::ClearingPresetOption {
                                    id: p.id.clone(),
                                    name: p.name.clone(),
                                    material: p.material.clone(),
                                    quality: evaluate_preset_match(p, &proj_mat),
                                })
                                .collect();
                            let best_preset_id = match match_best_preset_with_quality(t, &proj_mat)
                            {
                                Some(res)
                                    if matches!(
                                        res.quality,
                                        PresetMatchQuality::Exact
                                            | PresetMatchQuality::FamilyFallback
                                    ) =>
                                {
                                    res.preset.id.clone()
                                }
                                _ => AUTO_MATERIAL_PRESET_ID.to_string(),
                            };
                            clearing_tool_candidates.push(passes_tab::ClearingToolCandidate {
                                id: t.id.clone(),
                                label: format!(
                                    "T{} - {} (D {:.2} mm)",
                                    t.tool_number,
                                    t.name,
                                    t.geometry.cutting_diameter_mm()
                                ),
                                tool: t.clone(),
                                presets,
                                best_preset_id,
                            });
                        }
                    }
                    passes_tab::show_passes_tab(
                        ui,
                        passes_tab::PassesTabCtx {
                            op: &mut op_draft,
                            has_3d_model: cad_doc.is_some_and(CadDocument::has_3d_geometry),
                            preceding_ops: &preceding_ops,
                            clearing_tool_candidates: &clearing_tool_candidates,
                            proj_mat: &proj_mat,
                            active_machine_max_rpm,
                            assigned_tool_geom: assigned_tool_geom.as_ref(),
                            tool_feed_preview,
                            primary_hole_diameter_mm,
                            resolved_thread_depth_mm,
                            machinability_report,
                            sim_engine,
                            display_unit,
                            setup_idx,
                            op_idx,
                            eval_ctx: &eval_ctx,
                            resolved_rotary: resolved_setup.and_then(|rs| rs.rotary),
                            selected_face_normal_wcs,
                            auto_rotate_indexed_op,
                            pick_mode,
                            applied_fix: &mut applied_machinability_fix,
                            switch_to_tool_tab: &mut switch_to_tool_tab,
                            mutated_label: &mut mutated_label,
                        },
                    );
                }
                OperationTab::Linking => linking_tab::show_linking_tab(
                    ui,
                    &mut op_draft,
                    setup_idx,
                    op_idx,
                    &eval_ctx,
                    &mut mutated_label,
                ),
            }

            // Tool B2: Operation Toolpath Geometry & Clearance Inspector (`ProjectQuery::InspectToolpath`)
            // Default-collapsed on all tabs (progressive disclosure below the fold).
            toolpath_inspector_card::show_toolpath_inspector_card_for_op(
                ui,
                setup_idx,
                op_idx,
                &pre_op.id,
                toolpath_inspection,
                display_unit,
                false,
            );

            if force_expand_machinability_effective
                && matches!(*tab, OperationTab::Tool | OperationTab::Passes)
            {
                let (anchor, _) =
                    ui.allocate_exact_size(egui::vec2(1.0, 2.0), egui::Sense::hover());
                ui.scroll_to_rect_animation(
                    anchor,
                    Some(egui::Align::BOTTOM),
                    egui::style::ScrollAnimation::none(),
                );
            }
        },
    );

    if switch_to_tool_tab {
        *tab = OperationTab::Tool;
    }

    if let Some(tool) = pending_assign_tool {
        match doc_session.execute(ProjectCommand::AssignOperationTool {
            setup_idx,
            op_idx,
            tool,
            preset_id: None,
            clear_feed_overrides: true,
        }) {
            Ok(_) => cmd_err = None,
            Err(err) => {
                cmd_err = Some(err.to_string());
                ui.ctx().request_repaint();
            }
        }
    } else if materialize_derived_preset_requested {
        let tool_fallback = doc_session.doc().setups[setup_idx].operations[op_idx]
            .tool_id
            .as_ref()
            .filter(|tid| doc_session.doc().tool(tid).is_none())
            .and_then(|tid| global_tools.tool(tid))
            .cloned();
        let max_spindle_rpm = active_machine.map(|m| m.spindle.max_rpm);
        match doc_session.execute(ProjectCommand::MaterializeOperationDerivedPreset {
            setup_idx,
            op_idx,
            tool_fallback,
            max_spindle_rpm,
        }) {
            Ok(_) => cmd_err = None,
            Err(err) => {
                cmd_err = Some(err.to_string());
                ui.ctx().request_repaint();
            }
        }
    } else if let Some(fix) = applied_machinability_fix {
        match doc_session.execute(ProjectCommand::ApplyMachinabilityFix {
            setup_idx,
            op_idx,
            fix,
        }) {
            Ok(_) => cmd_err = None,
            Err(err) => {
                cmd_err = Some(err.to_string());
                ui.ctx().request_repaint();
            }
        }
    } else if let Some(action) = mutated_label {
        let embed_tools: Vec<Tool> = op_draft
            .clearing_tool_id()
            .filter(|ctid| doc_session.doc().tool(ctid).is_none())
            .and_then(|ctid| global_tools.tool(ctid))
            .cloned()
            .into_iter()
            .collect();
        match doc_session.execute(ProjectCommand::UpdateOperationConfig {
            setup_idx,
            op_idx,
            operation: Box::new(op_draft),
            undo_label: Some(action.to_string()),
            embed_tools,
        }) {
            Ok(_) => {
                cmd_err = None;
                name_draft = doc_session.doc().setups[setup_idx].operations[op_idx]
                    .name
                    .clone();
            }
            Err(err) => {
                name_draft = doc_session.doc().setups[setup_idx].operations[op_idx]
                    .name
                    .clone();
                cmd_err = Some(err.to_string());
                ui.ctx().request_repaint();
            }
        }
    } else if let Some((_action, shared_id)) = shared_mutated_label
        && let Some(draft_sr) = shared_avoid_draft.iter().find(|r| r.id == shared_id)
        && let Some(prev_sr) = doc_session.doc().avoid_region(&shared_id)
    {
        match doc_session.execute(ProjectCommand::UpdateSharedKeepOut {
            region_id: shared_id,
            name: (draft_sr.name != prev_sr.name).then(|| draft_sr.name.clone()),
            selections: (draft_sr.selections != prev_sr.selections)
                .then(|| draft_sr.selections.clone()),
            fixture_ids: (draft_sr.fixture_ids != prev_sr.fixture_ids)
                .then(|| draft_sr.fixture_ids.clone()),
            radial_clearance: (draft_sr.radial_clearance != prev_sr.radial_clearance)
                .then(|| draft_sr.radial_clearance.clone()),
            axial_clearance: (draft_sr.axial_clearance != prev_sr.axial_clearance)
                .then(|| draft_sr.axial_clearance.clone()),
            suppressed: (draft_sr.suppressed != prev_sr.suppressed).then_some(draft_sr.suppressed),
        }) {
            Ok(_) => cmd_err = None,
            Err(err) => {
                cmd_err = Some(err.to_string());
                ui.ctx().request_repaint();
            }
        }
    }

    if let Some(avoid_act) = deferred_avoid_action {
        match avoid_act {
            AvoidCardAction::PromoteLocalToShared { name } => {
                let req_name = (!name.trim().is_empty()).then_some(name);
                match doc_session.execute(ProjectCommand::PromoteLocalKeepOutToShared {
                    setup_idx,
                    op_idx,
                    name: req_name,
                }) {
                    Ok(_) => cmd_err = None,
                    Err(err) => {
                        cmd_err = Some(err.to_string());
                        ui.ctx().request_repaint();
                    }
                }
            }
            AvoidCardAction::CreateNewShared => {
                match doc_session.execute(ProjectCommand::AddSharedKeepOut {
                    id: None,
                    name: None,
                    selections: Vec::new(),
                    fixture_ids: Vec::new(),
                    radial_clearance: None,
                    axial_clearance: None,
                    suppressed: false,
                    insert_at: None,
                    link_to_op: Some((setup_idx, op_idx)),
                }) {
                    Ok(CommandOutcome::SharedKeepOutAdded { region_id, .. }) => {
                        cmd_err = None;
                        *editing_shared_avoid_id = Some(region_id);
                        *pick_target = GeometryPickTarget::AvoidKeepOut;
                        if *pick_mode == ViewportPickMode::InspectEntity {
                            *pick_mode = ViewportPickMode::OpPlanarFaces { setup_idx, op_idx };
                        }
                    }
                    Ok(_) => cmd_err = None,
                    Err(err) => {
                        cmd_err = Some(err.to_string());
                        ui.ctx().request_repaint();
                    }
                }
            }
            AvoidCardAction::ToggleLinkOnOp {
                target_op_idx,
                shared_id,
            } => {
                let currently_linked = doc_session
                    .doc()
                    .setups
                    .get(setup_idx)
                    .and_then(|s| s.operations.get(target_op_idx))
                    .is_some_and(|op| op.avoid.shared_region_ids.contains(&shared_id));
                match doc_session.execute(ProjectCommand::SetOperationKeepOutLink {
                    setup_idx,
                    op_idx: target_op_idx,
                    region_id: shared_id.clone(),
                    linked: !currently_linked,
                }) {
                    Ok(_) => {
                        cmd_err = None;
                        if target_op_idx == op_idx
                            && editing_shared_avoid_id.as_deref() == Some(shared_id.as_str())
                            && !doc_session.doc().setups[setup_idx].operations[op_idx]
                                .avoid
                                .shared_region_ids
                                .contains(&shared_id)
                        {
                            *editing_shared_avoid_id = None;
                        }
                    }
                    Err(err) => {
                        cmd_err = Some(err.to_string());
                        ui.ctx().request_repaint();
                    }
                }
            }
            AvoidCardAction::SetLinkForAllSetupOps { shared_id, link } => {
                match doc_session.execute(ProjectCommand::SetSetupKeepOutForAllOps {
                    setup_idx,
                    region_id: Some(shared_id.clone()),
                    linked: link,
                    avoid_all_fixtures: None,
                }) {
                    Ok(_) => {
                        cmd_err = None;
                        if !link && editing_shared_avoid_id.as_deref() == Some(shared_id.as_str()) {
                            *editing_shared_avoid_id = None;
                        }
                    }
                    Err(err) => {
                        cmd_err = Some(err.to_string());
                        ui.ctx().request_repaint();
                    }
                }
            }
            AvoidCardAction::DetachToLocal { shared_id } => {
                match doc_session.execute(ProjectCommand::DetachSharedKeepOutToLocal {
                    setup_idx,
                    op_idx,
                    region_id: shared_id.clone(),
                }) {
                    Ok(_) => {
                        cmd_err = None;
                        if editing_shared_avoid_id.as_deref() == Some(shared_id.as_str()) {
                            *editing_shared_avoid_id = None;
                        }
                    }
                    Err(err) => {
                        cmd_err = Some(err.to_string());
                        ui.ctx().request_repaint();
                    }
                }
            }
        }
    }

    ui.ctx().data_mut(|d| {
        d.insert_temp(name_draft_id, name_draft);
        if let Some(err) = cmd_err {
            d.insert_temp(cmd_err_id, err);
        } else {
            d.remove::<String>(cmd_err_id);
        }
    });

    if open_project_material_requested {
        Some(OperationInspectorAction::OpenProjectMaterial)
    } else if create_sketch_requested {
        Some(OperationInspectorAction::CreateSketch)
    } else {
        None
    }
}

#[cfg(test)]
mod op_config_command_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tool_tab_tests;
