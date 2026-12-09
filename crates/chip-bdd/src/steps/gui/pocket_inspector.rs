//! Headless `egui` Operation Inspector parity BDD steps (`behavior/gui/pocket_inspector_parity.feature`):
//! - Verifies `Waterline3D` Passes tab always exposes `Maximum Stepdown`, exposes `Even Stepdowns`
//!   only when `adaptive_stepdown == false`, and never hides them behind `Multiple Depths`.
//! - Verifies `Pocket2D` Linking tab exposes `Finish Wall Lead-In / Lead-Out & Seam` controls
//!   (`Tangent Lead-In`, `Lead-Out`, `Seam Overlap`) iff `finish_wall_pass == true`.

use chip_cam::{Operation, OperationKind, StrategyParams};
use chip_gui::panels::{
    ViewportPickMode,
    operation_inspector::{
        linking_tab::{LinkingTabVisibility, linking_tab_visibility, show_linking_tab},
        passes_tab::{
            DepthStockCardVisibility, PassesTabCtx, depth_stock_card_visibility, show_passes_tab,
        },
    },
};
use chip_math::{DisplayUnit, EvalContext, ParamLength};
use chip_sim::SimEngineKind;
use chip_tools::builtin_workpiece_materials;

use crate::{
    builders::gui_harness::{collect_texts, pump_ui_frame},
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

/// Captured programmatic visibility + rendered widget texts for the `Waterline3D` Passes tab
/// across adaptive and non-adaptive stepdown modes.
#[derive(Debug, Clone)]
pub struct WaterlinePassesInspectCapture {
    pub adaptive_vis: DepthStockCardVisibility,
    pub fixed_vis: DepthStockCardVisibility,
    pub adaptive_texts: Vec<String>,
    pub fixed_texts: Vec<String>,
}

/// Captured programmatic visibility + rendered widget texts for the `Pocket2D` Linking tab
/// with `finish_wall_pass` enabled and disabled.
#[derive(Debug, Clone)]
pub struct PocketLinkingInspectCapture {
    pub finish_on_vis: LinkingTabVisibility,
    pub finish_off_vis: LinkingTabVisibility,
    pub finish_on_texts: Vec<String>,
    pub finish_off_texts: Vec<String>,
}

/// Scenario state for `behavior/gui/pocket_inspector_parity.feature`.
#[derive(Debug, Default)]
pub struct PocketInspectorParityCapture {
    pub setup_idx: usize,
    pub waterline_op_idx: Option<usize>,
    pub pocket_op_idx: Option<usize>,
    pub frame_time: f64,
    pub waterline_passes: Option<WaterlinePassesInspectCapture>,
    pub pocket_linking: Option<PocketLinkingInspectCapture>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given(
        "the workspace has a 3D Waterline operation and a 2D Pocket operation",
        given_workspace_has_waterline_and_pocket_ops,
    );
    reg.when(
        "I inspect the 3D Waterline Passes tab across adaptive and non-adaptive modes",
        when_inspect_waterline_passes_tab,
    );
    reg.when(
        "I inspect the 2D Pocket Linking tab with wall finishing enabled and disabled",
        when_inspect_pocket_linking_tab,
    );
    reg.then(
        "the 3D Waterline Passes tab always shows Maximum Stepdown, shows Even Stepdowns only when non-adaptive, and never hides them behind a Multiple Depths toggle",
        then_waterline_passes_tab_parity_verified,
    );
    reg.then(
        "the 2D Pocket Linking tab shows Finish Wall Lead-In, Lead-Out, and Seam controls only when wall finishing is enabled",
        then_pocket_linking_tab_parity_verified,
    );
}

fn given_workspace_has_waterline_and_pocket_ops(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_workspace_has_waterline_and_pocket_ops")?;
    let wl_step = world.rng.f64_step("insp_wl_max_step_mm", 1.5, 3.5, 0.5);
    let pkt_lead_r = world.rng.f64_step("insp_pkt_lead_r_mm", 1.0, 2.5, 0.5);
    let pkt_seam = world.rng.f64_step("insp_pkt_seam_mm", 0.4, 1.0, 0.2);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;

    app.add_operation(OperationKind::Waterline3D);
    app.add_operation(OperationKind::Pocket2D);

    let setup_idx = 0usize;
    let setup = app
        .project_mut()
        .setups
        .get_mut(setup_idx)
        .ok_or_else(|| StepError::MissingState("workspace setup 0".to_string()))?;

    let wl_idx = setup
        .operations
        .iter()
        .rposition(|o| o.kind == OperationKind::Waterline3D)
        .ok_or_else(|| StepError::Execution("failed to locate added Waterline3D op".to_string()))?;
    let pkt_idx = setup
        .operations
        .iter()
        .rposition(|o| o.kind == OperationKind::Pocket2D)
        .ok_or_else(|| StepError::Execution("failed to locate added Pocket2D op".to_string()))?;

    setup.operations[wl_idx].passes.max_stepdown = ParamLength::from_mm(wl_step);
    setup.operations[pkt_idx].linking.lead_in.enabled = true;
    setup.operations[pkt_idx].linking.lead_in.horizontal_radius = ParamLength::from_mm(pkt_lead_r);
    setup.operations[pkt_idx].linking.seam_overlap = ParamLength::from_mm(pkt_seam);

    world.gui_state.pocket_inspector = PocketInspectorParityCapture {
        setup_idx,
        waterline_op_idx: Some(wl_idx),
        pocket_op_idx: Some(pkt_idx),
        frame_time: 2.0,
        waterline_passes: None,
        pocket_linking: None,
    };
    Ok(())
}

fn render_passes_tab_texts(
    ctx: &egui::Context,
    frame_time: &mut f64,
    op: &mut Operation,
    setup_idx: usize,
    op_idx: usize,
) -> Result<Vec<String>, StepError> {
    let eval_ctx = EvalContext::new(DisplayUnit::Millimeter);
    let materials = builtin_workpiece_materials();
    let proj_mat = materials
        .first()
        .ok_or_else(|| StepError::Execution("no built-in workpiece materials".to_string()))?;
    let mut auto_rot = false;
    let mut pick_mode = ViewportPickMode::InspectEntity;
    let mut applied_fix = None;
    let mut switch_to_tool = false;
    let mut mutated = None;

    *frame_time += 0.05;
    let shapes = pump_ui_frame(
        ctx,
        egui::vec2(440.0, 1400.0),
        *frame_time,
        Vec::new(),
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                show_passes_tab(
                    ui,
                    PassesTabCtx {
                        op,
                        has_3d_model: true,
                        preceding_ops: &[],
                        clearing_tool_candidates: &[],
                        proj_mat,
                        active_machine_max_rpm: None,
                        assigned_tool_geom: None,
                        tool_feed_preview: None,
                        primary_hole_diameter_mm: None,
                        resolved_thread_depth_mm: None,
                        machinability_report: None,
                        sim_engine: SimEngineKind::TriDexel,
                        display_unit: DisplayUnit::Millimeter,
                        setup_idx,
                        op_idx,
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
    let mut texts = Vec::new();
    for cs in &shapes {
        collect_texts(&cs.shape, &mut texts);
    }
    Ok(texts)
}

fn render_linking_tab_texts(
    ctx: &egui::Context,
    frame_time: &mut f64,
    op: &mut Operation,
    setup_idx: usize,
    op_idx: usize,
) -> Vec<String> {
    let eval_ctx = EvalContext::new(DisplayUnit::Millimeter);
    let mut mutated = None;
    *frame_time += 0.05;
    let shapes = pump_ui_frame(
        ctx,
        egui::vec2(440.0, 1400.0),
        *frame_time,
        Vec::new(),
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                show_linking_tab(ui, op, setup_idx, op_idx, &eval_ctx, &mut mutated);
            });
        },
    );
    let mut texts = Vec::new();
    for cs in &shapes {
        collect_texts(&cs.shape, &mut texts);
    }
    texts
}

fn when_inspect_waterline_passes_tab(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("egui context".to_string()))?;
    let setup_idx = world.gui_state.pocket_inspector.setup_idx;
    let wl_idx = world
        .gui_state
        .pocket_inspector
        .waterline_op_idx
        .ok_or_else(|| StepError::MissingState("waterline_op_idx".to_string()))?;
    let mut frame_time = world.gui_state.pocket_inspector.frame_time;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;
    let op = app
        .project_mut()
        .setups
        .get_mut(setup_idx)
        .and_then(|s| s.operations.get_mut(wl_idx))
        .ok_or_else(|| StepError::MissingState("workspace Waterline3D operation".to_string()))?;

    // 1. Inspect with adaptive_stepdown = true
    if let StrategyParams::Waterline3D(p) = op.strategy_mut() {
        p.adaptive_stepdown = true;
    }
    let adaptive_vis = depth_stock_card_visibility(op);
    let adaptive_texts = render_passes_tab_texts(&ctx, &mut frame_time, op, setup_idx, wl_idx)?;

    // 2. Inspect with adaptive_stepdown = false
    if let StrategyParams::Waterline3D(p) = op.strategy_mut() {
        p.adaptive_stepdown = false;
    }
    let fixed_vis = depth_stock_card_visibility(op);
    let fixed_texts = render_passes_tab_texts(&ctx, &mut frame_time, op, setup_idx, wl_idx)?;

    world.gui_state.pocket_inspector.frame_time = frame_time;
    world.gui_state.pocket_inspector.waterline_passes = Some(WaterlinePassesInspectCapture {
        adaptive_vis,
        fixed_vis,
        adaptive_texts,
        fixed_texts,
    });
    Ok(())
}

fn when_inspect_pocket_linking_tab(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("egui context".to_string()))?;
    let setup_idx = world.gui_state.pocket_inspector.setup_idx;
    let pkt_idx = world
        .gui_state
        .pocket_inspector
        .pocket_op_idx
        .ok_or_else(|| StepError::MissingState("pocket_op_idx".to_string()))?;
    let mut frame_time = world.gui_state.pocket_inspector.frame_time;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;
    let op = app
        .project_mut()
        .setups
        .get_mut(setup_idx)
        .and_then(|s| s.operations.get_mut(pkt_idx))
        .ok_or_else(|| StepError::MissingState("workspace Pocket2D operation".to_string()))?;

    // 1. Inspect with finish_wall_pass = true
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.finish_wall_pass = true;
    }
    let finish_on_vis = linking_tab_visibility(op);
    let finish_on_texts = render_linking_tab_texts(&ctx, &mut frame_time, op, setup_idx, pkt_idx);

    // 2. Inspect with finish_wall_pass = false
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.finish_wall_pass = false;
    }
    let finish_off_vis = linking_tab_visibility(op);
    let finish_off_texts = render_linking_tab_texts(&ctx, &mut frame_time, op, setup_idx, pkt_idx);

    world.gui_state.pocket_inspector.frame_time = frame_time;
    world.gui_state.pocket_inspector.pocket_linking = Some(PocketLinkingInspectCapture {
        finish_on_vis,
        finish_off_vis,
        finish_on_texts,
        finish_off_texts,
    });
    Ok(())
}

/// Pure Rule-4 verifier for `Waterline3D` Passes tab inspector visibility & rendered widget text.
pub fn verify_waterline_passes_inspector_parity(
    cap: &WaterlinePassesInspectCapture,
) -> Result<(), StepError> {
    if !cap.adaptive_vis.show_card || cap.adaptive_vis.show_multiple_depths {
        return Err(StepError::Assertion(format!(
            "Waterline3D adaptive depth card visibility must show Stock to Leave without Multiple Depths, got {:?}",
            cap.adaptive_vis
        )));
    }
    if !cap.fixed_vis.show_card || cap.fixed_vis.show_multiple_depths {
        return Err(StepError::Assertion(format!(
            "Waterline3D non-adaptive depth card visibility must show Stock to Leave without Multiple Depths, got {:?}",
            cap.fixed_vis
        )));
    }

    let adaptive_joined = cap.adaptive_texts.join("\n");
    let fixed_joined = cap.fixed_texts.join("\n");

    for (mode, joined) in [
        ("adaptive", &adaptive_joined),
        ("non-adaptive", &fixed_joined),
    ] {
        if joined.contains('\u{FFFD}') {
            return Err(StepError::Assertion(format!(
                "Waterline3D Passes tab ({mode}) rendered tofu replacement glyph U+FFFD"
            )));
        }
        if !joined.contains("Maximum Stepdown") {
            return Err(StepError::Assertion(format!(
                "Waterline3D Passes tab ({mode}) did not render 'Maximum Stepdown'"
            )));
        }
        if joined.contains("Multiple Depths") {
            return Err(StepError::Assertion(format!(
                "Waterline3D Passes tab ({mode}) unexpectedly rendered a hiding 'Multiple Depths' toggle"
            )));
        }
    }

    if !adaptive_joined.contains("Min Stepdown") || !adaptive_joined.contains("Max Cusp Height") {
        return Err(StepError::Assertion(
            "Waterline3D Passes tab (adaptive) must render 'Min Stepdown' and 'Max Cusp Height'"
                .to_string(),
        ));
    }
    if adaptive_joined.contains("Even Stepdowns") || adaptive_joined.contains("Equalize Z Levels") {
        return Err(StepError::Assertion(
            "Waterline3D Passes tab (adaptive) unexpectedly rendered 'Even Stepdowns'".to_string(),
        ));
    }

    if !fixed_joined.contains("Even Stepdowns") || !fixed_joined.contains("Equalize Z Levels") {
        return Err(StepError::Assertion(
            "Waterline3D Passes tab (non-adaptive) did not render 'Even Stepdowns' / 'Equalize Z Levels'"
                .to_string(),
        ));
    }
    if fixed_joined.contains("Min Stepdown") || fixed_joined.contains("Max Cusp Height") {
        return Err(StepError::Assertion(
            "Waterline3D Passes tab (non-adaptive) unexpectedly rendered adaptive cusp controls"
                .to_string(),
        ));
    }

    Ok(())
}

/// Pure Rule-4 verifier for `Pocket2D` Linking tab finish-wall lead/seam visibility & rendered text.
pub fn verify_pocket_linking_inspector_parity(
    cap: &PocketLinkingInspectCapture,
) -> Result<(), StepError> {
    if !cap.finish_on_vis.show_lead_card
        || cap.finish_on_vis.lead_card_title != "Finish Wall Lead-In / Lead-Out & Seam"
    {
        return Err(StepError::Assertion(format!(
            "Pocket2D Linking tab with finish_wall_pass=true must show 'Finish Wall Lead-In / Lead-Out & Seam', got {:?}",
            cap.finish_on_vis
        )));
    }
    if cap.finish_off_vis.show_lead_card {
        return Err(StepError::Assertion(format!(
            "Pocket2D Linking tab with finish_wall_pass=false must hide the finish-wall lead card, got {:?}",
            cap.finish_off_vis
        )));
    }

    let on_joined = cap.finish_on_texts.join("\n");
    let off_joined = cap.finish_off_texts.join("\n");

    for (mode, joined) in [
        ("finish_wall_pass=true", &on_joined),
        ("finish_wall_pass=false", &off_joined),
    ] {
        if joined.contains('\u{FFFD}') {
            return Err(StepError::Assertion(format!(
                "Pocket2D Linking tab ({mode}) rendered tofu replacement glyph U+FFFD"
            )));
        }
        if !joined.contains("Retract & Stay-Down Policy") || !joined.contains("Ramp & Cavity Entry")
        {
            return Err(StepError::Assertion(format!(
                "Pocket2D Linking tab ({mode}) missing baseline retract/entry cards"
            )));
        }
    }

    for required in [
        "Finish Wall Lead-In / Lead-Out & Seam",
        "Tangent Lead-In",
        "Lead-Out",
        "Seam Overlap",
    ] {
        if !on_joined.contains(required) {
            return Err(StepError::Assertion(format!(
                "Pocket2D Linking tab (finish_wall_pass=true) missing expected control '{required}'"
            )));
        }
        if off_joined.contains(required) {
            return Err(StepError::Assertion(format!(
                "Pocket2D Linking tab (finish_wall_pass=false) unexpectedly rendered '{required}'"
            )));
        }
    }

    Ok(())
}

fn then_waterline_passes_tab_parity_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .pocket_inspector
        .waterline_passes
        .as_ref()
        .ok_or_else(|| StepError::MissingState("waterline_passes capture".to_string()))?;
    verify_waterline_passes_inspector_parity(cap)
}

fn then_pocket_linking_tab_parity_verified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .pocket_inspector
        .pocket_linking
        .as_ref()
        .ok_or_else(|| StepError::MissingState("pocket_linking capture".to_string()))?;
    verify_pocket_linking_inspector_parity(cap)
}
