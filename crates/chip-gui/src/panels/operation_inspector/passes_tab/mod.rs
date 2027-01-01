pub mod deburr3d_card;
pub mod milling_2d;
pub mod surface_3d;
pub mod thread_mill;
pub mod undercut_cards;
pub mod vcarve;

use chip_cam::{
    ChamferSourceMode, FeedOptimizationConfig, MachinabilityFix, MachiningBoundaryMode, Operation,
    OperationKind, OperationMachinabilityReport, OperationRotaryMode, PocketStrategyKind,
    ResolvedRotaryConfig, RestMachiningConfig, RestMachiningMode, StrategyParams,
    compute_index_angle_for_normal,
};
use chip_math::{DVec3, DisplayUnit, EvalContext, ParamLength};
use chip_tools::{CutterGeometry, WorkpieceMaterialProfile};

pub use self::vcarve::{ClearingPresetOption, ClearingToolCandidate};

use super::machinability_card::{
    PassesMachinabilityBannerAction, show_passes_machinability_banner,
};
use crate::{
    panels::ViewportPickMode,
    widgets::{
        BannerKind, CutEngagementDiagramData, InspectorForm, inline_banner, inspector_grid,
        section_card, show_cut_engagement_diagram,
    },
};

/// Shared per-operation UI state threaded into strategy section cards.
pub(super) struct PassItemCtx<'a> {
    pub setup_idx: usize,
    pub op_idx: usize,
    pub op_id: &'a str,
    pub eval_ctx: &'a EvalContext,
    pub mutated_label: &'a mut Option<&'static str>,
}

impl<'a> PassItemCtx<'a> {
    #[inline]
    pub(super) const fn ids(&self) -> (usize, usize) {
        (self.setup_idx, self.op_idx)
    }

    #[inline]
    pub(super) const fn op_id(&self) -> &'a str {
        self.op_id
    }

    pub(super) fn grid(
        &mut self,
        ui: &mut egui::Ui,
        id_tag: &'static str,
        f: impl FnOnce(&mut InspectorForm<'_>),
    ) {
        let id = (id_tag, self.setup_idx, self.op_idx);
        inspector_grid(ui, id, |ui| {
            let mut form = InspectorForm::new(ui, id, self.eval_ctx);
            f(&mut form);
            if let Some(lbl) = form.take_undo_label() {
                *self.mutated_label = Some(lbl);
            }
        });
    }

    pub(super) fn card_grid(
        &mut self,
        ui: &mut egui::Ui,
        id_tag: &'static str,
        title: &str,
        f: impl FnOnce(&mut InspectorForm<'_>),
    ) {
        let card_id = (id_tag, self.setup_idx, self.op_idx, self.op_id);
        section_card(ui, card_id, title, true, |ui| {
            self.grid(ui, id_tag, f);
        });
    }

    pub(super) fn collapsible_card_grid(
        &mut self,
        ui: &mut egui::Ui,
        id_tag: &'static str,
        title: &str,
        default_open: bool,
        f: impl FnOnce(&mut InspectorForm<'_>),
    ) {
        let card_id = (id_tag, self.setup_idx, self.op_idx, self.op_id);
        section_card(ui, card_id, title, default_open, |ui| {
            self.grid(ui, id_tag, f);
        });
    }
}

pub struct PassesTabCtx<'a> {
    pub op: &'a mut Operation,
    pub has_3d_model: bool,
    pub preceding_ops: &'a [(String, String)],
    pub clearing_tool_candidates: &'a [ClearingToolCandidate],
    pub proj_mat: &'a WorkpieceMaterialProfile,
    pub active_machine_max_rpm: Option<f64>,
    pub assigned_tool_geom: Option<&'a CutterGeometry>,
    pub tool_feed_preview: Option<(f64, f64)>,
    pub primary_hole_diameter_mm: Option<f64>,
    pub resolved_thread_depth_mm: Option<f64>,
    pub machinability_report: Option<&'a OperationMachinabilityReport>,
    pub sim_engine: chip_sim::SimEngineKind,
    pub display_unit: DisplayUnit,
    pub setup_idx: usize,
    pub op_idx: usize,
    pub eval_ctx: &'a EvalContext,
    pub resolved_rotary: Option<ResolvedRotaryConfig>,
    pub selected_face_normal_wcs: Option<DVec3>,
    pub auto_rotate_indexed_op: &'a mut bool,
    pub pick_mode: &'a mut ViewportPickMode,
    pub applied_fix: &'a mut Option<MachinabilityFix>,
    pub switch_to_tool_tab: &'a mut bool,
    pub mutated_label: &'a mut Option<&'static str>,
}

/// Per-operation visibility flags for the shared `Depth Passes & Stock to Leave` card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DepthStockCardVisibility {
    pub show_card: bool,
    pub show_multiple_depths: bool,
    pub show_radial_stock: bool,
    pub show_axial_stock: bool,
}

/// Computes which controls in the shared `Depth Passes & Stock to Leave` card apply to `op`.
///
/// Hides controls ignored by a strategy kernel (e.g., `Multiple Depths` on `Parallel3D`,
/// `Scallop3D`, `Pencil3D`, `Waterline3D` (which owns `Maximum Stepdown` / `Even Stepdowns` inside
/// its Z-Level card), `ThreadMill`, and `Adaptive3D` which owns `Rough Stepdown` / `Fine Step-Up`;
/// `Radial Stock` on `ThreadMill` and pure stock-box `Facing`), while keeping active
/// `Stock to Leave` fields visible on `SlotUndercut` and `Dovetail`.
pub fn depth_stock_card_visibility(op: &Operation) -> DepthStockCardVisibility {
    if matches!(op.kind, OperationKind::Deburr3D | OperationKind::Undercut3D) {
        return DepthStockCardVisibility {
            show_card: false,
            show_multiple_depths: false,
            show_radial_stock: false,
            show_axial_stock: false,
        };
    }

    let show_multiple_depths = !matches!(
        op.kind,
        OperationKind::Parallel3D
            | OperationKind::Scallop3D
            | OperationKind::Pencil3D
            | OperationKind::Waterline3D
            | OperationKind::ThreadMill
            | OperationKind::Adaptive3D
            | OperationKind::SlotUndercut
            | OperationKind::Dovetail
    );

    let show_radial_stock = match op.kind {
        OperationKind::ThreadMill => false,
        OperationKind::Facing => {
            !op.selections.is_empty()
                || op
                    .machining_boundary()
                    .is_some_and(|b| b.boundary_mode == MachiningBoundaryMode::SelectedRegions)
        }
        _ => true,
    };

    DepthStockCardVisibility {
        show_card: true,
        show_multiple_depths,
        show_radial_stock,
        show_axial_stock: true,
    }
}

pub fn show_passes_tab(ui: &mut egui::Ui, ctx: PassesTabCtx<'_>) {
    let PassesTabCtx {
        op,
        has_3d_model,
        preceding_ops,
        clearing_tool_candidates,
        proj_mat,
        active_machine_max_rpm,
        assigned_tool_geom,
        tool_feed_preview,
        primary_hole_diameter_mm,
        resolved_thread_depth_mm,
        machinability_report,
        sim_engine,
        display_unit,
        setup_idx,
        op_idx,
        eval_ctx,
        resolved_rotary,
        selected_face_normal_wcs,
        auto_rotate_indexed_op,
        pick_mode,
        applied_fix,
        switch_to_tool_tab,
        mutated_label,
    } = ctx;

    if let Some(report) = machinability_report {
        match show_passes_machinability_banner(ui, report, setup_idx, op_idx) {
            PassesMachinabilityBannerAction::None => {}
            PassesMachinabilityBannerAction::ApplyFix(fix) => *applied_fix = Some(fix),
            PassesMachinabilityBannerAction::InspectToolTab => *switch_to_tool_tab = true,
        }
    }

    // Procedural Diagram 2: Cut Engagement & Stepdown / Stepover / Cusp / Chamfer schematic.
    let tool_diameter_mm = assigned_tool_geom.map(CutterGeometry::cutting_diameter_mm);
    let ball_radius_mm = assigned_tool_geom.and_then(|g| match *g {
        CutterGeometry::BallEndmill { diameter_mm, .. } => Some(0.5 * diameter_mm),
        CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm, ..
        } => Some(0.5 * tip_diameter_mm),
        CutterGeometry::BullNoseEndmill {
            corner_radius_mm, ..
        } => Some(corner_radius_mm),
        _ => None,
    });
    let diag_data = build_cut_engagement_diagram_data(
        op,
        tool_diameter_mm.unwrap_or(6.0),
        ball_radius_mm,
        assigned_tool_geom,
        display_unit,
    );
    let _ = show_cut_engagement_diagram(ui, &diag_data);

    let op_id_owned = op.id.clone();
    let has_explicit_selections = !op.selections.is_empty();
    let radial_stock_mm = op.passes.stock_to_leave_radial.value_mm;
    let depth_vis = depth_stock_card_visibility(op);

    // 1. Strategy-Specific Primary Card FIRST (above Depth Passes & Stock to Leave).
    let _ = op.strategy_mut();
    if let Some(strategy) = op.strategy.as_mut() {
        let item = PassItemCtx {
            setup_idx,
            op_idx,
            op_id: &op_id_owned,
            eval_ctx,
            mutated_label,
        };
        match strategy {
            StrategyParams::Facing(p) => milling_2d::show_facing_params(ui, p, item),
            StrategyParams::Contour2D(p) => milling_2d::show_contour2d_strategy_card(
                ui,
                p,
                tool_feed_preview,
                display_unit,
                item,
            ),
            StrategyParams::Pocket2D(p) => milling_2d::show_pocket2d_params(
                ui,
                milling_2d::PocketParamsUiCtx {
                    p,
                    tool_feed_preview,
                    display_unit,
                    item,
                },
            ),
            StrategyParams::DrillBore(p) => milling_2d::show_drill_bore_params(
                ui,
                milling_2d::DrillBoreUiCtx {
                    p,
                    tool_diameter_mm,
                    radial_stock_mm,
                    primary_hole_diameter_mm,
                    item,
                },
            ),
            StrategyParams::ChamferTrace(p) => milling_2d::show_chamfer_trace_params(ui, p, item),
            StrategyParams::VCarve(p) => vcarve::show_vcarve_params(
                ui,
                vcarve::VCarveParamsUiCtx {
                    p,
                    clearing_tool_candidates,
                    proj_mat,
                    active_machine_max_rpm,
                    item,
                },
            ),
            StrategyParams::Waterline3D(p) => surface_3d::show_waterline3d_params(
                ui,
                surface_3d::Waterline3DParamsUiCtx {
                    p,
                    max_stepdown: &mut op.passes.max_stepdown,
                    even_stepdowns: &mut op.passes.even_stepdowns,
                    item,
                },
            ),
            StrategyParams::Adaptive3D(p) => surface_3d::show_adaptive3d_params(ui, p, item),
            StrategyParams::Parallel3D(p) => surface_3d::show_parallel3d_params(ui, p, item),
            StrategyParams::Scallop3D(p) => surface_3d::show_scallop3d_params(ui, p, item),
            StrategyParams::Pencil3D(p) => surface_3d::show_pencil3d_params(ui, p, item),
            StrategyParams::Deburr3D(p) => deburr3d_card::show_deburr3d_params(
                ui,
                deburr3d_card::Deburr3DParamsUiCtx {
                    p,
                    assigned_tool_geom,
                    has_explicit_selections,
                    display_unit,
                    item,
                },
            ),
            StrategyParams::Rotary2Linear(p) => surface_3d::show_rotary2linear_params(ui, p, item),
            StrategyParams::Rotary4AxisSim(p) => {
                surface_3d::show_rotary4axis_sim_params(ui, p, item);
            }
            StrategyParams::ThreadMill(p) => thread_mill::show_thread_mill_params(
                ui,
                thread_mill::ThreadMillParamsUiCtx {
                    p,
                    assigned_tool_geom,
                    tool_feed_preview,
                    resolved_thread_depth_mm,
                    display_unit,
                    item,
                },
            ),
            StrategyParams::SlotUndercut(p) => undercut_cards::show_slot_undercut_params(
                ui,
                undercut_cards::SlotUndercutUiCtx {
                    p,
                    assigned_tool_geom,
                    resolved_depth_mm: resolved_thread_depth_mm,
                    sim_engine,
                    display_unit,
                    item,
                },
            ),
            StrategyParams::Dovetail(p) => undercut_cards::show_dovetail_params(
                ui,
                undercut_cards::DovetailUiCtx {
                    p,
                    assigned_tool_geom,
                    resolved_depth_mm: resolved_thread_depth_mm,
                    sim_engine,
                    display_unit,
                    item,
                },
            ),
            StrategyParams::Undercut3D(p) => undercut_cards::show_undercut3d_params(
                ui,
                undercut_cards::Undercut3DUiCtx {
                    p,
                    assigned_tool_geom,
                    sim_engine,
                    display_unit,
                    item,
                },
            ),
        }
    }

    let mut item = PassItemCtx {
        setup_idx,
        op_idx,
        op_id: &op_id_owned,
        eval_ctx,
        mutated_label,
    };

    // 2. Depth Passes & Stock to Leave (immediately below strategy primary card).
    if depth_vis.show_card {
        let card_title = if depth_vis.show_multiple_depths {
            "Depth Passes & Stock to Leave"
        } else {
            "Stock to Leave"
        };
        item.card_grid(ui, "passes_depth_card", card_title, |f| {
            if depth_vis.show_multiple_depths {
                f.set_tip("Split total axial cut depth into stepped Z levels");
                f.check(
                    "Multiple Depths",
                    &mut op.passes.multiple_depths,
                    "Enable Z Stepdowns",
                    "Toggle Multiple Depths",
                );
                if op.passes.multiple_depths {
                    f.set_tip("Maximum axial depth of cut (ap) per Z level");
                    f.len(
                        "Maximum Stepdown",
                        &mut op.passes.max_stepdown,
                        "Edit Max Stepdown",
                    );
                    f.set_tip(
                        "Divide total cut depth into equal Z stepdowns up to Maximum Stepdown",
                    );
                    f.check(
                        "Even Stepdowns",
                        &mut op.passes.even_stepdowns,
                        "Equalize Z Levels",
                        "Toggle Even Stepdowns",
                    );
                }
            }
            if depth_vis.show_radial_stock {
                let (rad_label, rad_tip) = if op.kind == OperationKind::Facing {
                    (
                        "Island Radial Stock",
                        "Radial clearance left around raised islands or bosses when facing selected regions",
                    )
                } else {
                    (
                        "Radial Stock",
                        "Radial stock allowance left on vertical walls for a finishing pass",
                    )
                };
                f.set_tip(rad_tip);
                f.len(
                    rad_label,
                    &mut op.passes.stock_to_leave_radial,
                    "Edit Radial Stock to Leave",
                );
            }
            if depth_vis.show_axial_stock {
                f.set_tip("Axial stock allowance left on horizontal floors for a finishing pass");
                f.len(
                    "Axial Stock",
                    &mut op.passes.stock_to_leave_axial,
                    "Edit Axial Stock to Leave",
                );
            }
            if has_3d_model
                && matches!(
                    op.kind,
                    OperationKind::Facing
                        | OperationKind::Contour2D
                        | OperationKind::Pocket2D
                        | OperationKind::DrillBore
                        | OperationKind::ChamferTrace
                )
            {
                f.set_tip(
                    "Trim 2.5D toolpaths around overhanging 3D model geometry (including shank & holder clearance) and skip occluded holes",
                );
                f.check(
                    "Avoid Overhangs",
                    &mut op.passes.avoid_model_overhangs,
                    "Avoid Model Overhangs",
                    "Toggle Avoid Model Overhangs",
                );
            }
        });
    }

    // 3. Secondary / Advanced Cards (Below the Fold — default-collapsed unless active/configured).
    if let Some(StrategyParams::Contour2D(p)) = op.strategy.as_mut() {
        milling_2d::show_contour2d_holding_tabs_card(ui, p, &mut item, pick_mode);
    }

    if matches!(
        op.kind,
        OperationKind::Pocket2D
            | OperationKind::Contour2D
            | OperationKind::Adaptive3D
            | OperationKind::Parallel3D
            | OperationKind::Scallop3D
    ) {
        let is_3d_rest = op.kind.is_3d_surface();
        let rest_title = if is_3d_rest {
            "3D Rest Machining"
        } else {
            "2.5D Rest Machining"
        };
        show_rest_machining_card(
            ui,
            rest_title,
            is_3d_rest,
            &mut op.passes.rest_machining,
            preceding_ops,
            &mut item,
        );
    }

    if let Some(rot) = resolved_rotary
        && !op.kind.is_rotary_native()
    {
        show_operation_rotary_card(
            ui,
            &mut op.rotary,
            op.kind,
            rot,
            selected_face_normal_wcs,
            auto_rotate_indexed_op,
            &mut item,
        );
    }

    if !matches!(
        op.kind,
        OperationKind::DrillBore | OperationKind::ThreadMill
    ) {
        show_feed_optimization_card(ui, &mut op.passes.feed_optimization, &mut item);
    }
}

fn build_cut_engagement_diagram_data(
    op: &Operation,
    tool_diameter_mm: f64,
    ball_radius_mm: Option<f64>,
    assigned_tool_geom: Option<&CutterGeometry>,
    display_unit: DisplayUnit,
) -> CutEngagementDiagramData {
    let mut stepdown_ap_mm = op
        .feed_overrides
        .stepdown_mm
        .unwrap_or(op.passes.max_stepdown.value_mm)
        .max(0.05);
    let mut stepover_ae_mm = op
        .feed_overrides
        .stepover_mm
        .unwrap_or(tool_diameter_mm * 0.4)
        .max(0.05);
    let mut finish_stepdown_mm = None;
    let mut finish_passes = 0u32;
    let mut chamfer_width_mm = None;
    let cutter_included_angle_deg = assigned_tool_geom.and_then(|g| match *g {
        CutterGeometry::ChamferMill {
            included_angle_deg, ..
        } => Some(included_angle_deg),
        _ => None,
    });
    let mut chamfer_angle_deg = cutter_included_angle_deg.map(|inc| 0.5 * inc);
    let mut cusp_height_mm = None;

    match op.resolved_strategy() {
        StrategyParams::Facing(p) => {
            stepover_ae_mm = p.stepover.value_mm.max(0.05);
            if let Some(fin) = &p.finishing_stepdown
                && fin.value_mm.is_finite()
                && fin.value_mm > 1e-4
            {
                finish_stepdown_mm = Some(fin.value_mm);
                finish_passes = 1;
            }
        }
        StrategyParams::Pocket2D(p) => match &p.strategy {
            PocketStrategyKind::Adaptive(adp) => {
                stepover_ae_mm = adp.optimal_load.value_mm.max(0.05);
            }
            _ => {
                stepover_ae_mm = p.stepover.value_mm.max(0.05);
            }
        },
        StrategyParams::Contour2D(p) => {
            if p.finish_passes > 0 {
                finish_passes = p.finish_passes;
            }
            if p.roughing_passes > 1 {
                stepover_ae_mm = p.roughing_stepover.value_mm.max(0.05);
            } else if p.finish_passes > 0 {
                stepover_ae_mm = p.finish_stepover.value_mm.max(0.05);
            }
        }
        StrategyParams::ChamferTrace(p) => {
            if let ChamferSourceMode::SharpEdge { width } = p.chamfer_source {
                chamfer_width_mm = Some(width.value_mm.max(0.05));
            } else {
                chamfer_width_mm = Some(0.5);
            }
            chamfer_angle_deg = chamfer_angle_deg.or(Some(45.0));
        }
        StrategyParams::Deburr3D(p) => {
            chamfer_width_mm = Some(p.chamfer_width.value_mm.max(0.05));
            chamfer_angle_deg = chamfer_angle_deg.or(Some(45.0));
        }
        StrategyParams::Adaptive3D(p) => {
            stepdown_ap_mm = p.max_roughing_stepdown.value_mm.max(0.05);
            stepover_ae_mm = p.adaptive.optimal_load.value_mm.max(0.05);
        }
        StrategyParams::Parallel3D(p) => {
            stepover_ae_mm = p.stepover.value_mm.max(0.05);
            if p.use_cusp_height {
                cusp_height_mm = Some(p.cusp_height.value_mm.max(0.001));
            }
        }
        StrategyParams::Scallop3D(p) => {
            stepover_ae_mm = p.max_stepover.value_mm.max(0.05);
            cusp_height_mm = Some(p.cusp_height.value_mm.max(0.001));
        }
        StrategyParams::Waterline3D(p) => {
            if p.adaptive_stepdown {
                cusp_height_mm = Some(p.max_cusp_height.value_mm.max(0.001));
            }
        }
        StrategyParams::Rotary2Linear(p) => {
            stepover_ae_mm = p.stepover.value_mm.max(0.05);
            if p.use_cusp_height {
                cusp_height_mm = Some(p.cusp_height.value_mm.max(0.001));
            }
        }
        StrategyParams::Rotary4AxisSim(p) => {
            stepover_ae_mm = p.stepover.value_mm.max(0.05);
            if p.use_cusp_height {
                cusp_height_mm = Some(p.cusp_height.value_mm.max(0.001));
            }
        }
        _ => {}
    }

    CutEngagementDiagramData {
        op_kind: op.kind,
        tool_diameter_mm,
        ball_radius_mm,
        stepdown_ap_mm,
        stepover_ae_mm,
        stock_axial_mm: op.passes.stock_to_leave_axial.value_mm.max(0.0),
        stock_radial_mm: op.passes.stock_to_leave_radial.value_mm.max(0.0),
        finish_stepdown_mm,
        finish_passes,
        chamfer_width_mm,
        chamfer_angle_deg,
        cutter_included_angle_deg,
        cusp_height_mm,
        display_unit,
    }
}

fn show_operation_rotary_card(
    ui: &mut egui::Ui,
    rotary_mode: &mut OperationRotaryMode,
    op_kind: OperationKind,
    rot: ResolvedRotaryConfig,
    selected_face_normal_wcs: Option<DVec3>,
    auto_rotate_indexed_op: &mut bool,
    item: &mut PassItemCtx<'_>,
) {
    let (setup_idx, op_idx) = item.ids();
    let eval_ctx = item.eval_ctx;
    let supports_wrap = matches!(
        op_kind,
        OperationKind::Contour2D
            | OperationKind::Pocket2D
            | OperationKind::ChamferTrace
            | OperationKind::VCarve
            | OperationKind::DrillBore
    );

    let is_rotary_active = !matches!(rotary_mode, OperationRotaryMode::None);
    section_card(
        ui,
        ("passes_rotary_card", setup_idx, op_idx, item.op_id()),
        "4th-Axis Indexing / Wrapping",
        is_rotary_active,
        |ui| {
            let cur_mode = match rotary_mode {
                OperationRotaryMode::None => 0_u8,
                OperationRotaryMode::Indexed3Plus1 { .. } => 1_u8,
                OperationRotaryMode::WrapCylinder { .. } => 2_u8,
            };
            let mut sel_mode = cur_mode;

            item.grid(ui, "passes_rotary_grid", |f| {
                f.set_tip("Position the rotary chuck at a fixed 3+1 index angle or wrap a 2D sketch onto a cylinder");
                if let Some(undo) = f.row("Rotary Mode", |ui| {
                    let mut changed = None;
                    if ui.selectable_value(&mut sel_mode, 0, "None").clicked() && cur_mode != 0 {
                        *rotary_mode = OperationRotaryMode::None;
                        changed = Some("Set Operation Rotary Mode: None");
                    }
                    if ui
                        .selectable_value(&mut sel_mode, 1, "Indexed 3+1")
                        .on_hover_text(
                            "Index rotary axis at safe clearance radius, then mill along +Z",
                        )
                        .clicked()
                        && cur_mode != 1
                    {
                        *rotary_mode = OperationRotaryMode::Indexed3Plus1 { angle_deg: 0.0 };
                        changed = Some("Set Operation Rotary Mode: Indexed 3+1");
                    }
                    if supports_wrap
                        && ui
                            .selectable_value(&mut sel_mode, 2, "Wrap 2D")
                            .on_hover_text(
                                "Wrap flat 2D XY sketch toolpaths onto a cylinder (Z+X+A / Z+Y+B)",
                            )
                            .clicked()
                        && cur_mode != 2
                    {
                        let mut m = OperationRotaryMode::WrapCylinder {
                            wrap_radius: ParamLength {
                                expr: Some("rotary_radius".to_string()),
                                value_mm: rot.stock_outer_radius_mm.max(1.0),
                            },
                            axial_offset: ParamLength::from_mm(0.0),
                            angle_offset_deg: 0.0,
                        };
                        m.reevaluate(eval_ctx);
                        *rotary_mode = m;
                        changed = Some("Set Operation Rotary Mode: Wrap 2D on Cylinder");
                    }
                    changed
                }) {
                    f.mark_changed(undo);
                }

                match rotary_mode {
                    OperationRotaryMode::None => {}
                    OperationRotaryMode::Indexed3Plus1 { angle_deg } => {
                        let axis_lbl = format!("{}-Axis Index", rot.axis_letter);
                        f.set_tip("Target rotary index angle rotated at safe clearance radius before cutting")
                            .angle_deg(
                                &axis_lbl,
                                angle_deg,
                                -360.0,
                                360.0,
                                1.0,
                                "Edit Indexed 3+1 Angle",
                            );
                        f.set_tip(
                            "Automatically rotate the 3D model, raw setup stock, chuck jaws, Z-height planes, and cutting boundary preview in the viewport to match this Indexed 3+1 angle",
                        )
                        .row("Viewport Sync", |ui| {
                            ui.checkbox(
                                auto_rotate_indexed_op,
                                "Auto-rotate view to index angle",
                            )
                            .on_hover_text(
                                "Rotate displayed workpiece, raw stock, and preview to this 3+1 index angle (persisted in Settings → Viewport & Navigation)",
                            );
                        });
                        if f.set_tip("Snap rotary index angle to standard 90° cardinal faces")
                            .row("Quick Index", |ui| {
                                let mut picked = false;
                                for quick in [0.0_f64, 90.0, 180.0, 270.0] {
                                    let active = (*angle_deg - quick).abs() < 0.05;
                                    if ui
                                        .selectable_label(active, format!("{quick:.0}°"))
                                        .on_hover_text(format!(
                                            "Index rotary axis to {quick:.0} degrees"
                                        ))
                                        .clicked()
                                    {
                                        *angle_deg = quick;
                                        picked = true;
                                    }
                                }
                                picked
                            })
                        {
                            f.mark_changed("Set Cardinal 3+1 Index Angle");
                        }
                        let face_angle = selected_face_normal_wcs
                            .and_then(|n| compute_index_angle_for_normal(n, &rot));
                        if f.set_tip("Automatically compute the index angle that aims the selected 3D planar face straight up at the +Z spindle")
                            .row("3D Face Align", |ui| {
                                let label = if let Some(a) = face_angle {
                                    format!("Align to Face ({a:.1}°)")
                                } else {
                                    "Align to Selected 3D Face".to_string()
                                };
                                let btn = ui
                                    .add_enabled(face_angle.is_some(), egui::Button::new(label))
                                    .on_disabled_hover_text(
                                        "Click any planar 3D face in the viewport first to align the 4th axis to its normal.",
                                    );
                                if btn.clicked()
                                    && let Some(a) = face_angle
                                {
                                    *angle_deg = a;
                                    true
                                } else {
                                    false
                                }
                            })
                        {
                            f.mark_changed("Align 3+1 Index to Selected 3D Face");
                        }
                    }
                    OperationRotaryMode::WrapCylinder {
                        wrap_radius,
                        axial_offset,
                        angle_offset_deg,
                    } => {
                        f.set_tip("Target cylinder outer radius onto which the 2D sketch (Z=0) is wrapped")
                            .len("Wrap Radius", wrap_radius, "Edit Cylinder Wrap Radius");
                        f.set_tip("Axial shift along the rotary axis applied to the wrapped 2D sketch")
                            .len("Axial Offset", axial_offset, "Edit Cylinder Axial Offset");
                        f.set_tip("Starting angular orientation around the cylinder")
                            .angle_deg(
                                "Angle Offset",
                                angle_offset_deg,
                                -360.0,
                                360.0,
                                1.0,
                                "Edit Cylinder Angle Offset",
                            );
                    }
                }
            });
        },
    );
}

fn show_feed_optimization_card(
    ui: &mut egui::Ui,
    feed_opt: &mut FeedOptimizationConfig,
    item: &mut PassItemCtx<'_>,
) {
    let (setup_idx, op_idx) = item.ids();
    let eval_ctx = item.eval_ctx;
    section_card(
        ui,
        ("passes_feed_opt_card", setup_idx, op_idx, item.op_id()),
        "Feed Optimization",
        feed_opt.enabled,
        |ui| {
            item.grid(ui, "passes_feed_opt_grid", |f| {
                let was_enabled = feed_opt.enabled;
                f.set_tip(
                    "Modulate cutting feedrates around sharp corners, concave internal arcs, and light-engagement passes without altering rapids or plunges",
                );
                f.check(
                    "Feed Optimization",
                    &mut feed_opt.enabled,
                    "Enable Engagement-Aware Feed",
                    "Toggle Feed Optimization",
                );
                if feed_opt.enabled && !was_enabled {
                    feed_opt.reevaluate(eval_ctx);
                }

                if feed_opt.enabled {
                    f.set_tip(
                        "Split segments approaching sharp linear corners to decelerate smoothly into the apex and recover after exit",
                    );
                    f.check(
                        "Corner Slowdown",
                        &mut feed_opt.corner_slowdown,
                        "Lookahead Deceleration",
                        "Toggle Corner Slowdown",
                    );

                    if feed_opt.corner_slowdown || feed_opt.internal_arc_scaling {
                        let mut min_pct = (feed_opt.min_feed_fraction.clamp(0.15, 1.0)) * 100.0;
                        if f.set_tip(
                            "Minimum allowed feedrate percentage in tight corners and concave arcs (prevents tool rubbing and melting)",
                        )
                        .row("Min Feed %", |ui| {
                            ui.add(
                                egui::DragValue::new(&mut min_pct)
                                    .range(15.0..=100.0)
                                    .speed(1.0)
                                    .fixed_decimals(0)
                                    .suffix("%"),
                            )
                            .on_hover_text(
                                "Minimum feedrate floor as a percentage of nominal cutting feed (15%–100%)",
                            )
                            .changed()
                        }) {
                            feed_opt.min_feed_fraction = (min_pct / 100.0).clamp(0.15, 1.0);
                            f.mark_changed("Edit Min Feed Fraction");
                        }
                    }

                    if feed_opt.corner_slowdown {
                        f.set_tip(
                            "Minimum linear direction deflection angle triggering corner lookahead slowdown",
                        )
                        .angle_deg(
                            "Corner Threshold",
                            &mut feed_opt.corner_angle_threshold_deg,
                            5.0,
                            120.0,
                            1.0,
                            "Edit Corner Angle Threshold",
                        );
                        f.set_tip(
                            "Lookahead deceleration and exit recovery ramp distance around sharp corners (supports formulas like tool_d * 0.5)",
                        )
                        .len(
                            "Slowdown Distance",
                            &mut feed_opt.slowdown_distance,
                            "Edit Corner Slowdown Distance",
                        );
                    }

                    f.set_tip(
                        "Scale centerline feedrate by (R_arc - R_tool) / R_arc on concave internal arcs so cutting-edge chipload stays constant",
                    )
                    .check(
                        "Internal Arcs",
                        &mut feed_opt.internal_arc_scaling,
                        "Perimeter-to-Center Scaling",
                        "Toggle Internal Arc Scaling",
                    );

                    f.set_tip(
                        "Boost straight/low-curvature light-engagement passes to maintain constant chipload while still throttling inside corners and arcs",
                    )
                    .check(
                        "Chip-Thinning Boost",
                        &mut feed_opt.chip_thinning_boost,
                        "Boost Straight Passes",
                        "Toggle Chip-Thinning Boost",
                    );
                    if feed_opt.chip_thinning_boost {
                        f.set_tip(
                            "Upper cap on chip-thinning feedrate multiplier relative to nominal cutting feed (1.0x–2.5x)",
                        )
                        .drag(
                            "Max Multiplier",
                            &mut feed_opt.max_thinning_multiplier,
                            1.0..=2.5,
                            0.05,
                            "x",
                            "Edit Max Chip-Thinning Multiplier",
                        );
                    }
                }
            });
        },
    );
}

fn show_rest_machining_card(
    ui: &mut egui::Ui,
    title: &str,
    is_3d: bool,
    rest: &mut RestMachiningConfig,
    preceding_ops: &[(String, String)],
    item: &mut PassItemCtx<'_>,
) {
    let (setup_idx, op_idx) = item.ids();
    let eval_ctx = item.eval_ctx;
    let is_rest_active = !matches!(rest.mode, RestMachiningMode::Disabled);
    section_card(
        ui,
        ("passes_rest_card", setup_idx, op_idx, item.op_id()),
        title,
        is_rest_active,
        |ui| {
            let cur_mode = match &rest.mode {
                RestMachiningMode::Disabled => 0_u8,
                RestMachiningMode::FromPreviousTool { .. } => 1_u8,
                RestMachiningMode::FromPrecedingOperations { .. } => 2_u8,
            };
            let mut sel_mode = cur_mode;

            item.grid(ui, "passes_rest_mode_grid", |f| {
                if let Some(undo) = f
                    .set_tip("Machine only uncut corners/regions left behind by larger cutters or earlier operations")
                    .row("Rest Mode", |ui| {
                        let mut changed = None;
                        if ui
                            .selectable_value(&mut sel_mode, 0, "Off")
                            .on_hover_text("Disable rest machining and clear the entire selected region")
                            .clicked()
                            && cur_mode != 0
                        {
                            rest.mode = RestMachiningMode::Disabled;
                            changed = Some("Disable Rest Machining");
                        }
                        if ui
                            .selectable_value(&mut sel_mode, 1, "Prev Tool")
                            .on_hover_text("Compute uncut corners analytically from a larger reference cutter diameter")
                            .clicked()
                            && cur_mode != 1
                        {
                            rest.mode = RestMachiningMode::FromPreviousTool {
                                prev_tool_diameter: ParamLength {
                                    expr: Some("tool_d * 2.0".to_string()),
                                    value_mm: 12.0,
                                },
                                prev_stock_to_leave: ParamLength::from_mm(0.0),
                            };
                            rest.reevaluate(eval_ctx);
                            changed = Some("Set Rest Mode: Previous Tool");
                        }
                        let preceding_tip = if is_3d {
                            "Subtract 3D swept toolpath footprints and carried-over stock from earlier operations in this Setup"
                        } else {
                            "Subtract exact 2D swept footprints of earlier operations in this Setup"
                        };
                        if ui
                            .selectable_value(&mut sel_mode, 2, "Preceding")
                            .on_hover_text(preceding_tip)
                            .clicked()
                            && cur_mode != 2
                        {
                            rest.mode = RestMachiningMode::FromPrecedingOperations {
                                source_op_ids: Vec::new(),
                            };
                            changed = Some("Set Rest Mode: Preceding Operations");
                        }
                        changed
                    })
                {
                    f.mark_changed(undo);
                }

                if let RestMachiningMode::FromPreviousTool {
                    prev_tool_diameter,
                    prev_stock_to_leave,
                } = &mut rest.mode
                {
                    f.set_tip("Reference diameter of the larger roughing cutter used earlier");
                    f.len("Prev. Tool Ø", prev_tool_diameter, "Edit Rest Previous Tool Diameter");
                    f.set_tip("Radial stock allowance left on walls by the previous roughing tool");
                    f.len("Prev. Radial Stock", prev_stock_to_leave, "Edit Rest Previous Stock to Leave");
                }

                if !rest.is_disabled() {
                    f.set_tip("Extra overlap into already-cleared stock so rest passes blend without cusps");
                    f.len("Blend Overlap", &mut rest.rest_overlap, "Edit Rest Overlap");
                    f.set_tip("Ignore uncut slivers thinner than this threshold to avoid air cutting");
                    f.len("Min Thickness", &mut rest.min_rest_thickness, "Edit Minimum Rest Thickness");
                }
            });

            if let RestMachiningMode::FromPrecedingOperations { source_op_ids } = &mut rest.mode {
                ui.add_space(4.0);
                if preceding_ops.is_empty() {
                    inline_banner(
                        ui,
                        BannerKind::Warn,
                        "No enabled operations precede this operation in the Setup.",
                    );
                } else {
                    let mut all_preceding = source_op_ids.is_empty();
                    if ui
                        .checkbox(&mut all_preceding, "All Enabled Preceding Operations")
                        .on_hover_text("Automatically subtract material removed by every enabled operation earlier in this Setup")
                        .changed()
                    {
                        if all_preceding {
                            source_op_ids.clear();
                        } else if let Some((first_id, _)) = preceding_ops.first() {
                            source_op_ids.push(first_id.clone());
                        }
                        *item.mutated_label = Some("Toggle All Preceding Rest Ops");
                    }
                    if !all_preceding {
                        for (uid, uname) in preceding_ops {
                            let mut checked = source_op_ids.iter().any(|x| x == uid);
                            if ui
                                .checkbox(&mut checked, uname)
                                .on_hover_text(format!("Include '{uname}' in the preceding stock subtraction for rest machining"))
                                .changed()
                            {
                                if checked {
                                    source_op_ids.push(uid.clone());
                                } else {
                                    source_op_ids.retain(|x| x != uid);
                                }
                                *item.mutated_label = Some("Update Rest Source Operations");
                            }
                        }
                    }
                }
            }
        },
    );
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn depth_stock_card_visibility_hides_ignored_controls_per_operation_kind() {
        // 1. Parallel3D, Scallop3D, Pencil3D, Waterline3D, Adaptive3D hide Multiple Depths (no dead/duplicate stepdown!)
        for kind in [
            OperationKind::Parallel3D,
            OperationKind::Scallop3D,
            OperationKind::Pencil3D,
            OperationKind::Waterline3D,
            OperationKind::Adaptive3D,
        ] {
            let op = Operation::new("op", "test", kind);
            let vis = depth_stock_card_visibility(&op);
            assert!(vis.show_card, "{kind:?} should show Stock to Leave card");
            assert!(
                !vis.show_multiple_depths,
                "{kind:?} must hide Multiple Depths / Max Stepdown"
            );
            assert!(vis.show_radial_stock);
            assert!(vis.show_axial_stock);
        }

        // 2. ThreadMill hides both Multiple Depths AND Radial Stock (controlled by Pitch Dia Offset)
        let tm = Operation::new("op_tm", "Thread", OperationKind::ThreadMill);
        let tm_vis = depth_stock_card_visibility(&tm);
        assert!(tm_vis.show_card);
        assert!(!tm_vis.show_multiple_depths);
        assert!(!tm_vis.show_radial_stock);
        assert!(tm_vis.show_axial_stock);

        // 3. SlotUndercut and Dovetail transparently expose Stock to Leave (no silent hidden values!)
        for kind in [OperationKind::SlotUndercut, OperationKind::Dovetail] {
            let op = Operation::new("op_u", "Undercut", kind);
            let vis = depth_stock_card_visibility(&op);
            assert!(vis.show_card, "{kind:?} must expose Stock to Leave");
            assert!(!vis.show_multiple_depths);
            assert!(vis.show_radial_stock);
            assert!(vis.show_axial_stock);
        }

        // 4. Facing hides Radial Stock in StockBox mode, shows it in SelectedRegions mode
        let mut face = Operation::new("op_f", "Face", OperationKind::Facing);
        let f_stock_vis = depth_stock_card_visibility(&face);
        assert!(f_stock_vis.show_card);
        assert!(f_stock_vis.show_multiple_depths);
        assert!(!f_stock_vis.show_radial_stock);
        assert!(f_stock_vis.show_axial_stock);

        face.machining_boundary_mut().unwrap().boundary_mode =
            MachiningBoundaryMode::SelectedRegions;
        let f_sel_vis = depth_stock_card_visibility(&face);
        assert!(f_sel_vis.show_radial_stock);

        // 5. Deburr3D & Undercut3D own their dedicated cards
        for kind in [OperationKind::Deburr3D, OperationKind::Undercut3D] {
            let op = Operation::new("op_d", "Dedicated", kind);
            assert!(!depth_stock_card_visibility(&op).show_card);
        }

        // 6. Core 2.5D & rotary strategies still expose Multiple Depths + Stock to Leave
        for kind in [
            OperationKind::Pocket2D,
            OperationKind::Contour2D,
            OperationKind::Rotary2Linear,
            OperationKind::Rotary4AxisSim,
        ] {
            let op = Operation::new("op_c", "Core", kind);
            let vis = depth_stock_card_visibility(&op);
            assert!(
                vis.show_card
                    && vis.show_multiple_depths
                    && vis.show_radial_stock
                    && vis.show_axial_stock
            );
        }
    }

    #[test]
    fn waterline3d_passes_tab_hides_multiple_depths_and_toggles_even_stepdowns() {
        fn collect_texts(shapes: &[egui::epaint::ClippedShape], out: &mut Vec<String>) {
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

        let render = |op: &mut Operation| -> String {
            let ctx = egui::Context::default();
            let eval_ctx = EvalContext::new(DisplayUnit::Millimeter);
            let mat = chip_tools::builtin_workpiece_materials()[0].clone();
            let mut auto_rot = false;
            let mut pick_mode = ViewportPickMode::InspectEntity;
            let mut applied_fix = None;
            let mut switch_to_tool = false;
            let mut mutated = None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(420.0, 1400.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        show_passes_tab(
                            ui,
                            PassesTabCtx {
                                op,
                                has_3d_model: true,
                                preceding_ops: &[],
                                clearing_tool_candidates: &[],
                                proj_mat: &mat,
                                active_machine_max_rpm: None,
                                assigned_tool_geom: None,
                                tool_feed_preview: None,
                                primary_hole_diameter_mm: None,
                                resolved_thread_depth_mm: None,
                                machinability_report: None,
                                sim_engine: chip_sim::SimEngineKind::TriDexel,
                                display_unit: DisplayUnit::Millimeter,
                                setup_idx: 0,
                                op_idx: 0,
                                eval_ctx: &eval_ctx,
                                resolved_rotary: None,
                                selected_face_normal_wcs: None,
                                auto_rotate_indexed_op: &mut auto_rot,
                                pick_mode: &mut pick_mode,
                                applied_fix: &mut applied_fix,
                                switch_to_tool_tab: &mut switch_to_tool,
                                mutated_label: &mut mutated,
                            },
                        );
                    });
                },
            );
            out.textures_delta.clear();
            let mut texts = Vec::new();
            collect_texts(&out.shapes, &mut texts);
            texts.join("\n")
        };

        let mut wl = Operation::new("op_wl", "Waterline", OperationKind::Waterline3D);
        // 1. Default adaptive_stepdown = true: shows Maximum Stepdown + Min Stepdown + Max Cusp Height, hides Multiple Depths & Even Stepdowns
        if let StrategyParams::Waterline3D(p) = wl.strategy_mut() {
            p.adaptive_stepdown = true;
        }
        let adaptive_texts = render(&mut wl);
        assert!(adaptive_texts.contains("Stock to Leave"));
        assert!(!adaptive_texts.contains("Multiple Depths"));
        assert!(adaptive_texts.contains("Maximum Stepdown"));
        assert!(adaptive_texts.contains("Adaptive Stepdown"));
        assert!(adaptive_texts.contains("Min Stepdown"));
        assert!(adaptive_texts.contains("Max Cusp Height"));
        assert!(!adaptive_texts.contains("Even Stepdowns"));

        // 2. Fixed stepdown (adaptive_stepdown = false): shows Maximum Stepdown + Even Stepdowns ("Equalize Z Levels"), hides Min Stepdown & Max Cusp Height
        if let StrategyParams::Waterline3D(p) = wl.strategy_mut() {
            p.adaptive_stepdown = false;
        }
        let fixed_texts = render(&mut wl);
        assert!(!fixed_texts.contains("Multiple Depths"));
        assert!(fixed_texts.contains("Maximum Stepdown"));
        assert!(fixed_texts.contains("Adaptive Stepdown"));
        assert!(fixed_texts.contains("Even Stepdowns"));
        assert!(fixed_texts.contains("Equalize Z Levels"));
        assert!(!fixed_texts.contains("Min Stepdown"));
        assert!(!fixed_texts.contains("Max Cusp Height"));
    }
}
