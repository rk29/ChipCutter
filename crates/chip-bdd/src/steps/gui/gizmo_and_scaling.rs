//! Phase 46 (`p46-m5`) `@gui` BDD steps for:
//! - `behavior/gui/viewport_transform_gizmo_and_placement.feature` (4 scenarios)
//! - `behavior/gui/drawing_group_scaling_ui.feature` (3 scenarios)
//!
//! Routes 100% through `world.driver.part_placement_gui_execute(...)` (returns `NotApplicableToDriver`
//! on `CLI` and `MCP` drivers).

use crate::{
    driver::part_placement_types::{
        P46GuiSeedKind, PartPlacementGuiOutcome, PartPlacementGuiRequest,
    },
    registry::{StepError, StepRegistry},
    steps::{params::GizmoDragHandleParam, sketches_group_transforms::write_temp_multishape_svg},
    template::StepArgs,
    world::BddWorld,
};

const GUI_TOL: f64 = 0.08;

pub fn register(reg: &mut StepRegistry) {
    // ── Feature 1: viewport_transform_gizmo_and_placement.feature ──
    reg.when(
        "I activate the 3D transform handle in Translate mode",
        when_activate_gizmo_translate,
    );
    reg.when(
        "I switch the 3D transform handle to Rotate mode",
        when_switch_gizmo_rotate,
    );
    reg.when(
        "I press Escape to dismiss the 3D transform handle",
        when_press_escape_to_dismiss_gizmo,
    );
    reg.then(
        "the 3D transform handle is active in Translate mode",
        then_verify_gizmo_active_translate,
    );
    reg.then(
        "the 3D transform handle is active in Rotate mode",
        then_verify_gizmo_active_rotate,
    );
    reg.then(
        "the 3D transform handle is inactive",
        then_verify_gizmo_inactive,
    );

    reg.given(
        "the workspace contains a placed part with the 3D transform handle active",
        given_workspace_placed_part_gizmo_active,
    );
    reg.given_param(
        "the {handle:GizmoDragHandleParam} handle on the 3D transform handle has been dragged with snapping enabled",
        when_drag_single_snapped_handle,
    );
    reg.when_param(
        "I drag the {handle:GizmoDragHandleParam} handle on the 3D transform handle with snapping enabled",
        when_drag_single_snapped_handle,
    );
    reg.then_param(
        "dragging the {handle:GizmoDragHandleParam} handle moves the part by integer multiples of the snap step",
        then_verify_single_snapped_drag,
    );
    reg.then(
        "undo restores the pre-drag part coordinates in a single undo step",
        then_verify_snapped_drag_undo_only,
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
        "switching the transform pivot updates the handle anchor to distinct part-center, bottom-center, and origin coordinates",
        then_verify_pivot_only,
    );
    reg.then(
        "the Setup Inspector arranges the parts into a multi-row two-dimensional grid",
        then_verify_grid_only,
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
    reg.when_template(
        "I open the 2D vector import dialog and apply uniform scale {scale:VarNum} with origin centering",
        when_open_and_adjust_vector_import_modal,
    );
    reg.then_template(
        "the 2D vector import dialog scales preview dimensions by {scale:VarNum} and centers bounds at origin before committing",
        then_verify_vector_import_preview,
    );

    reg.given(
        "the workspace contains a pure-2D sketch with an imported multi-shape vector drawing",
        given_workspace_pure2d_sketch,
    );
    reg.given(
        "the imported sketch layer has been scaled, moved, and rotated in the Sketch Inspector",
        when_transform_via_sketch_inspector,
    );
    reg.when(
        "I click Center at Origin in the Sketch Inspector group transform controls",
        when_center_sketch_at_origin,
    );
    reg.then(
        "the imported sketch layer bounding box is centered at origin",
        then_verify_sketch_centered_at_origin,
    );
    reg.when(
        "I scale, move, and rotate the imported sketch layer using the Sketch Inspector group transform controls",
        when_transform_via_sketch_inspector,
    );
    reg.then(
        "the Sketch Inspector group transform updates the sketch layer bounding box",
        then_verify_sketch_inspector_bbox_updated,
    );
    reg.then(
        "dependent operations are marked out of date",
        then_verify_sketch_dependent_ops_dirty,
    );
    reg.then(
        "undo restores the pre-transform sketch layer bounding box",
        then_verify_sketch_inspector_undo_only,
    );

    reg.when(
        "I inspect the 2D vector import dialog for layout stability",
        when_inspect_ui_stability,
    );
    reg.when(
        "I inspect the Sketch Inspector group transform controls for layout stability",
        when_inspect_ui_stability,
    );
    reg.then(
        "the 2D vector import dialog maintains layout drift within 1 px and zero missing glyphs",
        then_verify_vector_import_dialog_stability,
    );
    reg.then(
        "the Sketch Inspector group transform controls render Layer Bounds with zero missing glyphs",
        then_verify_sketch_inspector_stability,
    );
}

fn run_p46_gui(
    world: &mut BddWorld,
    req: PartPlacementGuiRequest,
) -> Result<PartPlacementGuiOutcome, StepError> {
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
    let out = world.driver.part_placement_gui_execute(app, &ctx, req)?;
    world.mark_driver_exercised();
    Ok(out)
}

fn when_p46_undo(world: &mut BddWorld) -> Result<(), StepError> {
    let out = run_p46_gui(world, PartPlacementGuiRequest::Undo)?;
    world.part_placement.gui_undo_outcome = Some(out);
    Ok(())
}

// ── Feature 1 ────────────────────────────────────────────────────────────────────────────────────

fn when_activate_gizmo_translate(world: &mut BddWorld) -> Result<(), StepError> {
    let out = run_p46_gui(world, PartPlacementGuiRequest::GizmoActivateTranslate)?;
    world.part_placement.gui_gizmo_mode_outcome = Some(out);
    Ok(())
}

fn when_switch_gizmo_rotate(world: &mut BddWorld) -> Result<(), StepError> {
    let out = run_p46_gui(world, PartPlacementGuiRequest::GizmoSwitchToRotate)?;
    world.part_placement.gui_gizmo_mode_outcome = Some(out);
    Ok(())
}

fn when_press_escape_to_dismiss_gizmo(world: &mut BddWorld) -> Result<(), StepError> {
    let out = run_p46_gui(world, PartPlacementGuiRequest::GizmoDismissWithEscape)?;
    world.part_placement.gui_gizmo_mode_outcome = Some(out);
    Ok(())
}

pub(crate) fn verify_gizmo_mode_state(
    outcome: Option<&PartPlacementGuiOutcome>,
    expect_enabled: bool,
    expect_translate: bool,
    expect_rotate: bool,
) -> Result<(), StepError> {
    let Some(PartPlacementGuiOutcome::GizmoModeState {
        enabled,
        is_translate,
        is_rotate,
    }) = outcome
    else {
        return Err(StepError::MissingState("gui_gizmo_mode_outcome".into()));
    };
    if *enabled != expect_enabled
        || (expect_enabled && (*is_translate != expect_translate || *is_rotate != expect_rotate))
    {
        return Err(StepError::Assertion(format!(
            "gizmo current state mismatch: got enabled={enabled} translate={is_translate} rotate={is_rotate}, expected enabled={expect_enabled} translate={expect_translate} rotate={expect_rotate}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn verify_gizmo_toggle_and_escape(
    activated: Option<(bool, bool)>,
    dismissed: Option<bool>,
) -> Result<(), StepError> {
    let Some((t, r)) = activated else {
        return Err(StepError::MissingState("gui_activated_outcome".into()));
    };
    let Some(e) = dismissed else {
        return Err(StepError::MissingState("gui_dismissed_outcome".into()));
    };
    if !t || !r || !e {
        return Err(StepError::Assertion(format!(
            "gizmo shortcut sequence failed: translate={t}, rotate={r}, escape_dismissed={e}"
        )));
    }
    Ok(())
}

fn then_verify_gizmo_active_translate(world: &mut BddWorld) -> Result<(), StepError> {
    verify_gizmo_mode_state(
        world.part_placement.gui_gizmo_mode_outcome.as_ref(),
        true,
        true,
        false,
    )
}

fn then_verify_gizmo_active_rotate(world: &mut BddWorld) -> Result<(), StepError> {
    verify_gizmo_mode_state(
        world.part_placement.gui_gizmo_mode_outcome.as_ref(),
        true,
        false,
        true,
    )
}

fn then_verify_gizmo_inactive(world: &mut BddWorld) -> Result<(), StepError> {
    verify_gizmo_mode_state(
        world.part_placement.gui_gizmo_mode_outcome.as_ref(),
        false,
        false,
        false,
    )
}

fn given_workspace_placed_part_gizmo_active(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = run_p46_gui(
        world,
        PartPlacementGuiRequest::SeedWorkspace(P46GuiSeedKind::SingleModelSetup {
            activate_gizmo: true,
        }),
    )?;
    Ok(())
}

fn when_drag_single_snapped_handle(
    world: &mut BddWorld,
    handle: GizmoDragHandleParam,
) -> Result<(), StepError> {
    let snap = world.rng.f64_step("p46_gizmo_snap", 1.0, 5.0, 1.0);
    world.part_placement.gui_drag_snap_step = snap;
    let out = run_p46_gui(
        world,
        PartPlacementGuiRequest::GizmoDragSingleHandle {
            handle,
            snap_step_mm: snap,
        },
    )?;
    world.part_placement.gui_drag_outcome = Some(out);
    world.gui_state.inspectors_modals.undo_hook = Some(when_p46_undo);
    Ok(())
}

fn is_snapped_multiple(delta: f64, snap_step_mm: f64) -> bool {
    let steps = (delta / snap_step_mm).round();
    (delta - steps * snap_step_mm).abs() <= GUI_TOL
}

pub(crate) fn verify_single_snapped_drag(
    drag: Option<&PartPlacementGuiOutcome>,
    expected_handle: GizmoDragHandleParam,
    snap_step_mm: f64,
) -> Result<(), StepError> {
    let Some(PartPlacementGuiOutcome::GizmoSingleDrag {
        handle,
        pre_drag_translate: pre,
        post_drag_translate: post,
    }) = drag
    else {
        return Err(StepError::MissingState("gui_drag_outcome".into()));
    };
    if *handle != expected_handle {
        return Err(StepError::Assertion(format!(
            "dragged handle mismatch: expected {expected_handle:?}, got {handle:?}"
        )));
    }
    match expected_handle {
        GizmoDragHandleParam::AxialX => {
            let dx = post[0] - pre[0];
            if dx.abs() < snap_step_mm - GUI_TOL || !is_snapped_multiple(dx, snap_step_mm) {
                return Err(StepError::Assertion(format!(
                    "axial X drag did not move by snapped increment ({snap_step_mm} mm): pre={pre:?}, post={post:?}"
                )));
            }
        }
        GizmoDragHandleParam::PlanarXz => {
            let dx = post[0] - pre[0];
            let dz = post[2] - pre[2];
            if dz.abs() < snap_step_mm - GUI_TOL
                || !is_snapped_multiple(dx, snap_step_mm)
                || !is_snapped_multiple(dz, snap_step_mm)
            {
                return Err(StepError::Assertion(format!(
                    "planar XZ drag did not move by snapped increment on XZ: pre={pre:?}, post={post:?}"
                )));
            }
        }
        GizmoDragHandleParam::PlanarYz => {
            let dy = post[1] - pre[1];
            let dz = post[2] - pre[2];
            if dy.abs() < snap_step_mm - GUI_TOL
                || !is_snapped_multiple(dy, snap_step_mm)
                || !is_snapped_multiple(dz, snap_step_mm)
            {
                return Err(StepError::Assertion(format!(
                    "planar YZ drag did not move by snapped increment on YZ: pre={pre:?}, post={post:?}"
                )));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn verify_snapped_drag_only(
    drag: Option<&PartPlacementGuiOutcome>,
    snap_step_mm: f64,
) -> Result<(), StepError> {
    let Some(PartPlacementGuiOutcome::GizmoDragSnappedHandles {
        pre_drag_translate: pre,
        post_axial_translate: axial,
        post_planar_xz_translate: xz,
        post_planar_yz_translate: yz,
        axial_undo_restored,
        planar_xz_undo_restored,
    }) = drag
    else {
        return Err(StepError::MissingState("gui_drag_outcome".into()));
    };
    let dx_axial = axial[0] - pre[0];
    if dx_axial.abs() < snap_step_mm - GUI_TOL || !is_snapped_multiple(dx_axial, snap_step_mm) {
        return Err(StepError::Assertion(format!(
            "axial X drag did not move by snapped increment ({snap_step_mm} mm): pre={pre:?}, axial={axial:?}"
        )));
    }
    let dx_xz = xz[0] - pre[0];
    let dz_xz = xz[2] - pre[2];
    if dz_xz.abs() < snap_step_mm - GUI_TOL
        || !is_snapped_multiple(dx_xz, snap_step_mm)
        || !is_snapped_multiple(dz_xz, snap_step_mm)
    {
        return Err(StepError::Assertion(format!(
            "planar XZ drag did not move by snapped increment on XZ: pre={pre:?}, xz={xz:?}"
        )));
    }
    let dy_yz = yz[1] - pre[1];
    let dz_yz = yz[2] - pre[2];
    if dy_yz.abs() < snap_step_mm - GUI_TOL
        || !is_snapped_multiple(dy_yz, snap_step_mm)
        || !is_snapped_multiple(dz_yz, snap_step_mm)
    {
        return Err(StepError::Assertion(format!(
            "planar YZ drag did not move by snapped increment on YZ: pre={pre:?}, yz={yz:?}"
        )));
    }
    if !*axial_undo_restored || !*planar_xz_undo_restored {
        return Err(StepError::Assertion(format!(
            "atomic single-step undo failed on prior gizmo drags: axial={axial_undo_restored}, xz={planar_xz_undo_restored}"
        )));
    }
    Ok(())
}

pub(crate) fn verify_snapped_drag_undo_only(
    drag: Option<&PartPlacementGuiOutcome>,
    undo: Option<&PartPlacementGuiOutcome>,
) -> Result<(), StepError> {
    let pre = match drag {
        Some(PartPlacementGuiOutcome::GizmoSingleDrag {
            pre_drag_translate, ..
        }) => *pre_drag_translate,
        #[cfg(test)]
        Some(PartPlacementGuiOutcome::GizmoDragSnappedHandles {
            pre_drag_translate, ..
        }) => *pre_drag_translate,
        _ => return Err(StepError::MissingState("gui_drag_outcome".into())),
    };
    let Some(PartPlacementGuiOutcome::UndoRestored {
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

#[cfg(test)]
pub(crate) fn verify_snapped_drag_and_undo(
    drag: Option<&PartPlacementGuiOutcome>,
    undo: Option<&PartPlacementGuiOutcome>,
    snap_step_mm: f64,
) -> Result<(), StepError> {
    verify_snapped_drag_only(drag, snap_step_mm)?;
    verify_snapped_drag_undo_only(drag, undo)
}

fn then_verify_single_snapped_drag(
    world: &mut BddWorld,
    handle: GizmoDragHandleParam,
) -> Result<(), StepError> {
    verify_single_snapped_drag(
        world.part_placement.gui_drag_outcome.as_ref(),
        handle,
        world.part_placement.gui_drag_snap_step,
    )
}

fn then_verify_snapped_drag_undo_only(world: &mut BddWorld) -> Result<(), StepError> {
    verify_snapped_drag_undo_only(
        world.part_placement.gui_drag_outcome.as_ref(),
        world.part_placement.gui_undo_outcome.as_ref(),
    )
}

fn when_switch_pivot_modes(world: &mut BddWorld) -> Result<(), StepError> {
    let out = run_p46_gui(world, PartPlacementGuiRequest::GizmoSwitchPivotModes)?;
    world.part_placement.gui_pivot_outcome = Some(out);
    Ok(())
}

fn when_arrange_grid_from_inspector(world: &mut BddWorld) -> Result<(), StepError> {
    let out = run_p46_gui(world, PartPlacementGuiRequest::InspectorArrangeGrid)?;
    world.part_placement.gui_grid_outcome = Some(out);
    Ok(())
}

pub(crate) fn verify_pivot_only(
    pivot_outcome: Option<&PartPlacementGuiOutcome>,
) -> Result<(), StepError> {
    let Some(PartPlacementGuiOutcome::GizmoPivotSwitched {
        pivot_part_center,
        pivot_bottom_center,
        pivot_wcs_origin,
    }) = pivot_outcome
    else {
        return Err(StepError::MissingState("gui_pivot_outcome".into()));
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
    Ok(())
}

pub(crate) fn verify_grid_only(
    grid_outcome: Option<&PartPlacementGuiOutcome>,
) -> Result<(), StepError> {
    let Some(PartPlacementGuiOutcome::InspectorGridArranged {
        grid_part_bounds,
        grid_row_count,
    }) = grid_outcome
    else {
        return Err(StepError::MissingState("gui_grid_outcome".into()));
    };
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

#[cfg(test)]
pub(crate) fn verify_pivot_and_grid(
    pivot_outcome: Option<&PartPlacementGuiOutcome>,
    grid_outcome: Option<&PartPlacementGuiOutcome>,
) -> Result<(), StepError> {
    verify_pivot_only(pivot_outcome)?;
    verify_grid_only(grid_outcome)
}

fn then_verify_pivot_only(world: &mut BddWorld) -> Result<(), StepError> {
    verify_pivot_only(world.part_placement.gui_pivot_outcome.as_ref())
}

fn then_verify_grid_only(world: &mut BddWorld) -> Result<(), StepError> {
    verify_grid_only(world.part_placement.gui_grid_outcome.as_ref())
}

fn when_capture_gizmo_viewport(world: &mut BddWorld) -> Result<(), StepError> {
    let out = run_p46_gui(world, PartPlacementGuiRequest::GizmoViewportCapture)?;
    world.part_placement.gui_viewport_capture = Some(out);
    Ok(())
}

pub(crate) fn verify_gizmo_viewport_capture(
    outcome: Option<&PartPlacementGuiOutcome>,
) -> Result<(), StepError> {
    let Some(PartPlacementGuiOutcome::GizmoViewportCapture {
        png_len,
        width,
        height,
        non_bg_pixels,
        unique_colors,
        delta_vs_baseline_pixels,
        rotate_delta_vs_baseline_pixels,
        rotate_vs_translate_delta_pixels,
        occluded_center_gizmo_pixels,
        inspector_gizmo_controls_unclipped,
        hud_readout_present,
        hud_rendered_texts_matched,
    }) = outcome
    else {
        return Err(StepError::MissingState("gui_viewport_capture".into()));
    };
    if *png_len == 0 || *width == 0 || *height == 0 {
        return Err(StepError::Assertion("empty viewport PNG".into()));
    }
    if *non_bg_pixels < 100 || *unique_colors < 3 || *delta_vs_baseline_pixels == 0 {
        return Err(StepError::Assertion(format!(
            "viewport render appears blank or missing Translate gizmo delta: non_bg={non_bg_pixels}, colors={unique_colors}, delta={delta_vs_baseline_pixels}"
        )));
    }
    if *rotate_delta_vs_baseline_pixels == 0 || *rotate_vs_translate_delta_pixels == 0 {
        return Err(StepError::Assertion(format!(
            "Rotate gizmo rings missing or identical to Translate capture: rot_vs_base={rotate_delta_vs_baseline_pixels}, rot_vs_trans={rotate_vs_translate_delta_pixels}"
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
    if !*hud_readout_present || !*hud_rendered_texts_matched {
        return Err(StepError::Assertion(format!(
            "expected live gizmo drag HUD readout rendered in viewport overlay: present={hud_readout_present}, rendered={hud_rendered_texts_matched}"
        )));
    }
    Ok(())
}

fn then_verify_gizmo_viewport_capture(world: &mut BddWorld) -> Result<(), StepError> {
    verify_gizmo_viewport_capture(world.part_placement.gui_viewport_capture.as_ref())
}

// ── Feature 2 ────────────────────────────────────────────────────────────────────────────────────

fn given_vector_drawing_ready_to_import(world: &mut BddWorld) -> Result<(), StepError> {
    let path = write_temp_multishape_svg(world)?;
    world.part_placement.vector_file_path = Some(path);
    Ok(())
}

fn when_open_and_adjust_vector_import_modal(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let scale = args.var_num("scale")?;
    world.part_placement.gui_import_scale = scale;
    let vector_path = world
        .part_placement
        .vector_file_path
        .clone()
        .ok_or_else(|| StepError::MissingState("vector_file_path".into()))?;
    let out = run_p46_gui(
        world,
        PartPlacementGuiRequest::VectorImportPreview {
            vector_path,
            uniform_scale: scale,
            center_at_origin: true,
        },
    )?;
    if let PartPlacementGuiOutcome::VectorImportPreview {
        base_dims_mm,
        scaled_dims_mm,
        centered_bbox_center,
        ..
    } = &out
    {
        world.record_observation(
            "vector_import_preview_dims",
            format!(
                "base=({:.2},{:.2}) scaled=({:.2},{:.2}) center=({:.2},{:.2})",
                base_dims_mm.0,
                base_dims_mm.1,
                scaled_dims_mm.0,
                scaled_dims_mm.1,
                centered_bbox_center[0],
                centered_bbox_center[1]
            ),
        );
    }
    world.part_placement.gui_import_preview = Some(out);
    Ok(())
}

pub(crate) fn verify_vector_import_preview(
    outcome: Option<&PartPlacementGuiOutcome>,
    scale: f64,
) -> Result<(), StepError> {
    let Some(PartPlacementGuiOutcome::VectorImportPreview {
        base_dims_mm,
        scaled_dims_mm,
        centered_bbox_center,
        preview_group_bounds_rendered,
        committed_sketch_count,
        committed_bbox_dims_mm,
        committed_bbox_center,
    }) = outcome
    else {
        return Err(StepError::MissingState("gui_import_preview".into()));
    };
    if !*preview_group_bounds_rendered {
        return Err(StepError::Assertion(
            "VectorImportModal did not render updated 'Group Bounds:' preview text".into(),
        ));
    }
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
    if *committed_sketch_count == 0
        || (committed_bbox_dims_mm.0 - scaled_dims_mm.0).abs() > GUI_TOL
        || (committed_bbox_dims_mm.1 - scaled_dims_mm.1).abs() > GUI_TOL
        || committed_bbox_center[0].abs() > GUI_TOL
        || committed_bbox_center[1].abs() > GUI_TOL
    {
        return Err(StepError::Assertion(format!(
            "committed sketch did not match preview: count={committed_sketch_count}, dims={committed_bbox_dims_mm:?}, center={committed_bbox_center:?}"
        )));
    }
    Ok(())
}

fn then_verify_vector_import_preview(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected_scale = args.var_num("scale")?;
    verify_vector_import_preview(
        world.part_placement.gui_import_preview.as_ref(),
        expected_scale,
    )
}

fn given_workspace_pure2d_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = run_p46_gui(
        world,
        PartPlacementGuiRequest::SeedWorkspace(P46GuiSeedKind::Pure2dSketchWithOp),
    )?;
    Ok(())
}

fn when_center_sketch_at_origin(world: &mut BddWorld) -> Result<(), StepError> {
    let out = run_p46_gui(
        world,
        PartPlacementGuiRequest::SketchInspectorCenterAtOrigin,
    )?;
    world.part_placement.gui_sketch_center = Some(out);
    Ok(())
}

pub(crate) fn verify_sketch_centered_at_origin(
    outcome: Option<&PartPlacementGuiOutcome>,
) -> Result<(), StepError> {
    let Some(PartPlacementGuiOutcome::SketchCenteredAtOrigin {
        bbox_center,
        layer_bounds_rendered,
    }) = outcome
    else {
        return Err(StepError::MissingState("gui_sketch_center".into()));
    };
    if !*layer_bounds_rendered {
        return Err(StepError::Assertion(
            "Sketch Inspector expanded card did not render 'Layer Bounds:'".into(),
        ));
    }
    if bbox_center[0].abs() >= 0.05 || bbox_center[1].abs() >= 0.05 {
        return Err(StepError::Assertion(format!(
            "expected centered sketch layer at (0,0), got {bbox_center:?}"
        )));
    }
    Ok(())
}

fn then_verify_sketch_centered_at_origin(world: &mut BddWorld) -> Result<(), StepError> {
    verify_sketch_centered_at_origin(world.part_placement.gui_sketch_center.as_ref())
}

fn when_transform_via_sketch_inspector(world: &mut BddWorld) -> Result<(), StepError> {
    let scale = world.rng.f64_step("p46_gui_sk_scale", 1.5, 2.5, 0.5);
    let dx_mm = world.rng.f64_step("p46_gui_sk_dx", 5.0, 20.0, 5.0);
    let dy_mm = world.rng.f64_step("p46_gui_sk_dy", 5.0, 20.0, 5.0);
    let rotation_deg = world.rng.f64_step("p46_gui_sk_rot", 15.0, 45.0, 15.0);
    world.part_placement.gui_sketch_scale = scale;
    let out = run_p46_gui(
        world,
        PartPlacementGuiRequest::SketchInspectorGroupTransform {
            scale,
            dx_mm,
            dy_mm,
            rotation_deg,
        },
    )?;
    world.part_placement.gui_sketch_transform = Some(out);
    world.gui_state.inspectors_modals.undo_hook = Some(when_p46_undo);
    Ok(())
}

pub(crate) fn verify_sketch_inspector_bbox_updated(
    xf: Option<&PartPlacementGuiOutcome>,
) -> Result<(), StepError> {
    let Some(PartPlacementGuiOutcome::SketchInspectorGroupTransform {
        pre_bbox_min,
        pre_bbox_max,
        post_bbox_min,
        post_bbox_max,
        layer_bounds_rendered,
        ..
    }) = xf
    else {
        return Err(StepError::MissingState("gui_sketch_transform".into()));
    };
    if !*layer_bounds_rendered {
        return Err(StepError::Assertion(
            "Sketch Inspector expanded card did not render 'Layer Bounds:'".into(),
        ));
    }
    if pre_bbox_min == post_bbox_min && pre_bbox_max == post_bbox_max {
        return Err(StepError::Assertion(
            "sketch bounding box did not change after group transform".into(),
        ));
    }
    Ok(())
}

pub(crate) fn verify_sketch_dependent_ops_dirty(
    xf: Option<&PartPlacementGuiOutcome>,
) -> Result<(), StepError> {
    let Some(PartPlacementGuiOutcome::SketchInspectorGroupTransform {
        dependent_op_dirty, ..
    }) = xf
    else {
        return Err(StepError::MissingState("gui_sketch_transform".into()));
    };
    if !*dependent_op_dirty {
        return Err(StepError::Assertion(
            "expected dependent CAM operation marked dirty after sketch layer transform".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn verify_sketch_inspector_transform_only(
    xf: Option<&PartPlacementGuiOutcome>,
) -> Result<(), StepError> {
    verify_sketch_inspector_bbox_updated(xf)?;
    verify_sketch_dependent_ops_dirty(xf)?;
    let Some(PartPlacementGuiOutcome::SketchInspectorGroupTransform {
        center_origin_verified,
        redo_restored_post_bbox,
        ..
    }) = xf
    else {
        return Err(StepError::MissingState("gui_sketch_transform".into()));
    };
    if !*center_origin_verified {
        return Err(StepError::Assertion(
            "Sketch Inspector 'Center at Origin' button did not center sketch layer".into(),
        ));
    }
    if !*redo_restored_post_bbox {
        return Err(StepError::Assertion(
            "Sketch Inspector redo did not restore post-transform sketch bounding box".into(),
        ));
    }
    Ok(())
}

pub(crate) fn verify_sketch_inspector_undo_only(
    xf: Option<&PartPlacementGuiOutcome>,
    undo: Option<&PartPlacementGuiOutcome>,
) -> Result<(), StepError> {
    let Some(PartPlacementGuiOutcome::SketchInspectorGroupTransform {
        pre_bbox_min,
        pre_bbox_max,
        ..
    }) = xf
    else {
        return Err(StepError::MissingState("gui_sketch_transform".into()));
    };
    let Some(PartPlacementGuiOutcome::UndoRestored {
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

#[cfg(test)]
pub(crate) fn verify_sketch_inspector_transform_and_undo(
    xf: Option<&PartPlacementGuiOutcome>,
    undo: Option<&PartPlacementGuiOutcome>,
) -> Result<(), StepError> {
    verify_sketch_inspector_transform_only(xf)?;
    verify_sketch_inspector_undo_only(xf, undo)
}

fn then_verify_sketch_inspector_bbox_updated(world: &mut BddWorld) -> Result<(), StepError> {
    verify_sketch_inspector_bbox_updated(world.part_placement.gui_sketch_transform.as_ref())
}

fn then_verify_sketch_dependent_ops_dirty(world: &mut BddWorld) -> Result<(), StepError> {
    verify_sketch_dependent_ops_dirty(world.part_placement.gui_sketch_transform.as_ref())
}

fn then_verify_sketch_inspector_undo_only(world: &mut BddWorld) -> Result<(), StepError> {
    verify_sketch_inspector_undo_only(
        world.part_placement.gui_sketch_transform.as_ref(),
        world.part_placement.gui_undo_outcome.as_ref(),
    )
}

fn when_inspect_ui_stability(world: &mut BddWorld) -> Result<(), StepError> {
    let vector_path = write_temp_multishape_svg(world)?;
    let out = run_p46_gui(
        world,
        PartPlacementGuiRequest::InspectUiStability { vector_path },
    )?;
    world.part_placement.gui_stability = Some(out);
    Ok(())
}

pub(crate) fn verify_vector_import_dialog_stability(
    outcome: Option<&PartPlacementGuiOutcome>,
) -> Result<(), StepError> {
    let Some(PartPlacementGuiOutcome::UiStability {
        import_modal_stability,
        exotic_glyph_violations,
        ..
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
    if !exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "exotic glyph violations: {exotic_glyph_violations:?}"
        )));
    }
    Ok(())
}

pub(crate) fn verify_sketch_inspector_stability(
    outcome: Option<&PartPlacementGuiOutcome>,
) -> Result<(), StepError> {
    let Some(PartPlacementGuiOutcome::UiStability {
        sketch_inspector_texts,
        exotic_glyph_violations,
        ..
    }) = outcome
    else {
        return Err(StepError::MissingState("gui_stability".into()));
    };
    if sketch_inspector_texts.is_empty()
        || !sketch_inspector_texts
            .iter()
            .any(|t| t.contains("Layer Bounds:"))
    {
        return Err(StepError::Assertion(
            "Sketch Inspector stability check did not render expanded 'Layer Bounds:' card".into(),
        ));
    }
    if !exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "exotic glyph violations: {exotic_glyph_violations:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn verify_ui_stability(
    outcome: Option<&PartPlacementGuiOutcome>,
) -> Result<(), StepError> {
    verify_vector_import_dialog_stability(outcome)?;
    verify_sketch_inspector_stability(outcome)
}

fn then_verify_vector_import_dialog_stability(world: &mut BddWorld) -> Result<(), StepError> {
    verify_vector_import_dialog_stability(world.part_placement.gui_stability.as_ref())
}

fn then_verify_sketch_inspector_stability(world: &mut BddWorld) -> Result<(), StepError> {
    verify_sketch_inspector_stability(world.part_placement.gui_stability.as_ref())
}
