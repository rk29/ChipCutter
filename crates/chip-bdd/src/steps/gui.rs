//! Headless GUI & 3D Viewport responsiveness BDD steps (Scenarios 9 & 10).

use std::{collections::HashSet, sync::Arc, time::Instant};

use chip_cad::{CadKernel, MonstertruckKernel};
use chip_cam::{
    BoxAnchor27, HeightReference, HeightSpec, Operation, OperationKind, Setup, StockConfig,
    StrategyParams, WcsOrientationMode, WcsOriginMode, WorkOffsetSlot,
};
use chip_gui::{
    app::ChipCutterApp,
    panels::{
        InspectorFocus, OperationTab, SetupTab, ViewportPickMode,
        browser::{CamBrowserCtx, show_cam_browser},
    },
    viewport::ViewportRenderer,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, ParamLength};
use chip_project::{
    AllSetupsSimRequest, ModelEntry, ProjectDocument, ToolpathCache, UndoHistory,
    compute_sha256_hex, generate_project_blocking, simulate_all_setups,
};
use chip_sim::{
    ActiveSimBackendInfo, GpuSimContext, SimComputeBackendChoice, SimEngineKind, SimResolution,
};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{CutterGeometry, default_starter_tool_library};
use egui::{Pos2, Rect};

use crate::{
    registry::{StepError, StepRegistry},
    steps::cad::build_parametric_plate_step,
    world::{BddWorld, BrowserHoverState, ViewportPerfState},
};

/// Maximum permitted horizontal shift (`px`) of the sketch visibility icon on row hover.
pub const MAX_EYEBALL_HOVER_SHIFT_PX: f32 = 0.5;
/// Hardware GPU target 60 FPS frame budget (`ms`).
pub const HW_GPU_FRAME_BUDGET_MS: f64 = 16.6;
/// Software rasterizer CPU frame-prep budget (`ms`, per `specs/12-behavior-testing.md`).
pub const SW_CPU_PREP_BUDGET_MS: f64 = 8.0;

pub fn register(reg: &mut StepRegistry) {
    // Scenario 9: Project Browser sketch visibility hover safety
    reg.given(
        "an open project containing a sketch in the Project Browser",
        given_open_project_with_sketch_in_browser,
    );
    reg.when(
        "I move the pointer directly over the sketch row's visibility icon",
        when_move_pointer_over_sketch_visibility_icon,
    );
    reg.then(
        "the visibility icon remains at the exact same horizontal screen position as when the row was not hovered",
        then_visibility_icon_horizontal_position_stationary,
    );
    reg.then(
        "the hover-only delete control does not overlap the unhovered visibility icon's position",
        then_delete_control_does_not_overlap_visibility_icon,
    );
    reg.then(
        "clicking at that position toggles the sketch's visibility without deleting the sketch",
        then_clicking_toggles_visibility_without_deleting,
    );

    // Scenario 10: Responsive 3D viewport navigation on multi-setup projects
    reg.given(
        "an open project with carryover-chained setups, sketches, generated toolpaths, and active 3D stock simulation",
        given_open_carryover_project_with_sketches_toolpaths_and_sim,
    );
    reg.when(
        "I continuously orbit, pan, and zoom the 3D viewport without modifying project parameters",
        when_continuously_orbit_pan_zoom_viewport,
    );
    reg.then(
        "per-frame viewport redraw time stays within smooth interactive frame-rate bounds on a hardware GPU",
        then_viewport_frame_time_within_interactive_bounds,
    );
}

// ── Scenario 9: Project Browser Sketch Visibility Hover Safety ───────────────────────────────────

fn find_text_rect(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Option<Rect> {
    fn visit(shape: &egui::Shape, needle: &str) -> Option<Rect> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == needle => Some(t.visual_bounding_rect()),
            egui::Shape::Vec(v) => v.iter().find_map(|s| visit(s, needle)),
            _ => None,
        }
    }
    shapes.iter().find_map(|cs| visit(&cs.shape, needle))
}

fn trailing_widget_clusters(
    shapes: &[egui::epaint::ClippedShape],
    row_y: f32,
    min_x: f32,
) -> Vec<Rect> {
    fn collect(shape: &egui::Shape, row_y: f32, min_x: f32, out: &mut Vec<Rect>) {
        match shape {
            egui::Shape::Vec(v) => {
                for s in v {
                    collect(s, row_y, min_x, out);
                }
            }
            egui::Shape::Noop => {}
            other => {
                let r = other.visual_bounding_rect();
                if r.is_positive()
                    && r.width() <= 26.0
                    && r.height() <= 24.0
                    && r.left() > min_x
                    && (r.center().y - row_y).abs() <= 11.0
                {
                    out.push(r);
                }
            }
        }
    }

    let mut rects = Vec::new();
    for cs in shapes {
        collect(&cs.shape, row_y, min_x, &mut rects);
    }
    rects.sort_by(|a, b| a.left().total_cmp(&b.left()));

    let mut clusters: Vec<Rect> = Vec::new();
    for r in rects {
        if let Some(last) = clusters.last_mut()
            && r.left() <= last.right() + 1.5
        {
            *last = last.union(r);
        } else {
            clusters.push(r);
        }
    }
    clusters
}

fn step_browser_frame(
    state: &mut BrowserHoverState,
    project: &mut ProjectDocument,
    cache: &ToolpathCache,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::ClippedShape> {
    state.time += 0.05;
    let mut out = state.ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(360.0, 960.0))),
            time: Some(state.time),
            events,
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = show_cam_browser(
                    ui,
                    CamBrowserCtx {
                        project,
                        global_tools: &state.global_tools,
                        active_machine: None,
                        resolved_active_setup: None,
                        history: &mut state.history,
                        toolpath_cache: cache,
                        cad_doc: None,
                        cad_revision: 0,
                        active_setup_idx: &mut state.active_setup_idx,
                        focus: &mut state.focus,
                        setup_tab: &mut state.setup_tab,
                        op_tab: &mut state.op_tab,
                        pick_mode: &mut state.pick_mode,
                        hidden_operation_ids: &mut state.hidden_op_ids,
                        editing_shared_avoid_id: &mut state.editing_shared_avoid_id,
                        selected_sketch_entity_idx: &mut state.selected_sketch_entity_idx,
                        selected_fixture_idx: &mut state.selected_fixture_idx,
                    },
                );
            });
        },
    );
    out.textures_delta.clear();
    out.shapes
}

fn given_open_project_with_sketch_in_browser(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_open_project_with_sketch_in_browser")?;
    let sketch_count = world.rng.usize_range("browser_sketch_count", 1, 3);
    let target_idx = world
        .rng
        .usize_range("browser_target_sketch_idx", 0, sketch_count - 1);
    let initial_visible = world.rng.bool_choice("browser_sketch_initial_visible");
    let suffix = world.rng.u32_range("browser_sketch_suffix", 10, 99);

    let mut project = ProjectDocument::new("Browser Hover Safety Project");
    let mut target_name = String::new();
    for i in 0..sketch_count {
        let name = format!("Contour Sketch {suffix}_{}", i + 1);
        let mut sk = SketchLayer::new(format!("sk_{i}"), &name, "setup_1");
        sk.visible = if i == target_idx {
            initial_visible
        } else {
            true
        };
        let dia = 12.0 + (i as f64) * 4.0;
        sk.entities.push(SketchEntityEntry {
            id: format!("ent_{i}"),
            name: format!("Feature {}", i + 1),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::new_circle(
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(dia),
            ),
        });
        project.sketches.push(sk);
        if i == target_idx {
            target_name = name;
        }
    }

    world.project = Some(project);
    world.browser_hover = Some(BrowserHoverState {
        ctx: egui::Context::default(),
        time: 1.0,
        sketch_idx: target_idx,
        sketch_name: target_name,
        unhovered_eye_rect: None,
        hovered_eye_rect: None,
        hovered_trash_rect: None,
        initial_sketch_count: sketch_count,
        initial_visible,
        history: UndoHistory::default(),
        global_tools: default_starter_tool_library(),
        active_setup_idx: 0,
        focus: InspectorFocus::Setup { setup_idx: 0 },
        setup_tab: SetupTab::Wcs,
        op_tab: OperationTab::Geometry,
        pick_mode: ViewportPickMode::InspectEntity,
        hidden_op_ids: HashSet::new(),
        editing_shared_avoid_id: None,
        selected_sketch_entity_idx: None,
        selected_fixture_idx: None,
    });
    Ok(())
}

fn when_move_pointer_over_sketch_visibility_icon(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let bh = world
        .browser_hover
        .as_mut()
        .ok_or_else(|| StepError::MissingState("browser_hover".to_string()))?;

    // Frame 1: unhovered baseline
    let shapes_unhovered = step_browser_frame(bh, project, &world.toolpath_cache, Vec::new());
    let sk_label = find_text_rect(&shapes_unhovered, &bh.sketch_name).ok_or_else(|| {
        StepError::Execution(format!(
            "sketch label '{}' not rendered in Project Browser",
            bh.sketch_name
        ))
    })?;
    let row_y = sk_label.center().y;
    let unhovered_clusters = trailing_widget_clusters(&shapes_unhovered, row_y, sk_label.right());
    if unhovered_clusters.len() != 1 {
        return Err(StepError::Execution(format!(
            "expected 1 unhovered trailing icon (visibility eye) on sketch row, got {}: {unhovered_clusters:?}",
            unhovered_clusters.len()
        )));
    }
    let unhovered_eye = unhovered_clusters[0];
    bh.unhovered_eye_rect = Some(unhovered_eye);

    // Frame 2: move pointer directly onto the unhovered visibility icon's center
    let shapes_hovered = step_browser_frame(
        bh,
        project,
        &world.toolpath_cache,
        vec![egui::Event::PointerMoved(unhovered_eye.center())],
    );
    let hovered_clusters = trailing_widget_clusters(&shapes_hovered, row_y, sk_label.right());
    if hovered_clusters.len() != 2 {
        return Err(StepError::Execution(format!(
            "expected 2 hovered trailing icons [Delete, Eye] on sketch row, got {}: {hovered_clusters:?}",
            hovered_clusters.len()
        )));
    }
    bh.hovered_trash_rect = Some(hovered_clusters[0]);
    bh.hovered_eye_rect = Some(hovered_clusters[1]);
    Ok(())
}

/// Verifies the visibility icon's horizontal screen position did not shift on hover.
/// Exposed publicly for negative unit testing.
pub fn verify_visibility_icon_stationary(
    unhovered_eye: Rect,
    hovered_eye: Rect,
) -> Result<(), StepError> {
    let dx = (hovered_eye.center().x - unhovered_eye.center().x).abs();
    if dx >= MAX_EYEBALL_HOVER_SHIFT_PX {
        return Err(StepError::Assertion(format!(
            "visibility icon shifted horizontally by {dx:.2} px on hover (unhovered={unhovered_eye:?}, hovered={hovered_eye:?}; limit < {MAX_EYEBALL_HOVER_SHIFT_PX} px)"
        )));
    }
    Ok(())
}

/// Verifies the hover-only delete control does not overlap the unhovered visibility icon's rect.
/// Exposed publicly for negative unit testing.
pub fn verify_delete_control_no_overlap(
    unhovered_eye: Rect,
    hovered_trash: Rect,
) -> Result<(), StepError> {
    if hovered_trash.intersects(unhovered_eye) {
        return Err(StepError::Assertion(format!(
            "hover-only delete control {hovered_trash:?} overlaps unhovered visibility icon {unhovered_eye:?}"
        )));
    }
    if hovered_trash.right() >= unhovered_eye.left() {
        return Err(StepError::Assertion(format!(
            "hover-only delete control {hovered_trash:?} is not strictly left of visibility icon {unhovered_eye:?}"
        )));
    }
    Ok(())
}

fn then_visibility_icon_horizontal_position_stationary(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let bh = world
        .browser_hover
        .as_ref()
        .ok_or_else(|| StepError::MissingState("browser_hover".to_string()))?;
    let unhov = bh
        .unhovered_eye_rect
        .ok_or_else(|| StepError::MissingState("unhovered_eye_rect".to_string()))?;
    let hov = bh
        .hovered_eye_rect
        .ok_or_else(|| StepError::MissingState("hovered_eye_rect".to_string()))?;
    verify_visibility_icon_stationary(unhov, hov)
}

fn then_delete_control_does_not_overlap_visibility_icon(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let bh = world
        .browser_hover
        .as_ref()
        .ok_or_else(|| StepError::MissingState("browser_hover".to_string()))?;
    let unhov = bh
        .unhovered_eye_rect
        .ok_or_else(|| StepError::MissingState("unhovered_eye_rect".to_string()))?;
    let trash = bh
        .hovered_trash_rect
        .ok_or_else(|| StepError::MissingState("hovered_trash_rect".to_string()))?;
    verify_delete_control_no_overlap(unhov, trash)
}

fn click_primary(pos: Pos2) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

fn then_clicking_toggles_visibility_without_deleting(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let bh = world
        .browser_hover
        .as_mut()
        .ok_or_else(|| StepError::MissingState("browser_hover".to_string()))?;
    let unhovered_eye = bh
        .unhovered_eye_rect
        .ok_or_else(|| StepError::MissingState("unhovered_eye_rect".to_string()))?;
    let eye_pos = unhovered_eye.center();

    // 1. First click at the unhovered visibility icon position toggles visibility without deleting.
    let _ = step_browser_frame(bh, project, &world.toolpath_cache, click_primary(eye_pos));

    if project.sketches.len() != bh.initial_sketch_count {
        return Err(StepError::Assertion(format!(
            "clicking unhovered visibility icon position deleted a sketch (count {} -> {})",
            bh.initial_sketch_count,
            project.sketches.len()
        )));
    }
    let after_first_vis = project
        .sketches
        .get(bh.sketch_idx)
        .map(|s| s.visible)
        .ok_or_else(|| StepError::Assertion("target sketch missing after click".to_string()))?;
    if after_first_vis == bh.initial_visible {
        return Err(StepError::Assertion(format!(
            "clicking visibility icon did not toggle visibility (remained {after_first_vis})"
        )));
    }

    // 2. Unhover and confirm the toggled icon (Eye / EyeOff) stays at the exact same X coordinate.
    let shapes_toggled_unhovered = step_browser_frame(
        bh,
        project,
        &world.toolpath_cache,
        vec![egui::Event::PointerMoved(Pos2::new(5.0, 5.0))],
    );
    let sk_label = find_text_rect(&shapes_toggled_unhovered, &bh.sketch_name).ok_or_else(|| {
        StepError::Assertion(format!(
            "sketch label '{}' missing after toggling visibility",
            bh.sketch_name
        ))
    })?;
    let row_y = sk_label.center().y;
    let toggled_unhovered_clusters =
        trailing_widget_clusters(&shapes_toggled_unhovered, row_y, sk_label.right());
    if toggled_unhovered_clusters.len() != 1 {
        return Err(StepError::Assertion(format!(
            "expected 1 unhovered trailing icon after visibility toggle, got {}: {toggled_unhovered_clusters:?}",
            toggled_unhovered_clusters.len()
        )));
    }
    verify_visibility_icon_stationary(unhovered_eye, toggled_unhovered_clusters[0])?;

    // 3. Re-hover onto the exact same coordinate and confirm both icons stay stationary & non-overlapping.
    let shapes_rehovered = step_browser_frame(
        bh,
        project,
        &world.toolpath_cache,
        vec![egui::Event::PointerMoved(eye_pos)],
    );
    let rehovered_clusters = trailing_widget_clusters(&shapes_rehovered, row_y, sk_label.right());
    if rehovered_clusters.len() != 2 {
        return Err(StepError::Assertion(format!(
            "expected 2 re-hovered trailing icons [Delete, Eye/EyeOff], got {}: {rehovered_clusters:?}",
            rehovered_clusters.len()
        )));
    }
    verify_visibility_icon_stationary(unhovered_eye, rehovered_clusters[1])?;
    verify_delete_control_no_overlap(unhovered_eye, rehovered_clusters[0])?;

    // 4. Second click at the exact same coordinate toggles visibility back cleanly without deleting.
    let _ = step_browser_frame(bh, project, &world.toolpath_cache, click_primary(eye_pos));
    if project.sketches.len() != bh.initial_sketch_count {
        return Err(StepError::Assertion(format!(
            "second click on visibility icon deleted a sketch (count {} -> {})",
            bh.initial_sketch_count,
            project.sketches.len()
        )));
    }
    let after_second_vis = project
        .sketches
        .get(bh.sketch_idx)
        .map(|s| s.visible)
        .ok_or_else(|| {
            StepError::Assertion("target sketch missing after second click".to_string())
        })?;
    if after_second_vis != bh.initial_visible {
        return Err(StepError::Assertion(format!(
            "second click on visibility icon did not restore visibility to {} (got {after_second_vis})",
            bh.initial_visible
        )));
    }

    // 5. Unhover once more so BOTH Eye and EyeOff unhovered stationarity are guaranteed regardless
    // of `initial_visible`, then re-hover and verify clicking the dedicated Delete slot left of
    // the visibility icon deletes the sketch.
    let shapes_restored_unhovered = step_browser_frame(
        bh,
        project,
        &world.toolpath_cache,
        vec![egui::Event::PointerMoved(Pos2::new(5.0, 5.0))],
    );
    let restored_clusters =
        trailing_widget_clusters(&shapes_restored_unhovered, row_y, sk_label.right());
    if restored_clusters.len() != 1 {
        return Err(StepError::Assertion(format!(
            "expected 1 unhovered trailing icon after second toggle, got {}: {restored_clusters:?}",
            restored_clusters.len()
        )));
    }
    verify_visibility_icon_stationary(unhovered_eye, restored_clusters[0])?;

    let shapes_before_delete = step_browser_frame(
        bh,
        project,
        &world.toolpath_cache,
        vec![egui::Event::PointerMoved(eye_pos)],
    );
    let delete_clusters = trailing_widget_clusters(&shapes_before_delete, row_y, sk_label.right());
    if delete_clusters.len() != 2 {
        return Err(StepError::Assertion(format!(
            "expected 2 hovered trailing icons before explicit delete, got {}: {delete_clusters:?}",
            delete_clusters.len()
        )));
    }
    let trash_rect = delete_clusters[0];
    verify_delete_control_no_overlap(unhovered_eye, trash_rect)?;

    let _ = step_browser_frame(
        bh,
        project,
        &world.toolpath_cache,
        vec![egui::Event::PointerMoved(trash_rect.center())],
    );
    let _ = step_browser_frame(
        bh,
        project,
        &world.toolpath_cache,
        click_primary(trash_rect.center()),
    );
    if project.sketches.len() != bh.initial_sketch_count - 1 {
        return Err(StepError::Assertion(format!(
            "clicking dedicated hover Delete slot left of visibility icon did not delete sketch (count {} -> {})",
            bh.initial_sketch_count,
            project.sketches.len()
        )));
    }
    if project.sketches.iter().any(|s| s.name == bh.sketch_name) {
        return Err(StepError::Assertion(format!(
            "target sketch '{}' still exists after clicking dedicated hover Delete slot",
            bh.sketch_name
        )));
    }
    Ok(())
}

// ── Scenario 10: Responsive 3D Viewport Navigation on Multi-Setup Projects ───────────────────────

fn given_open_carryover_project_with_sketches_toolpaths_and_sim(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("given_open_carryover_project_with_sketches_toolpaths_and_sim")?;
    let lx = world.rng.f64_step("vp_part_x_mm", 52.0, 68.0, 4.0);
    let ly = world.rng.f64_step("vp_part_y_mm", 40.0, 56.0, 4.0);
    let lz = world.rng.f64_step("vp_part_z_mm", 10.0, 16.0, 2.0);
    let sketch_count = world.rng.usize_range("vp_sketch_count", 1, 3);

    let step = build_parametric_plate_step(
        "bdd_vp_part.step",
        [lx, ly, lz],
        0.0,
        &[(lx * 0.25, ly * 0.5, 3.5), (lx * 0.75, ly * 0.5, 3.5)],
        &[],
        false,
    )?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_vp_part.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load viewport STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let mut project = ProjectDocument::new("Viewport Responsiveness Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_vp_part.step", &sha));
    let starter = default_starter_tool_library();
    for t in &starter.tools {
        project.ensure_tool_embedded(t);
    }
    let flat_id = project
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .map(|t| t.id.clone())
        .ok_or_else(|| StepError::Execution("missing flat endmill".to_string()))?;
    let preset_id = project
        .tool(&flat_id)
        .and_then(|t| t.presets.first().map(|p| p.id.clone()));

    // Setup 1: Top facing
    let mut s1 = Setup::new("setup_1", "Setup 1 — Top", WorkOffsetSlot::G54);
    s1.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    s1.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(3.0),
        side_neg_x: ParamLength::from_mm(3.0),
        side_pos_y: ParamLength::from_mm(3.0),
        side_neg_y: ParamLength::from_mm(3.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(1.5),
        bottom_offset_z: ParamLength::from_mm(3.0),
        sheet_thickness_z: ParamLength::from_mm(lz + 4.5),
        round_increment_mm: None,
    };
    let mut op1 = Operation::new("op1_face", "Face Top", OperationKind::Facing);
    op1.tool_id = Some(flat_id.clone());
    op1.preset_id = preset_id.clone();
    op1.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op1.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op1.passes.multiple_depths = false;
    if let StrategyParams::Facing(p) = op1.strategy_mut() {
        p.pass_extension = ParamLength::from_mm(2.0);
    }
    s1.operations.push(op1);

    // Setup 2: 180° flip + carryover from Setup 1
    let mut s2 = Setup::new("setup_2", "Setup 2 — Flipped", WorkOffsetSlot::G55);
    s2.wcs.orientation = WcsOrientationMode::ModelOrientation {
        flip_z: true,
        flip_x: false,
        clock_90: 0,
        extra_z_rot_deg: 0.0,
    };
    s2.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    s2.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(3.0),
        side_neg_x: ParamLength::from_mm(3.0),
        side_pos_y: ParamLength::from_mm(3.0),
        side_neg_y: ParamLength::from_mm(3.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(3.0),
        bottom_offset_z: ParamLength::from_mm(1.5),
        sheet_thickness_z: ParamLength::from_mm(lz + 4.5),
        round_increment_mm: None,
    };
    s2.carryover_from_setup_id = Some("setup_1".to_string());
    let mut op2 = Operation::new("op2_face", "Face Back", OperationKind::Facing);
    op2.tool_id = Some(flat_id);
    op2.preset_id = preset_id;
    op2.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op2.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op2.passes.multiple_depths = false;
    if let StrategyParams::Facing(p) = op2.strategy_mut() {
        p.pass_extension = ParamLength::from_mm(2.0);
    }
    s2.operations.push(op2);
    project.setups = vec![s1, s2];

    // Add generated 2D sketches anchored to Setup 1 & Setup 2
    for i in 0..sketch_count {
        let setup_id = if i % 2 == 0 { "setup_1" } else { "setup_2" };
        let mut sk = SketchLayer::new(
            format!("vp_sk_{i}"),
            format!("Reference Sketch {}", i + 1),
            setup_id,
        );
        sk.entities.push(SketchEntityEntry {
            id: format!("vp_ent_{i}"),
            name: "Guide Rect".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Rectangle {
                anchor: RectAnchorMode::Center,
                x: ParamLength::from_mm(0.0),
                y: ParamLength::from_mm(0.0),
                width: ParamLength::from_mm(lx * 0.6),
                height: ParamLength::from_mm(ly * 0.6),
                corner_radius: ParamLength::from_mm(2.0),
                rotation_deg: 0.0,
            },
        });
        sk.rebuild_regions(None);
        project.sketches.push(sk);
    }

    // Generate all toolpaths and run real multi-setup Tri-Dexel carryover simulation
    let batch = generate_project_blocking(
        &mut project,
        &doc,
        &mut world.toolpath_cache,
        world.cad_revision,
    );
    if !batch.is_ok() {
        return Err(StepError::Execution(format!(
            "viewport scenario toolpath generation errors: {:?}",
            batch.errors
        )));
    }
    let sims = simulate_all_setups(&AllSetupsSimRequest {
        project: &project,
        cad_doc: &doc,
        cad_revision: world.cad_revision,
        cache: &world.toolpath_cache,
        project_dir: None,
        resolution: SimResolution::Standard,
        engine: SimEngineKind::TriDexel,
        backend_choice: SimComputeBackendChoice::Cpu,
        verify_config: Default::default(),
        cancel: None,
        progress: None,
    })
    .map_err(|e| StepError::Execution(format!("viewport scenario multi-setup sim failed: {e}")))?;

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 1; // Inspect the carryover-chained Setup 2!
    world.sim_results = sims;
    Ok(())
}

fn when_continuously_orbit_pan_zoom_viewport(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = Arc::new(
        world
            .cad_doc
            .clone()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?,
    );
    let sim_res = Arc::new(
        world
            .sim_results
            .get(world.active_setup_idx)
            .cloned()
            .ok_or_else(|| StepError::MissingState("active setup sim result".to_string()))?,
    );

    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter_opt = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    }))
    .or_else(|_| {
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: true,
            apply_limit_buckets: false,
        }))
    })
    .ok();

    let mut is_hardware_gpu = false;
    let mut adapter_label = "CPU-only headless (no wgpu adapter)".to_string();
    let mut gpu_sim_ctx: Option<Arc<GpuSimContext>> = None;
    let mut gpu_render_bundle: Option<(Arc<wgpu::Device>, Arc<wgpu::Queue>, ViewportRenderer)> =
        None;

    if let Some(adapter) = adapter_opt {
        let adapter_info = adapter.get_info();
        if let Ok((device, queue)) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("chip_bdd_viewport"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                memory_hints: wgpu::MemoryHints::Performance,
                trace: wgpu::Trace::Off,
            }))
        {
            is_hardware_gpu = matches!(
                adapter_info.device_type,
                wgpu::DeviceType::DiscreteGpu | wgpu::DeviceType::IntegratedGpu
            );
            adapter_label = format!(
                "{} ({:?}, {:?})",
                adapter_info.name, adapter_info.device_type, adapter_info.backend
            );
            let device = Arc::new(device);
            let queue = Arc::new(queue);
            gpu_sim_ctx = Some(Arc::new(GpuSimContext::from_shared(
                Arc::clone(&device),
                Arc::clone(&queue),
                ActiveSimBackendInfo {
                    is_gpu: true,
                    adapter_name: adapter_info.name,
                    backend_api: format!("{:?}", adapter_info.backend),
                },
            )));
            let renderer = ViewportRenderer::new(&device);
            gpu_render_bundle = Some((device, queue, renderer));
        }
    }

    let egui_ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&egui_ctx);
    let mut cache_clone = ToolpathCache::new(64);
    let mut project_for_app = project;
    let _ = generate_project_blocking(
        &mut project_for_app,
        &cad_doc,
        &mut cache_clone,
        world.cad_revision,
    );
    app.install_headless_scene(
        project_for_app,
        Arc::clone(&cad_doc),
        world.cad_revision,
        cache_clone,
        world.active_setup_idx,
    );
    app.install_headless_simulation(world.active_setup_idx, sim_res, gpu_sim_ctx);

    let viewport_size = [960u32, 600u32];
    let viewport_rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(960.0, 600.0));

    // Warmup frames (shader pipelines, initial GPU uploads, stock GPU handle upload)
    for _ in 0..3 {
        app.sync_viewport_scene_state();
        if let Some((device, queue, renderer)) = gpu_render_bundle.as_mut() {
            let cam = app.camera_mut().clone();
            let doc_pair = app.effective_cad_doc_and_rev();
            let unit = app.display_unit();
            let hl = app.highlight();
            renderer.render_offscreen_on_device(
                (device, queue),
                viewport_size,
                &cam,
                doc_pair,
                hl,
                unit,
            );
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
        }
    }

    let frame_count = world.rng.usize_range("vp_nav_frame_count", 24, 32);
    let orbit_dx = world.rng.f64_step("vp_orbit_step_x_px", 5.0, 12.0, 1.0) as f32;
    let orbit_dy = world.rng.f64_step("vp_orbit_step_y_px", -4.0, 4.0, 1.0) as f32;
    let pan_dx = world.rng.f64_step("vp_pan_step_x_px", -3.0, 3.0, 1.0) as f32;

    let mut frame_ms = Vec::with_capacity(frame_count);
    let mut cpu_prep_ms = Vec::with_capacity(frame_count);
    let mut egui_time = 1.0_f64;

    for i in 0..frame_count {
        egui_time += 1.0 / 60.0;
        let t_start = Instant::now();

        // 1. Continuous orbit, pan, and zoom camera motions
        let zoom_factor = if i % 2 == 0 { 1.015 } else { 1.0 / 1.015 };
        {
            let cam = app.camera_mut();
            cam.orbit_pixels(egui::vec2(orbit_dx, orbit_dy));
            cam.pan_pixels(egui::vec2(pan_dx, -pan_dx * 0.5), viewport_rect.height());
            cam.zoom_at_cursor(zoom_factor, Some(viewport_rect.center()), viewport_rect);
        }

        // 2. Real ChipCutter scene sync + headless egui frame tick
        app.sync_viewport_scene_state();
        let mut out = egui_ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(viewport_rect),
                time: Some(egui_time),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.label("Viewport Frame");
                });
            },
        );
        out.textures_delta.clear();

        let cam = app.camera_mut().clone();
        let doc_pair = app.effective_cad_doc_and_rev();
        let unit = app.display_unit();
        let hl = app.highlight();
        let t_prep_done = Instant::now();

        // 3. Real wgpu ViewportRenderer pass (when a wgpu adapter is present)
        if let Some((device, queue, renderer)) = gpu_render_bundle.as_mut() {
            renderer.render_offscreen_on_device(
                (device, queue),
                viewport_size,
                &cam,
                doc_pair,
                hl,
                unit,
            );
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
        }
        let t_end = Instant::now();

        cpu_prep_ms.push((t_prep_done - t_start).as_secs_f64() * 1_000.0);
        frame_ms.push((t_end - t_start).as_secs_f64() * 1_000.0);
    }

    let mut sorted_frames = frame_ms.clone();
    sorted_frames.sort_by(f64::total_cmp);
    let p95_idx = ((sorted_frames.len() as f64) * 0.95).floor() as usize;
    let p95_frame_ms = sorted_frames[p95_idx.min(sorted_frames.len().saturating_sub(1))];
    let mean_frame_ms = frame_ms.iter().sum::<f64>() / frame_ms.len().max(1) as f64;
    let max_frame_ms = sorted_frames.last().copied().unwrap_or(0.0);

    let mean_cpu_prep_ms = cpu_prep_ms.iter().sum::<f64>() / cpu_prep_ms.len().max(1) as f64;
    let max_cpu_prep_ms = cpu_prep_ms.iter().copied().fold(0.0_f64, f64::max);

    world.rng.record_param("vp_adapter", &adapter_label);
    world
        .rng
        .record_param("vp_is_hardware_gpu", is_hardware_gpu.to_string());
    world
        .rng
        .record_param("vp_mean_frame_ms", format!("{mean_frame_ms:.3}"));
    world
        .rng
        .record_param("vp_p95_frame_ms", format!("{p95_frame_ms:.3}"));
    world
        .rng
        .record_param("vp_max_frame_ms", format!("{max_frame_ms:.3}"));
    world
        .rng
        .record_param("vp_mean_cpu_prep_ms", format!("{mean_cpu_prep_ms:.3}"));
    world
        .rng
        .record_param("vp_max_cpu_prep_ms", format!("{max_cpu_prep_ms:.3}"));

    eprintln!(
        "[chip-bdd viewport_perf] adapter='{adapter_label}' hw_gpu={is_hardware_gpu} frames={frame_count} frame_ms(mean={mean_frame_ms:.2}, p95={p95_frame_ms:.2}, max={max_frame_ms:.2}) cpu_prep_ms(mean={mean_cpu_prep_ms:.2}, max={max_cpu_prep_ms:.2})"
    );

    world.viewport_perf = Some(ViewportPerfState {
        adapter_name: adapter_label,
        is_hardware_gpu,
        frame_count,
        mean_frame_ms,
        p95_frame_ms,
        max_frame_ms,
        mean_cpu_prep_ms,
        max_cpu_prep_ms,
    });
    Ok(())
}

/// Evaluates viewport navigation frame-time bounds per `specs/12-behavior-testing.md` §4.
/// Exposed publicly for negative unit testing.
pub fn verify_viewport_responsiveness(perf: &ViewportPerfState) -> Result<(), StepError> {
    if perf.frame_count == 0 {
        return Err(StepError::Assertion(
            "viewport navigation recorded zero frames".to_string(),
        ));
    }
    if perf.is_hardware_gpu {
        if perf.p95_frame_ms >= HW_GPU_FRAME_BUDGET_MS {
            return Err(StepError::Assertion(format!(
                "hardware GPU ('{}') p95 frame time {:.2} ms >= {HW_GPU_FRAME_BUDGET_MS:.1} ms (mean={:.2} ms, max={:.2} ms)",
                perf.adapter_name, perf.p95_frame_ms, perf.mean_frame_ms, perf.max_frame_ms
            )));
        }
    } else if perf.mean_cpu_prep_ms >= SW_CPU_PREP_BUDGET_MS {
        return Err(StepError::Assertion(format!(
            "software rasterizer ('{}') mean CPU frame prep {:.2} ms >= {SW_CPU_PREP_BUDGET_MS:.1} ms (max_cpu_prep={:.2} ms, total_mean={:.2} ms)",
            perf.adapter_name, perf.mean_cpu_prep_ms, perf.max_cpu_prep_ms, perf.mean_frame_ms
        )));
    }
    Ok(())
}

fn then_viewport_frame_time_within_interactive_bounds(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let perf = world
        .viewport_perf
        .as_ref()
        .ok_or_else(|| StepError::MissingState("viewport_perf".to_string()))?;
    verify_viewport_responsiveness(perf)
}
