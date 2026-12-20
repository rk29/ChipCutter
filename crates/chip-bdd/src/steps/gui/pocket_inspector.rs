//! Headless `egui` Operation Inspector parity BDD steps (`behavior/gui/pocket_inspector_parity.feature`):
//! - Verifies `Waterline3D` Passes tab always exposes `Maximum Stepdown`, exposes `Even Stepdowns`
//!   only when `adaptive_stepdown == false`, and never hides them behind `Multiple Depths`.
//! - Verifies `Pocket2D` Linking tab exposes `Finish Wall Lead-In / Lead-Out & Seam` controls
//!   (`Tangent Lead-In`, `Lead-Out`, `Seam Overlap`) iff `finish_wall_pass == true`.
//!
//! All state toggles are driven strictly through rendered `egui` widgets inside
//! [`ChipCutterApp::render_headless_single_pane`] with 10-frame stability and zero exotic glyphs
//! (`M5` / the user-mechanism rule).

use chip_cam::{Operation, OperationKind, StrategyParams};
use chip_gui::{
    WorkspacePane,
    app::ChipCutterApp,
    panels::{
        InspectorFocus, OperationTab,
        operation_inspector::{
            linking_tab::{LinkingTabVisibility, linking_tab_visibility},
            passes_tab::{DepthStockCardVisibility, depth_stock_card_visibility},
        },
    },
};
use chip_math::ParamLength;
use chip_project::ProjectDocument;
use chip_tools::default_starter_tool_library;

use crate::{
    builders::gui_harness::{
        assert_no_exotic_glyphs, click_primary, find_text_rect, find_text_rect_containing,
        find_text_rect_near_row, pump_ui_frame,
    },
    registry::{StepError, StepRegistry},
    steps::params::{WallFinishToggleParam, WaterlineStepdownModeParam},
    world::BddWorld,
};

/// Single-state captured programmatic visibility + rendered widget texts for the `Waterline3D`
/// Passes tab in its current stepdown mode.
#[derive(Debug, Clone)]
pub struct WaterlinePassesSingleCapture {
    pub mode: WaterlineStepdownModeParam,
    pub vis: DepthStockCardVisibility,
    pub texts: Vec<String>,
}

/// Single-state captured programmatic visibility + rendered widget texts for the `Pocket2D`
/// Linking tab in its current wall-finishing state.
#[derive(Debug, Clone)]
pub struct PocketLinkingSingleCapture {
    pub wall_finish: WallFinishToggleParam,
    pub vis: LinkingTabVisibility,
    pub texts: Vec<String>,
}

/// Captured programmatic visibility + rendered widget texts for the `Waterline3D` Passes tab
/// across adaptive and non-adaptive stepdown modes (retained for composite negative unit tests).
#[cfg(test)]
#[derive(Debug, Clone)]
pub struct WaterlinePassesInspectCapture {
    pub adaptive_vis: DepthStockCardVisibility,
    pub fixed_vis: DepthStockCardVisibility,
    pub adaptive_texts: Vec<String>,
    pub fixed_texts: Vec<String>,
}

/// Captured programmatic visibility + rendered widget texts for the `Pocket2D` Linking tab
/// with `finish_wall_pass` enabled and disabled (retained for composite negative unit tests).
#[cfg(test)]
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
    pub waterline_single: Option<WaterlinePassesSingleCapture>,
    pub pocket_single: Option<PocketLinkingSingleCapture>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given_param(
        "the workspace has a 3D Waterline operation in {mode:WaterlineStepdownModeParam} stepdown mode",
        given_workspace_waterline_in_mode,
    );
    reg.given_param(
        "the workspace has a 2D Pocket operation with wall finishing {state:WallFinishToggleParam}",
        given_workspace_pocket_with_wall_finish,
    );
    reg.when(
        "I inspect the 3D Waterline Passes tab",
        when_inspect_waterline_passes_tab_current,
    );
    reg.when(
        "I inspect the 2D Pocket Linking tab",
        when_inspect_pocket_linking_tab_current,
    );
    reg.then(
        "the 3D Waterline Passes tab shows Maximum Stepdown without a Multiple Depths toggle",
        then_waterline_passes_shows_max_stepdown_without_multiple_depths,
    );
    reg.then_param(
        "the 3D Waterline Passes tab stepdown controls match {mode:WaterlineStepdownModeParam} mode",
        then_waterline_passes_matches_stepdown_mode,
    );
    reg.then(
        "the 2D Pocket Linking tab renders baseline retract and entry controls",
        then_pocket_linking_renders_baseline_controls,
    );
    reg.then_param(
        "the 2D Pocket Linking tab finish-wall lead controls match wall finishing {state:WallFinishToggleParam}",
        then_pocket_linking_matches_wall_finish_state,
    );
}

fn given_workspace_has_waterline_and_pocket_ops(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_workspace_has_waterline_and_pocket_ops")?;
    let wl_step = world.rng.f64_step("insp_wl_max_step_mm", 1.5, 3.5, 0.5);
    let pkt_lead_r = world.rng.f64_step("insp_pkt_lead_r_mm", 1.0, 2.5, 0.5);
    let pkt_seam = world.rng.f64_step("insp_pkt_seam_mm", 0.4, 1.0, 0.2);

    let mut project = ProjectDocument::new("Operation Inspector Parity Job");
    let starter = default_starter_tool_library();
    let flat_id = starter.tools.first().map(|t| {
        project.ensure_tool_embedded(t);
        t.id.clone()
    });

    let mut wl_op = Operation::new("op_wl_parity", "3D Waterline", OperationKind::Waterline3D);
    wl_op.tool_id = flat_id.clone();
    wl_op.passes.max_stepdown = ParamLength::from_mm(wl_step);

    let mut pkt_op = Operation::new("op_pkt_parity", "2D Pocket", OperationKind::Pocket2D);
    pkt_op.tool_id = flat_id;
    pkt_op.linking.lead_in.enabled = true;
    pkt_op.linking.lead_in.horizontal_radius = ParamLength::from_mm(pkt_lead_r);
    pkt_op.linking.seam_overlap = ParamLength::from_mm(pkt_seam);

    let setup_idx = 0usize;
    let setup = project
        .setups
        .get_mut(setup_idx)
        .ok_or_else(|| StepError::MissingState("workspace setup 0".to_string()))?;
    setup.operations.push(wl_op);
    let wl_idx = setup.operations.len() - 1;
    setup.operations.push(pkt_op);
    let pkt_idx = setup.operations.len() - 1;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;
    app.install_headless_project_only(project, None, setup_idx);

    world.gui_state.pocket_inspector = PocketInspectorParityCapture {
        setup_idx,
        waterline_op_idx: Some(wl_idx),
        pocket_op_idx: Some(pkt_idx),
        frame_time: 2.0,
        waterline_single: None,
        pocket_single: None,
    };
    Ok(())
}

fn given_workspace_waterline_in_mode(
    world: &mut BddWorld,
    mode: WaterlineStepdownModeParam,
) -> Result<(), StepError> {
    given_workspace_has_waterline_and_pocket_ops(world)?;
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
    let want_adaptive = mode == WaterlineStepdownModeParam::Adaptive;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;
    app.set_active_setup_idx(setup_idx);
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx,
        op_idx: wl_idx,
    });
    app.set_operation_tab(OperationTab::Passes);

    let (shapes, _) =
        pump_inspector_pane_frames(&ctx, app, &mut frame_time, 2, "waterline_mode_seed")?;
    let is_adaptive = app
        .project()
        .setups
        .get(setup_idx)
        .and_then(|s| s.operations.get(wl_idx))
        .is_some_and(|op| {
            matches!(
                op.resolved_strategy(),
                StrategyParams::Waterline3D(p) if p.adaptive_stepdown
            )
        });
    if is_adaptive != want_adaptive {
        let cb_rect = find_text_rect_containing(&shapes, "Subdivide shallow Z bands")
            .ok_or_else(|| {
                StepError::Assertion(
                    "Waterline3D Passes tab did not render clickable 'Subdivide shallow Z bands' checkbox"
                        .to_string(),
                )
            })?;
        let _ = click_inspector_pane(
            &ctx,
            app,
            &mut frame_time,
            cb_rect.center(),
            "waterline_toggle_adaptive_seed",
        )?;
    }
    world.gui_state.pocket_inspector.frame_time = frame_time;
    Ok(())
}

fn given_workspace_pocket_with_wall_finish(
    world: &mut BddWorld,
    state: WallFinishToggleParam,
) -> Result<(), StepError> {
    given_workspace_has_waterline_and_pocket_ops(world)?;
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
    let want_enabled = state == WallFinishToggleParam::Enabled;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;
    app.set_active_setup_idx(setup_idx);
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx,
        op_idx: pkt_idx,
    });
    app.set_operation_tab(OperationTab::Passes);

    let (passes_shapes, _) =
        pump_inspector_pane_frames(&ctx, app, &mut frame_time, 2, "pocket_wall_finish_seed")?;
    let is_enabled = app
        .project()
        .setups
        .get(setup_idx)
        .and_then(|s| s.operations.get(pkt_idx))
        .is_some_and(|op| {
            matches!(
                op.resolved_strategy(),
                StrategyParams::Pocket2D(p) if p.finish_wall_pass
            )
        });
    if is_enabled != want_enabled {
        let wall_label = find_text_rect(&passes_shapes, "Wall Finish").ok_or_else(|| {
            StepError::Assertion("Pocket2D Passes tab did not render 'Wall Finish' row".to_string())
        })?;
        let wall_cb = find_text_rect_near_row(
            &passes_shapes,
            "Enabled",
            wall_label.center().y,
            wall_label.right(),
            14.0,
        )
        .ok_or_else(|| {
            StepError::Assertion(
                "Pocket2D Passes tab did not render clickable 'Enabled' checkbox on 'Wall Finish' row"
                    .to_string(),
            )
        })?;
        let _ = click_inspector_pane(
            &ctx,
            app,
            &mut frame_time,
            wall_cb.center(),
            "pocket_toggle_wall_finish_seed",
        )?;
    }
    world.gui_state.pocket_inspector.frame_time = frame_time;
    Ok(())
}

fn pump_inspector_pane_frames(
    ctx: &egui::Context,
    app: &mut ChipCutterApp,
    frame_time: &mut f64,
    frames: usize,
    label: &str,
) -> Result<(Vec<egui::epaint::ClippedShape>, Vec<String>), StepError> {
    let mut last_shapes = Vec::new();
    let mut last_texts = Vec::new();
    for frame_idx in 0..frames.max(1) {
        *frame_time += 0.05;
        last_shapes = pump_ui_frame(
            ctx,
            egui::vec2(480.0, 2200.0),
            *frame_time,
            Vec::new(),
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
        );
        last_texts = assert_no_exotic_glyphs(&last_shapes, &format!("{label} frame {frame_idx}"))?;
    }
    Ok((last_shapes, last_texts))
}

fn click_inspector_pane(
    ctx: &egui::Context,
    app: &mut ChipCutterApp,
    frame_time: &mut f64,
    pos: egui::Pos2,
    label: &str,
) -> Result<(Vec<egui::epaint::ClippedShape>, Vec<String>), StepError> {
    *frame_time += 0.05;
    let shapes = pump_ui_frame(
        ctx,
        egui::vec2(480.0, 2200.0),
        *frame_time,
        click_primary(pos),
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
    );
    let _ = assert_no_exotic_glyphs(&shapes, &format!("{label} click"))?;
    pump_inspector_pane_frames(ctx, app, frame_time, 2, &format!("{label} settle"))
}

fn when_inspect_waterline_passes_tab_current(world: &mut BddWorld) -> Result<(), StepError> {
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
    app.set_active_setup_idx(setup_idx);
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx,
        op_idx: wl_idx,
    });
    app.set_operation_tab(OperationTab::Passes);

    let (_, texts) =
        pump_inspector_pane_frames(&ctx, app, &mut frame_time, 10, "waterline_passes_current")?;
    let (mode, vis) = {
        let op = app
            .project()
            .setups
            .get(setup_idx)
            .and_then(|s| s.operations.get(wl_idx))
            .ok_or_else(|| {
                StepError::MissingState("workspace Waterline3D operation".to_string())
            })?;
        let is_ad = matches!(
            op.resolved_strategy(),
            StrategyParams::Waterline3D(p) if p.adaptive_stepdown
        );
        let m = if is_ad {
            WaterlineStepdownModeParam::Adaptive
        } else {
            WaterlineStepdownModeParam::Fixed
        };
        (m, depth_stock_card_visibility(op))
    };

    world.gui_state.pocket_inspector.frame_time = frame_time;
    world.gui_state.pocket_inspector.waterline_single =
        Some(WaterlinePassesSingleCapture { mode, vis, texts });
    Ok(())
}

fn when_inspect_pocket_linking_tab_current(world: &mut BddWorld) -> Result<(), StepError> {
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
    app.set_active_setup_idx(setup_idx);
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx,
        op_idx: pkt_idx,
    });
    app.set_operation_tab(OperationTab::Linking);

    let (_, texts) =
        pump_inspector_pane_frames(&ctx, app, &mut frame_time, 10, "pocket_linking_current")?;
    let (wall_finish, vis) = {
        let op = app
            .project()
            .setups
            .get(setup_idx)
            .and_then(|s| s.operations.get(pkt_idx))
            .ok_or_else(|| StepError::MissingState("workspace Pocket2D operation".to_string()))?;
        let on = matches!(
            op.resolved_strategy(),
            StrategyParams::Pocket2D(p) if p.finish_wall_pass
        );
        let st = if on {
            WallFinishToggleParam::Enabled
        } else {
            WallFinishToggleParam::Disabled
        };
        (st, linking_tab_visibility(op))
    };

    world.gui_state.pocket_inspector.frame_time = frame_time;
    world.gui_state.pocket_inspector.pocket_single = Some(PocketLinkingSingleCapture {
        wall_finish,
        vis,
        texts,
    });
    Ok(())
}

/// Pure read-only verifier for `Waterline3D` Passes tab baseline depth controls.
pub fn verify_waterline_passes_baseline(
    cap: &WaterlinePassesSingleCapture,
) -> Result<(), StepError> {
    if !cap.vis.show_card || cap.vis.show_multiple_depths {
        return Err(StepError::Assertion(format!(
            "Waterline3D depth card visibility must show Stock to Leave without Multiple Depths, got {:?}",
            cap.vis
        )));
    }
    let joined = cap.texts.join("\n");
    if joined.contains('\u{FFFD}') {
        return Err(StepError::Assertion(
            "Waterline3D Passes tab rendered tofu replacement glyph U+FFFD".to_string(),
        ));
    }
    if !joined.contains("Maximum Stepdown") {
        return Err(StepError::Assertion(
            "Waterline3D Passes tab did not render 'Maximum Stepdown'".to_string(),
        ));
    }
    if joined.contains("Multiple Depths") {
        return Err(StepError::Assertion(
            "Waterline3D Passes tab unexpectedly rendered a hiding 'Multiple Depths' toggle"
                .to_string(),
        ));
    }
    Ok(())
}

/// Pure read-only verifier for `Waterline3D` Passes tab mode-specific stepdown controls.
pub fn verify_waterline_passes_single_mode(
    cap: &WaterlinePassesSingleCapture,
    expected_mode: WaterlineStepdownModeParam,
) -> Result<(), StepError> {
    if cap.mode != expected_mode {
        return Err(StepError::Assertion(format!(
            "Waterline3D mode mismatch: expected {expected_mode:?}, got {:?}",
            cap.mode
        )));
    }
    let joined = cap.texts.join("\n");
    match expected_mode {
        WaterlineStepdownModeParam::Adaptive => {
            if !joined.contains("Min Stepdown") || !joined.contains("Max Cusp Height") {
                return Err(StepError::Assertion(
                    "Waterline3D Passes tab (adaptive) must render 'Min Stepdown' and 'Max Cusp Height'"
                        .to_string(),
                ));
            }
            if joined.contains("Even Stepdowns") || joined.contains("Equalize Z Levels") {
                return Err(StepError::Assertion(
                    "Waterline3D Passes tab (adaptive) unexpectedly rendered 'Even Stepdowns'"
                        .to_string(),
                ));
            }
        }
        WaterlineStepdownModeParam::Fixed => {
            if !joined.contains("Even Stepdowns") || !joined.contains("Equalize Z Levels") {
                return Err(StepError::Assertion(
                    "Waterline3D Passes tab (fixed) did not render 'Even Stepdowns' / 'Equalize Z Levels'"
                        .to_string(),
                ));
            }
            if joined.contains("Min Stepdown") || joined.contains("Max Cusp Height") {
                return Err(StepError::Assertion(
                    "Waterline3D Passes tab (fixed) unexpectedly rendered adaptive cusp controls"
                        .to_string(),
                ));
            }
        }
    }
    Ok(())
}

/// Pure read-only verifier for `Pocket2D` Linking tab baseline retract & entry cards.
pub fn verify_pocket_linking_baseline(cap: &PocketLinkingSingleCapture) -> Result<(), StepError> {
    let joined = cap.texts.join("\n");
    if joined.contains('\u{FFFD}') {
        return Err(StepError::Assertion(
            "Pocket2D Linking tab rendered tofu replacement glyph U+FFFD".to_string(),
        ));
    }
    if !joined.contains("Retract & Stay-Down Policy") || !joined.contains("Ramp & Cavity Entry") {
        return Err(StepError::Assertion(
            "Pocket2D Linking tab missing baseline retract/entry cards".to_string(),
        ));
    }
    Ok(())
}

/// Pure read-only verifier for `Pocket2D` Linking tab finish-wall lead controls in current state.
pub fn verify_pocket_linking_single_state(
    cap: &PocketLinkingSingleCapture,
    expected_state: WallFinishToggleParam,
) -> Result<(), StepError> {
    if cap.wall_finish != expected_state {
        return Err(StepError::Assertion(format!(
            "Pocket2D wall finishing state mismatch: expected {expected_state:?}, got {:?}",
            cap.wall_finish
        )));
    }
    let joined = cap.texts.join("\n");
    let required = [
        "Finish Wall Lead-In / Lead-Out & Seam",
        "Tangent Lead-In",
        "Lead-Out",
        "Seam Overlap",
    ];
    match expected_state {
        WallFinishToggleParam::Enabled => {
            if !cap.vis.show_lead_card
                || cap.vis.lead_card_title != "Finish Wall Lead-In / Lead-Out & Seam"
            {
                return Err(StepError::Assertion(format!(
                    "Pocket2D Linking tab with finish_wall_pass=true must show 'Finish Wall Lead-In / Lead-Out & Seam', got {:?}",
                    cap.vis
                )));
            }
            for item in required {
                if !joined.contains(item) {
                    return Err(StepError::Assertion(format!(
                        "Pocket2D Linking tab (enabled) missing expected control '{item}'"
                    )));
                }
            }
        }
        WallFinishToggleParam::Disabled => {
            if cap.vis.show_lead_card {
                return Err(StepError::Assertion(format!(
                    "Pocket2D Linking tab with finish_wall_pass=false must hide the finish-wall lead card, got {:?}",
                    cap.vis
                )));
            }
            for item in required {
                if joined.contains(item) {
                    return Err(StepError::Assertion(format!(
                        "Pocket2D Linking tab (disabled) unexpectedly rendered '{item}'"
                    )));
                }
            }
        }
    }
    Ok(())
}

/// Composite verifier retained for existing negative unit tests.
#[cfg(test)]
pub fn verify_waterline_passes_inspector_parity(
    cap: &WaterlinePassesInspectCapture,
) -> Result<(), StepError> {
    let ad = WaterlinePassesSingleCapture {
        mode: WaterlineStepdownModeParam::Adaptive,
        vis: cap.adaptive_vis,
        texts: cap.adaptive_texts.clone(),
    };
    let fx = WaterlinePassesSingleCapture {
        mode: WaterlineStepdownModeParam::Fixed,
        vis: cap.fixed_vis,
        texts: cap.fixed_texts.clone(),
    };
    verify_waterline_passes_baseline(&ad)?;
    verify_waterline_passes_single_mode(&ad, WaterlineStepdownModeParam::Adaptive)?;
    verify_waterline_passes_baseline(&fx)?;
    verify_waterline_passes_single_mode(&fx, WaterlineStepdownModeParam::Fixed)
}

/// Composite verifier retained for existing negative unit tests.
#[cfg(test)]
pub fn verify_pocket_linking_inspector_parity(
    cap: &PocketLinkingInspectCapture,
) -> Result<(), StepError> {
    let on = PocketLinkingSingleCapture {
        wall_finish: WallFinishToggleParam::Enabled,
        vis: cap.finish_on_vis,
        texts: cap.finish_on_texts.clone(),
    };
    let off = PocketLinkingSingleCapture {
        wall_finish: WallFinishToggleParam::Disabled,
        vis: cap.finish_off_vis,
        texts: cap.finish_off_texts.clone(),
    };
    verify_pocket_linking_baseline(&on)?;
    verify_pocket_linking_single_state(&on, WallFinishToggleParam::Enabled)?;
    verify_pocket_linking_baseline(&off)?;
    verify_pocket_linking_single_state(&off, WallFinishToggleParam::Disabled)
}

fn then_waterline_passes_shows_max_stepdown_without_multiple_depths(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .pocket_inspector
        .waterline_single
        .as_ref()
        .ok_or_else(|| StepError::MissingState("waterline_single capture".to_string()))?;
    verify_waterline_passes_baseline(cap)
}

fn then_waterline_passes_matches_stepdown_mode(
    world: &mut BddWorld,
    mode: WaterlineStepdownModeParam,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .pocket_inspector
        .waterline_single
        .as_ref()
        .ok_or_else(|| StepError::MissingState("waterline_single capture".to_string()))?;
    verify_waterline_passes_single_mode(cap, mode)
}

fn then_pocket_linking_renders_baseline_controls(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .pocket_inspector
        .pocket_single
        .as_ref()
        .ok_or_else(|| StepError::MissingState("pocket_single capture".to_string()))?;
    verify_pocket_linking_baseline(cap)
}

fn then_pocket_linking_matches_wall_finish_state(
    world: &mut BddWorld,
    state: WallFinishToggleParam,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .pocket_inspector
        .pocket_single
        .as_ref()
        .ok_or_else(|| StepError::MissingState("pocket_single capture".to_string()))?;
    verify_pocket_linking_single_state(cap, state)
}
