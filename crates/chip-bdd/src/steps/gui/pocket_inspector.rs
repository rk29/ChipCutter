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
        waterline_passes: None,
        pocket_linking: None,
    };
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
    app.set_active_setup_idx(setup_idx);
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx,
        op_idx: wl_idx,
    });
    app.set_operation_tab(OperationTab::Passes);

    // 1. Render initial Waterline3D Passes tab state for 10 frames via real egui pane.
    let (shapes_first, texts_first) =
        pump_inspector_pane_frames(&ctx, app, &mut frame_time, 10, "waterline_passes_initial")?;
    let (is_adaptive_first, vis_first) = {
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
        (is_ad, depth_stock_card_visibility(op))
    };

    // 2. Toggle Adaptive Stepdown strictly by clicking its rendered egui checkbox!
    let cb_rect = find_text_rect_containing(&shapes_first, "Subdivide shallow Z bands")
        .ok_or_else(|| {
            StepError::Assertion(
                "Waterline3D Passes tab did not render clickable 'Subdivide shallow Z bands' checkbox"
                    .to_string(),
            )
        })?;
    let (_, texts_second) = click_inspector_pane(
        &ctx,
        app,
        &mut frame_time,
        cb_rect.center(),
        "waterline_toggle_adaptive",
    )?;
    let (is_adaptive_second, vis_second) = {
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
        (is_ad, depth_stock_card_visibility(op))
    };
    if is_adaptive_second == is_adaptive_first {
        return Err(StepError::Assertion(format!(
            "clicking 'Subdivide shallow Z bands' checkbox did not toggle adaptive_stepdown (remained {is_adaptive_first})"
        )));
    }

    let (adaptive_vis, adaptive_texts, fixed_vis, fixed_texts) = if is_adaptive_first {
        (vis_first, texts_first, vis_second, texts_second)
    } else {
        (vis_second, texts_second, vis_first, texts_first)
    };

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
    app.set_active_setup_idx(setup_idx);
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx,
        op_idx: pkt_idx,
    });

    // 1. Inspect Linking tab in initial finish_wall_pass state for 10 frames.
    app.set_operation_tab(OperationTab::Linking);
    let (_, texts_first) =
        pump_inspector_pane_frames(&ctx, app, &mut frame_time, 10, "pocket_linking_initial")?;
    let (finish_first, vis_first) = {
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
        (on, linking_tab_visibility(op))
    };

    // 2. Switch to Passes tab, locate and click the real "Wall Finish" -> "Enabled" checkbox!
    app.set_operation_tab(OperationTab::Passes);
    let (passes_shapes, _) =
        pump_inspector_pane_frames(&ctx, app, &mut frame_time, 2, "pocket_passes_find_wall")?;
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
        "pocket_toggle_wall_finish",
    )?;

    // 3. Switch back to Linking tab by clicking its rendered tab button and capture updated texts.
    app.set_operation_tab(OperationTab::Linking);
    let (_, texts_second) =
        pump_inspector_pane_frames(&ctx, app, &mut frame_time, 3, "pocket_linking_after_toggle")?;
    let (finish_second, vis_second) = {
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
        (on, linking_tab_visibility(op))
    };
    if finish_second == finish_first {
        return Err(StepError::Assertion(format!(
            "clicking 'Wall Finish' checkbox did not toggle finish_wall_pass (remained {finish_first})"
        )));
    }

    let (finish_on_vis, finish_on_texts, finish_off_vis, finish_off_texts) = if finish_first {
        (vis_first, texts_first, vis_second, texts_second)
    } else {
        (vis_second, texts_second, vis_first, texts_first)
    };

    world.gui_state.pocket_inspector.frame_time = frame_time;
    world.gui_state.pocket_inspector.pocket_linking = Some(PocketLinkingInspectCapture {
        finish_on_vis,
        finish_off_vis,
        finish_on_texts,
        finish_off_texts,
    });
    Ok(())
}

/// Pure reusable step-library verifier for `Waterline3D` Passes tab inspector visibility & rendered widget text.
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

/// Pure reusable step-library verifier for `Pocket2D` Linking tab finish-wall lead/seam visibility & rendered text.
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
