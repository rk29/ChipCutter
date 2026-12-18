//! Phase 46 (`p46-m5`) `@gui` BDD steps for:
//! - `behavior/gui/viewport_transform_gizmo_and_placement.feature` (4 scenarios)
//! - `behavior/gui/drawing_group_scaling_ui.feature` (3 scenarios)
//!
//! Routes 100% through `world.driver.p46_gui_execute(...)` (returns `NotApplicableToDriver`
//! on `CLI` and `MCP` drivers).

use crate::{
    driver::p46_types::{P46GuiOutcome, P46GuiRequest, P46GuiSeedKind},
    registry::{StepError, StepRegistry},
    steps::sketches_p46::write_temp_multishape_svg,
    world::BddWorld,
};

const GUI_TOL: f64 = 0.08;

pub fn register(reg: &mut StepRegistry) {
    // ── Feature 1: viewport_transform_gizmo_and_placement.feature ──
    reg.when(
        "I activate the 3D transform handle using the keyboard shortcut or Setup Inspector toggle",
        when_activate_and_switch_gizmo,
    );
    reg.when(
        "I press Escape to dismiss the 3D transform handle",
        when_escape_already_handled,
    );
    reg.then(
        "the 3D transform handle activates cleanly and dismisses on Escape",
        then_verify_gizmo_toggle_and_escape,
    );

    reg.given(
        "the workspace contains a placed part with the 3D transform handle active",
        given_workspace_placed_part_gizmo_active,
    );
    reg.when(
        "I drag axial and planar handles on the 3D transform handle with snapping enabled",
        when_drag_snapped_handles,
    );
    reg.then(
        "dragging the axial and planar handles moves the part by snapped increments and reverts completely in a single undo step",
        then_verify_snapped_drag_and_undo,
    );

    reg.when(
        "I switch the 3D transform handle pivot between part-center, bottom-center, and wcs-origin",
        when_switch_pivot_modes,
    );
    reg.when(
        "I arrange the setup parts in a two-dimensional grid from the Setup Inspector",
        when_arrange_grid_from_inspector,
    );
    reg.then(
        "switching the transform pivot updates the handle anchor and the Setup Inspector arranges the parts into a two-dimensional grid",
        then_verify_pivot_and_grid,
    );

    reg.when(
        "I capture a shaded 3D viewport snapshot with the 3D transform handle and live movement readout visible",
        when_capture_gizmo_viewport,
    );
    reg.then(
        "the captured 3D viewport snapshot renders all axial, planar, and rotation handles alongside the live movement readout without visual corruption",
        then_verify_gizmo_viewport_capture,
    );

    // ── Feature 2: drawing_group_scaling_ui.feature ──
    reg.given(
        "a DXF or SVG multi-shape vector drawing ready to import",
        given_vector_drawing_ready_to_import,
    );
    reg.when(
        "I open the 2D vector import dialog and adjust uniform group scale and origin centering",
        when_open_and_adjust_vector_import_modal,
    );
    reg.then(
        "the 2D vector import dialog updates the preview dimensions accurately before committing the sketch",
        then_verify_vector_import_preview,
    );

    reg.given(
        "the workspace contains a pure-2D sketch with an imported multi-shape vector drawing",
        given_workspace_pure2d_sketch,
    );
    reg.when(
        "I scale, move, and rotate the imported sketch layer using the Sketch Inspector group transform controls",
        when_transform_via_sketch_inspector,
    );
    reg.then(
        "the Sketch Inspector group transform controls update the entire imported sketch layer and revert cleanly with undo",
        then_verify_sketch_inspector_transform_and_undo,
    );

    reg.when(
        "I inspect the 2D vector import dialog and the Sketch Inspector group transform controls",
        when_inspect_ui_stability,
    );
    reg.then(
        "both the 2D vector import dialog and Sketch Inspector group transform controls maintain stable layout with zero missing glyphs",
        then_verify_ui_stability,
    );
}

fn run_p46_gui(world: &mut BddWorld, req: P46GuiRequest) -> Result<P46GuiOutcome, StepError> {
    world.require_gui("p46_gui")?;
    let ctx = world
        .gui_state
        .app_ctx
        .as_ref()
        .ok_or_else(|| StepError::MissingState("gui_state.app_ctx".into()))?
        .clone();
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("gui_state.app".into()))?;
    let out = world.driver.p46_gui_execute(app, &ctx, req)?;
    world.mark_driver_exercised();
    Ok(out)
}

fn when_p46_undo(world: &mut BddWorld) -> Result<(), StepError> {
    let out = run_p46_gui(world, P46GuiRequest::Undo)?;
    world.p46.gui_undo_outcome = Some(out);
    Ok(())
}

// ── Feature 1 ────────────────────────────────────────────────────────────────────────────────────

fn when_activate_and_switch_gizmo(world: &mut BddWorld) -> Result<(), StepError> {
    let P46GuiOutcome::GizmoToggleAndEscape {
        activated_translate,
        activated_rotate,
        dismissed_on_escape,
    } = run_p46_gui(world, P46GuiRequest::GizmoToggleAndEscape)?
    else {
        return Err(StepError::Execution("expected GizmoToggleAndEscape".into()));
    };
    world.p46.gui_toggle_outcome =
        Some((activated_translate, activated_rotate, dismissed_on_escape));
    Ok(())
}

fn when_escape_already_handled(_world: &mut BddWorld) -> Result<(), StepError> {
    // Executed atomically inside `GizmoToggleAndEscape` shortcut sequence (`G` -> `R` -> `Esc`).
    Ok(())
}

pub(crate) fn verify_gizmo_toggle_and_escape(
    outcome: Option<(bool, bool, bool)>,
) -> Result<(), StepError> {
    let Some((t, r, e)) = outcome else {
        return Err(StepError::MissingState("gui_toggle_outcome".into()));
    };
    if !t || !r || !e {
        return Err(StepError::Assertion(format!(
            "gizmo shortcut sequence failed: translate={t}, rotate={r}, escape_dismissed={e}"
        )));
    }
    Ok(())
}

fn then_verify_gizmo_toggle_and_escape(world: &mut BddWorld) -> Result<(), StepError> {
    verify_gizmo_toggle_and_escape(world.p46.gui_toggle_outcome)
}

fn given_workspace_placed_part_gizmo_active(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = run_p46_gui(
        world,
        P46GuiRequest::SeedWorkspace(P46GuiSeedKind::SingleModelSetup {
            activate_gizmo: true,
        }),
    )?;
    Ok(())
}

fn when_drag_snapped_handles(world: &mut BddWorld) -> Result<(), StepError> {
    let snap = world.rng.f64_step("p46_gizmo_snap", 1.0, 5.0, 1.0);
    world.p46.gui_drag_snap_step = snap;
    let P46GuiOutcome::GizmoDragSnappedHandles {
        pre_drag_translate,
        post_axial_translate,
        post_planar_xz_translate,
        post_planar_yz_translate,
    } = run_p46_gui(
        world,
        P46GuiRequest::GizmoDragSnappedHandles { snap_step_mm: snap },
    )?
    else {
        return Err(StepError::Execution(
            "expected GizmoDragSnappedHandles".into(),
        ));
    };
    world.p46.gui_drag_outcome = Some([
        pre_drag_translate,
        post_axial_translate,
        post_planar_xz_translate,
        post_planar_yz_translate,
    ]);
    world.gui_state.inspectors_modals.undo_hook = Some(when_p46_undo);
    Ok(())
}

pub(crate) fn verify_snapped_drag_and_undo(
    drag: Option<[[f64; 3]; 4]>,
    undo: Option<&P46GuiOutcome>,
    snap_step_mm: f64,
) -> Result<(), StepError> {
    let Some([pre, axial, xz, yz]) = drag else {
        return Err(StepError::MissingState("gui_drag_outcome".into()));
    };
    if (axial[0] - pre[0]).abs() < snap_step_mm - GUI_TOL {
        return Err(StepError::Assertion(format!(
            "axial X drag did not move by snapped increment: pre={pre:?}, axial={axial:?}"
        )));
    }
    if (xz[2] - axial[2]).abs() < snap_step_mm - GUI_TOL {
        return Err(StepError::Assertion(format!(
            "planar XZ drag did not move on Z: axial={axial:?}, xz={xz:?}"
        )));
    }
    if (yz[1] - xz[1]).abs() < snap_step_mm - GUI_TOL {
        return Err(StepError::Assertion(format!(
            "planar YZ drag did not move on Y: xz={xz:?}, yz={yz:?}"
        )));
    }
    let Some(P46GuiOutcome::UndoRestored {
        part_translate: Some(restored),
        ..
    }) = undo
    else {
        return Err(StepError::MissingState(
            "undo_restored part_translate".into(),
        ));
    };
    for k in 0..3 {
        if (restored[k] - pre[k]).abs() > GUI_TOL {
            return Err(StepError::Assertion(format!(
                "undo did not restore axis {k}: pre={pre:?}, restored={restored:?}"
            )));
        }
    }
    Ok(())
}

fn then_verify_snapped_drag_and_undo(world: &mut BddWorld) -> Result<(), StepError> {
    verify_snapped_drag_and_undo(
        world.p46.gui_drag_outcome,
        world.p46.gui_undo_outcome.as_ref(),
        world.p46.gui_drag_snap_step,
    )
}

fn when_switch_pivot_modes(world: &mut BddWorld) -> Result<(), StepError> {
    let gap_mm = world.rng.f64_step("p46_gui_grid_gap", 4.0, 10.0, 2.0);
    let out = run_p46_gui(
        world,
        P46GuiRequest::GizmoPivotSwitchAndGridArrange {
            gap_mm,
            max_row_width_mm: 65.0,
        },
    )?;
    world.p46.gui_pivot_grid_outcome = Some(out);
    Ok(())
}

fn when_arrange_grid_from_inspector(_world: &mut BddWorld) -> Result<(), StepError> {
    // Executed in `GizmoPivotSwitchAndGridArrange` alongside pivot updates.
    Ok(())
}

pub(crate) fn verify_pivot_and_grid(outcome: Option<&P46GuiOutcome>) -> Result<(), StepError> {
    let Some(P46GuiOutcome::GizmoPivotSwitchAndGridArrange {
        pivot_part_center,
        pivot_bottom_center,
        pivot_wcs_origin,
        grid_part_bounds,
        grid_row_count,
    }) = outcome
    else {
        return Err(StepError::MissingState("gui_pivot_grid_outcome".into()));
    };
    if (pivot_part_center[2] - pivot_bottom_center[2]).abs() < 1.0 {
        return Err(StepError::Assertion(format!(
            "PartCenter Z ({:.2}) should differ from BottomCenter Z ({:.2})",
            pivot_part_center[2], pivot_bottom_center[2]
        )));
    }
    if pivot_wcs_origin.iter().any(|v| v.abs() > 1e-6) {
        return Err(StepError::Assertion(format!(
            "WcsOrigin pivot should be [0,0,0], got {pivot_wcs_origin:?}"
        )));
    }
    if *grid_row_count < 2 || grid_part_bounds.len() < 2 {
        return Err(StepError::Assertion(format!(
            "expected wrapped 2D grid (>= 2 rows, >= 2 parts), got rows={grid_row_count}, parts={}",
            grid_part_bounds.len()
        )));
    }
    let min_y = grid_part_bounds
        .iter()
        .map(|p| 0.5 * (p.min_mm[1] + p.max_mm[1]))
        .fold(f64::INFINITY, f64::min);
    let max_y = grid_part_bounds
        .iter()
        .map(|p| 0.5 * (p.min_mm[1] + p.max_mm[1]))
        .fold(f64::NEG_INFINITY, f64::max);
    if (max_y - min_y) <= 1.0 {
        return Err(StepError::Assertion(format!(
            "2D grid must span multiple Y rows, got Y center span {:.3} mm",
            max_y - min_y
        )));
    }
    Ok(())
}

fn then_verify_pivot_and_grid(world: &mut BddWorld) -> Result<(), StepError> {
    verify_pivot_and_grid(world.p46.gui_pivot_grid_outcome.as_ref())
}

fn when_capture_gizmo_viewport(world: &mut BddWorld) -> Result<(), StepError> {
    let out = run_p46_gui(world, P46GuiRequest::GizmoViewportCapture)?;
    world.p46.gui_viewport_capture = Some(out);
    Ok(())
}

pub(crate) fn verify_gizmo_viewport_capture(
    outcome: Option<&P46GuiOutcome>,
) -> Result<(), StepError> {
    let Some(P46GuiOutcome::GizmoViewportCapture {
        png_len,
        width,
        height,
        non_bg_pixels,
        unique_colors,
        delta_vs_baseline_pixels,
        occluded_center_gizmo_pixels,
        inspector_gizmo_controls_unclipped,
        hud_readout_present,
    }) = outcome
    else {
        return Err(StepError::MissingState("gui_viewport_capture".into()));
    };
    if *png_len == 0 || *width == 0 || *height == 0 {
        return Err(StepError::Assertion("empty viewport PNG".into()));
    }
    if *non_bg_pixels < 100 || *unique_colors < 3 || *delta_vs_baseline_pixels == 0 {
        return Err(StepError::Assertion(format!(
            "viewport render appears blank or missing gizmo delta: non_bg={non_bg_pixels}, colors={unique_colors}, delta={delta_vs_baseline_pixels}"
        )));
    }
    if *occluded_center_gizmo_pixels < 10 {
        return Err(StepError::Assertion(format!(
            "3D gizmo not visible through occluding solid part center: occluded_center_gizmo_pixels={occluded_center_gizmo_pixels}"
        )));
    }
    if !*inspector_gizmo_controls_unclipped {
        return Err(StepError::Assertion(
            "3D gizmo controls clipped or missing in Setup Inspector".into(),
        ));
    }
    if !*hud_readout_present {
        return Err(StepError::Assertion(
            "expected live gizmo drag HUD readout text".into(),
        ));
    }
    Ok(())
}

fn then_verify_gizmo_viewport_capture(world: &mut BddWorld) -> Result<(), StepError> {
    verify_gizmo_viewport_capture(world.p46.gui_viewport_capture.as_ref())
}

// ── Feature 2 ────────────────────────────────────────────────────────────────────────────────────

fn given_vector_drawing_ready_to_import(world: &mut BddWorld) -> Result<(), StepError> {
    let path = write_temp_multishape_svg(world)?;
    world.p46.vector_file_path = Some(path);
    Ok(())
}

fn when_open_and_adjust_vector_import_modal(world: &mut BddWorld) -> Result<(), StepError> {
    let scale = world.rng.f64_step("p46_gui_imp_scale", 1.5, 2.5, 0.5);
    world.p46.gui_import_scale = scale;
    let vector_path = world
        .p46
        .vector_file_path
        .clone()
        .ok_or_else(|| StepError::MissingState("vector_file_path".into()))?;
    let out = run_p46_gui(
        world,
        P46GuiRequest::VectorImportPreview {
            vector_path,
            uniform_scale: scale,
            center_at_origin: true,
        },
    )?;
    world.p46.gui_import_preview = Some(out);
    Ok(())
}

pub(crate) fn verify_vector_import_preview(
    outcome: Option<&P46GuiOutcome>,
    scale: f64,
) -> Result<(), StepError> {
    let Some(P46GuiOutcome::VectorImportPreview {
        base_dims_mm,
        scaled_dims_mm,
        centered_bbox_center,
    }) = outcome
    else {
        return Err(StepError::MissingState("gui_import_preview".into()));
    };
    if (scaled_dims_mm.0 - base_dims_mm.0 * scale).abs() > GUI_TOL
        || (scaled_dims_mm.1 - base_dims_mm.1 * scale).abs() > GUI_TOL
    {
        return Err(StepError::Assertion(format!(
            "preview dims {:?} != base {:?} * {scale}",
            scaled_dims_mm, base_dims_mm
        )));
    }
    if centered_bbox_center[0].abs() > GUI_TOL || centered_bbox_center[1].abs() > GUI_TOL {
        return Err(StepError::Assertion(format!(
            "expected centered preview at (0,0), got {centered_bbox_center:?}"
        )));
    }
    Ok(())
}

fn then_verify_vector_import_preview(world: &mut BddWorld) -> Result<(), StepError> {
    verify_vector_import_preview(
        world.p46.gui_import_preview.as_ref(),
        world.p46.gui_import_scale,
    )
}

fn given_workspace_pure2d_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = run_p46_gui(
        world,
        P46GuiRequest::SeedWorkspace(P46GuiSeedKind::Pure2dSketchWithOp),
    )?;
    Ok(())
}

fn when_transform_via_sketch_inspector(world: &mut BddWorld) -> Result<(), StepError> {
    let scale = world.rng.f64_step("p46_gui_sk_scale", 1.5, 2.5, 0.5);
    let dx_mm = world.rng.f64_step("p46_gui_sk_dx", 5.0, 20.0, 5.0);
    let dy_mm = world.rng.f64_step("p46_gui_sk_dy", 5.0, 20.0, 5.0);
    let rotation_deg = world.rng.f64_step("p46_gui_sk_rot", 15.0, 45.0, 15.0);
    world.p46.gui_sketch_scale = scale;
    let out = run_p46_gui(
        world,
        P46GuiRequest::SketchInspectorGroupTransform {
            scale,
            dx_mm,
            dy_mm,
            rotation_deg,
        },
    )?;
    world.p46.gui_sketch_transform = Some(out);
    world.gui_state.inspectors_modals.undo_hook = Some(when_p46_undo);
    Ok(())
}

pub(crate) fn verify_sketch_inspector_transform_and_undo(
    xf: Option<&P46GuiOutcome>,
    undo: Option<&P46GuiOutcome>,
) -> Result<(), StepError> {
    let Some(P46GuiOutcome::SketchInspectorGroupTransform {
        pre_bbox_min,
        pre_bbox_max,
        post_bbox_min,
        post_bbox_max,
        dependent_op_dirty,
    }) = xf
    else {
        return Err(StepError::MissingState("gui_sketch_transform".into()));
    };
    if !*dependent_op_dirty {
        return Err(StepError::Assertion(
            "expected dependent CAM operation marked dirty after sketch layer transform".into(),
        ));
    }
    if pre_bbox_min == post_bbox_min && pre_bbox_max == post_bbox_max {
        return Err(StepError::Assertion(
            "sketch bounding box did not change after group transform".into(),
        ));
    }
    let Some(P46GuiOutcome::UndoRestored {
        sketch_bbox_min: Some(u_min),
        sketch_bbox_max: Some(u_max),
        ..
    }) = undo
    else {
        return Err(StepError::MissingState("undo_restored sketch bbox".into()));
    };
    for k in 0..2 {
        if (u_min[k] - pre_bbox_min[k]).abs() > GUI_TOL
            || (u_max[k] - pre_bbox_max[k]).abs() > GUI_TOL
        {
            return Err(StepError::Assertion(format!(
                "undo did not restore sketch bbox: pre=({pre_bbox_min:?},{pre_bbox_max:?}), undo=({u_min:?},{u_max:?})"
            )));
        }
    }
    Ok(())
}

fn then_verify_sketch_inspector_transform_and_undo(world: &mut BddWorld) -> Result<(), StepError> {
    verify_sketch_inspector_transform_and_undo(
        world.p46.gui_sketch_transform.as_ref(),
        world.p46.gui_undo_outcome.as_ref(),
    )
}

fn when_inspect_ui_stability(world: &mut BddWorld) -> Result<(), StepError> {
    let vector_path = write_temp_multishape_svg(world)?;
    let out = run_p46_gui(world, P46GuiRequest::InspectUiStability { vector_path })?;
    world.p46.gui_stability = Some(out);
    Ok(())
}

pub(crate) fn verify_ui_stability(outcome: Option<&P46GuiOutcome>) -> Result<(), StepError> {
    let Some(P46GuiOutcome::UiStability {
        import_modal_stability,
        sketch_inspector_texts,
        exotic_glyph_violations,
    }) = outcome
    else {
        return Err(StepError::MissingState("gui_stability".into()));
    };
    if import_modal_stability.max_width_drift_px > 1.0
        || import_modal_stability.max_height_drift_px > 1.0
    {
        return Err(StepError::Assertion(format!(
            "2D import modal drifted: dw={:.2}, dh={:.2}",
            import_modal_stability.max_width_drift_px, import_modal_stability.max_height_drift_px
        )));
    }
    if sketch_inspector_texts.is_empty() {
        return Err(StepError::Assertion(
            "Sketch Inspector rendered zero texts".into(),
        ));
    }
    if !exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "exotic glyph violations: {exotic_glyph_violations:?}"
        )));
    }
    Ok(())
}

fn then_verify_ui_stability(world: &mut BddWorld) -> Result<(), StepError> {
    verify_ui_stability(world.p46.gui_stability.as_ref())
}
