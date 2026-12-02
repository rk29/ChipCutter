//! Rule 3 BDD steps for 2D Facing boundaries, 2D Pockets (enclosed, outside-boss, narrow,
//! wide inside-out), rectangular holding tabs, and 2D rest machining
//! (`facing_and_pocket_2d.feature`, `contour_tabs_and_rest.feature`).

use chip_cad::{CadDocument, CadKernel, MonstertruckKernel, SurfaceKind};
use chip_cam::{
    BoxAnchor27, ContourCompensation, EntryStrategy, FixedBoxXyAlign, FixedBoxZAlign,
    GeneratedToolpath, GeometrySelectionItem, HeightReference, HeightSpec, MachiningBoundaryMode,
    ManualTabAnchor, MotionRole, Operation, OperationKind, PocketBoundaryMode, PocketPassOrder,
    PocketStrategyKind, RestMachiningConfig, RestMachiningMode, SegmentMotion3D, Setup,
    StockConfig, StrategyParams, TabPlacementMode, TabProfileKind, ToolContainmentMode,
    WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3, DisplayUnit, ParamLength};
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};

use crate::{
    registry::{StepError, StepRegistry},
    steps::{
        cad::build_parametric_plate_step,
        common::{
            active_op_toolpath, cutting_xy_aabb, flat_endmill, is_cut_or_finish_motion,
            rect_ccw_centered,
        },
    },
    world::{BddWorld, HoldingTabsState},
};

pub(super) fn register(reg: &mut StepRegistry) {
    // File 3: facing_and_pocket_2d.feature
    reg.given(
        "a setup on a part with stock allowance configured with facing operations for stock box, model silhouette, and selected region boundaries",
        given_setup_with_three_facing_boundaries,
    );
    reg.then(
        "each facing toolpath machines the top allowance cleanly within its configured boundary and tool containment",
        then_facing_boundaries_and_containment_respected,
    );
    reg.given(
        "a setup with an enclosed pocket operation and an outside-boss clearing operation to the stock boundary",
        given_setup_with_enclosed_and_outside_boss_pockets,
    );
    reg.then(
        "the enclosed pocket enters via a helical ramp inside the pocket walls",
        then_enclosed_pocket_uses_helical_entry,
    );
    reg.then(
        "the outside-boss pocket enters from open air outside the stock edge while clearing around the raised boss without gouging it",
        then_outside_boss_pocket_uses_open_air_entry_and_spares_boss,
    );
    reg.given(
        "a setup with a 2D Pocket operation whose pocket is narrower than the assigned cutter diameter",
        given_setup_with_narrow_pocket,
    );
    reg.given(
        "a setup with a wide enclosed inside-out 2D Pocket operation whose interior is much larger than the minimum helix diameter",
        given_setup_with_wide_inside_out_pocket_small_leaf,
    );
    reg.then(
        "toolpath generation fails with a clear error stating the pocket is too narrow for the cutter",
        then_narrow_pocket_generation_fails,
    );

    // File 4: contour_tabs_and_rest.feature
    reg.given(
        "a setup with an outer perimeter contour operation configured with rectangular holding tabs shorter than the part height",
        given_setup_with_outer_contour_rectangular_tabs,
    );
    reg.then(
        "the toolpath retracts vertically up and bridges horizontally across every generated rectangular tab location",
        then_toolpath_retracts_vertically_over_rectangular_tabs,
    );
    reg.given(
        "a setup with a pocket roughed by a larger cutter followed by a 2D rest machining finishing operation using a smaller cutter",
        given_setup_with_2d_rest_machining,
    );
    reg.then(
        "the rest machining toolpath cuts only the tight corner material left uncut by the larger roughing cutter",
        then_rest_machining_cuts_only_uncut_corners,
    );
}

// ── File 3: Facing & 2D Pocket ───────────────────────────────────────────────────────────────────

fn given_setup_with_three_facing_boundaries(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("face_lx_mm", 56.0, 76.0, 4.0);
    let ly = world.rng.f64_step("face_ly_mm", 44.0, 60.0, 4.0);
    let lz = world.rng.f64_step("face_lz_mm", 12.0, 18.0, 2.0);
    let top_allow = world.rng.f64_step("face_top_allow_mm", 1.5, 3.0, 0.5);
    let side_allow = world.rng.f64_step("face_side_allow_mm", 8.0, 12.0, 2.0);
    let tool_d = world.rng.f64_step("face_tool_d_mm", 4.0, 8.0, 2.0);
    let sel_w = lx - world.rng.f64_step("face_sel_inset_x_mm", 16.0, 22.0, 2.0);
    let sel_h = ly - world.rng.f64_step("face_sel_inset_y_mm", 14.0, 18.0, 2.0);

    let step = build_parametric_plate_step("bdd_face.step", [lx, ly, lz], 0.0, &[], &[], false)?;
    let doc = MonstertruckKernel
        .load_step_bytes("bdd_face.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load facing STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let tool = flat_endmill("face_flat", 1, tool_d)
        .overall_length(60.0)
        .build();
    let mut project = ProjectDocument::new("Facing Boundary Modes Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_face.step", &sha));
    world.set_primary_model_bytes("bdd_face.step", step.into_bytes());
    project.ensure_tool_embedded(&tool);

    let mut sk = SketchLayer::new("sk_face_sel", "Facing Region", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_face_rect".to_string(),
        name: "Selected Region".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(0.0, 0.0, sel_w, sel_h)),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing facing sketch region".to_string()))?;
    project.sketches.push(sk);

    let mut setup = Setup::new(
        "setup_1",
        "Setup 1 — Facing Boundaries",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(side_allow),
        side_neg_x: ParamLength::from_mm(side_allow),
        side_pos_y: ParamLength::from_mm(side_allow),
        side_neg_y: ParamLength::from_mm(side_allow),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(top_allow),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(lz + top_allow),
        round_increment_mm: None,
    };

    let make_face_op = |id: &str,
                        name: &str,
                        mode: MachiningBoundaryMode,
                        containment: ToolContainmentMode,
                        sels: Vec<GeometrySelectionItem>| {
        let mut op = Operation::new(id, name, OperationKind::Facing);
        op.tool_id = Some(tool.id.clone());
        op.preset_id = tool.presets.first().map(|p| p.id.clone());
        op.selections = sels;
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
        op.passes.multiple_depths = false;
        if let StrategyParams::Facing(p) = op.strategy_mut() {
            p.boundary.boundary_mode = mode;
            p.boundary.tool_containment = containment;
            p.boundary.boundary_offset = ParamLength::from_mm(0.0);
            p.stepover = ParamLength::from_mm(tool_d * 0.65);
            p.pass_extension = ParamLength::from_mm(tool_d * 0.5);
        }
        op
    };

    let op_stock = make_face_op(
        "op_face_stock",
        "Face StockBox",
        MachiningBoundaryMode::StockBox,
        ToolContainmentMode::ToolOutsideBoundary,
        Vec::new(),
    );
    let op_sil = make_face_op(
        "op_face_sil",
        "Face ModelSilhouette",
        MachiningBoundaryMode::ModelSilhouette,
        ToolContainmentMode::ToolCenterOnBoundary,
        Vec::new(),
    );
    let op_sel = make_face_op(
        "op_face_sel",
        "Face SelectedRegion",
        MachiningBoundaryMode::SelectedRegions,
        ToolContainmentMode::ToolInsideBoundary,
        vec![GeometrySelectionItem::SketchRegion {
            sketch_id: "sk_face_sel".to_string(),
            region_id: reg_id,
        }],
    );

    setup.operations = vec![op_stock, op_sil, op_sel];
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.facing_part_x_mm = lx;
    world.cam_2d.facing_part_y_mm = ly;
    world.cam_2d.facing_top_allow_mm = top_allow;
    world.cam_2d.facing_side_allow_mm = side_allow;
    world.cam_2d.facing_sel_w_mm = sel_w;
    world.cam_2d.facing_sel_h_mm = sel_h;
    world.cam_2d.facing_tool_r_mm = 0.5 * tool_d;
    Ok(())
}

/// Verifies facing cutting-pass XY bounds and Z depth against expected containment half-extents.
/// Exposed publicly for negative unit testing.
pub fn verify_facing_bounds_and_z(
    tp: &GeneratedToolpath,
    max_allowed_hx: f64,
    max_allowed_hy: f64,
    expected_z: f64,
    label: &str,
) -> Result<(), StepError> {
    let (aabb, min_z) = cutting_xy_aabb(tp)
        .ok_or_else(|| StepError::Assertion(format!("{label}: produced zero cutting passes")))?;
    if (min_z - expected_z).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "{label}: cut Z={min_z:.3} mm != expected top allowance Z={expected_z:.3} mm"
        )));
    }
    let tol = 0.25;
    if aabb.min.x < -max_allowed_hx - tol
        || aabb.max.x > max_allowed_hx + tol
        || aabb.min.y < -max_allowed_hy - tol
        || aabb.max.y > max_allowed_hy + tol
    {
        return Err(StepError::Assertion(format!(
            "{label}: cutting XY bounds [{:.2}..{:.2}] x [{:.2}..{:.2}] exceeded allowed ±{max_allowed_hx:.2} x ±{max_allowed_hy:.2}",
            aabb.min.x, aabb.max.x, aabb.min.y, aabb.max.y
        )));
    }
    Ok(())
}

fn then_facing_boundaries_and_containment_respected(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp_stock = active_op_toolpath(world, 0)?;
    let tp_sil = active_op_toolpath(world, 1)?;
    let tp_sel = active_op_toolpath(world, 2)?;
    let target_z = -st.facing_top_allow_mm;

    let (stock_aabb, stock_z) = cutting_xy_aabb(&tp_stock)
        .ok_or_else(|| StepError::Assertion("StockBox facing produced zero cuts".to_string()))?;
    if (stock_z - target_z).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "StockBox facing cut Z={stock_z:.3} != {target_z:.3}"
        )));
    }
    let stock_hx = 0.5 * st.facing_part_x_mm + st.facing_side_allow_mm;
    if stock_aabb.max.x < stock_hx {
        return Err(StepError::Assertion(format!(
            "StockBox ToolOutsideBoundary facing max X {:.2} did not extend beyond stock edge {stock_hx:.2}",
            stock_aabb.max.x
        )));
    }

    // ModelSilhouette + ToolCenterOnBoundary: stays within model half-extents!
    verify_facing_bounds_and_z(
        &tp_sil,
        0.5 * st.facing_part_x_mm,
        0.5 * st.facing_part_y_mm,
        target_z,
        "ModelSilhouette CenterOnBoundary",
    )?;
    let (sil_aabb, _) = cutting_xy_aabb(&tp_sil)
        .ok_or_else(|| StepError::Assertion("ModelSilhouette empty".to_string()))?;
    if sil_aabb.max.x >= stock_aabb.max.x - 1.0 {
        return Err(StepError::Assertion(format!(
            "ModelSilhouette max X ({:.2}) was not strictly narrower than StockBox ({:.2})",
            sil_aabb.max.x, stock_aabb.max.x
        )));
    }

    // SelectedRegions + ToolInsideBoundary: center stays inside selected region eroded by tool_r!
    verify_facing_bounds_and_z(
        &tp_sel,
        0.5 * st.facing_sel_w_mm - st.facing_tool_r_mm,
        0.5 * st.facing_sel_h_mm - st.facing_tool_r_mm,
        target_z,
        "SelectedRegions ToolInsideBoundary",
    )?;

    Ok(())
}

fn given_setup_with_enclosed_and_outside_boss_pockets(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let tool_d = world.rng.f64_step("pkt_tool_d_mm", 4.0, 6.0, 1.0);
    let stock_x = world.rng.f64_step("pkt_stock_x_mm", 80.0, 100.0, 4.0);
    let stock_y = world.rng.f64_step("pkt_stock_y_mm", 68.0, 84.0, 4.0);
    let stock_z = world.rng.f64_step("pkt_stock_z_mm", 14.0, 20.0, 2.0);
    let enc_w = world.rng.f64_step("pkt_enc_w_mm", 32.0, 44.0, 4.0);
    let enc_h = world.rng.f64_step("pkt_enc_h_mm", 26.0, 36.0, 2.0);
    let boss_w = world.rng.f64_step("pkt_boss_w_mm", 22.0, 30.0, 2.0);
    let boss_h = world.rng.f64_step("pkt_boss_h_mm", 18.0, 26.0, 2.0);
    let depth = world.rng.f64_step("pkt_depth_mm", 4.0, 7.0, 1.0);

    let tool = flat_endmill("pkt_flat", 1, tool_d)
        .overall_length(60.0)
        .build();
    let mut project = ProjectDocument::new("2D Pocket Enclosed & Outside Boss Project");
    project.ensure_tool_embedded(&tool);

    let mut sk_enc = SketchLayer::new("sk_enc", "Enclosed Pocket", "setup_1");
    sk_enc.entities.push(SketchEntityEntry {
        id: "ent_enc".to_string(),
        name: "Enclosed Cavity".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(0.0, 0.0, enc_w, enc_h)),
    });
    sk_enc.rebuild_regions(None);
    let enc_reg = sk_enc
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing enclosed pocket region".to_string()))?;

    let mut sk_boss = SketchLayer::new("sk_boss", "Raised Boss", "setup_1");
    sk_boss.entities.push(SketchEntityEntry {
        id: "ent_boss".to_string(),
        name: "Central Boss".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(0.0, 0.0, boss_w, boss_h)),
    });
    sk_boss.rebuild_regions(None);
    let boss_reg = sk_boss
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing boss region".to_string()))?;

    project.sketches.push(sk_enc);
    project.sketches.push(sk_boss);

    let mut setup = Setup::new("setup_1", "Setup 1 — 2D Pockets", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(stock_x),
        depth_y: ParamLength::from_mm(stock_y),
        height_z: ParamLength::from_mm(stock_z),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mut op_enc = Operation::new("op_enc", "Enclosed Pocket", OperationKind::Pocket2D);
    op_enc.tool_id = Some(tool.id.clone());
    op_enc.preset_id = tool.presets.first().map(|p| p.id.clone());
    op_enc.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_enc".to_string(),
        region_id: enc_reg,
    });
    op_enc.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_enc.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op_enc.passes.multiple_depths = false;
    op_enc.linking.entry_mode = EntryStrategy::HelicalRamp;
    op_enc.linking.ramp_angle_deg = 3.0;
    op_enc.linking.min_ramp_diameter = ParamLength::from_mm(tool_d * 0.4);
    if let StrategyParams::Pocket2D(p) = op_enc.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.pass_order = PocketPassOrder::OutsideIn;
        p.stepover = ParamLength::from_mm(tool_d * 0.45);
    }

    let mut op_boss = Operation::new("op_boss", "Outside Boss Clear", OperationKind::Pocket2D);
    op_boss.tool_id = Some(tool.id.clone());
    op_boss.preset_id = tool.presets.first().map(|p| p.id.clone());
    op_boss
        .selections
        .push(GeometrySelectionItem::SketchRegion {
            sketch_id: "sk_boss".to_string(),
            region_id: boss_reg,
        });
    op_boss.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_boss.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op_boss.passes.multiple_depths = false;
    if let StrategyParams::Pocket2D(p) = op_boss.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::ClearOutsideSelectedToStock;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.stepover = ParamLength::from_mm(tool_d * 0.5);
    }

    setup.operations = vec![op_enc, op_boss];
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.pocket_stock_x_mm = stock_x;
    world.cam_2d.pocket_stock_y_mm = stock_y;
    world.cam_2d.pocket_enclosed_w_mm = enc_w;
    world.cam_2d.pocket_enclosed_h_mm = enc_h;
    world.cam_2d.pocket_boss_w_mm = boss_w;
    world.cam_2d.pocket_boss_h_mm = boss_h;
    world.cam_2d.pocket_tool_r_mm = 0.5 * tool_d;
    world.cam_2d.pocket_depth_mm = depth;
    Ok(())
}

/// Verifies enclosed pocket enters with descending helical `Ramp` arcs inside the pocket bounds.
/// Exposed publicly for negative unit testing.
pub fn verify_enclosed_pocket_helical_entry(
    tp: &GeneratedToolpath,
    half_w: f64,
    half_h: f64,
    tool_r: f64,
) -> Result<(), StepError> {
    let mut helical_ramps = 0usize;
    let lim_x = half_w - tool_r + 0.15;
    let lim_y = half_h - tool_r + 0.15;
    for seg in &tp.segments_wcs {
        if let SegmentMotion3D::Arc {
            role: MotionRole::Ramp,
            ..
        } = seg.motion
            && seg.end_wcs.z < seg.start_wcs.z - 1e-4
        {
            helical_ramps += 1;
        }
        let is_in_cut = matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut | MotionRole::Ramp,
                ..
            } | SegmentMotion3D::Arc {
                role: MotionRole::Cut | MotionRole::FinishCut | MotionRole::Ramp,
                ..
            }
        );
        if is_in_cut {
            for pt in [seg.start_wcs, seg.sample_point(0.5), seg.end_wcs] {
                if pt.x.abs() > lim_x || pt.y.abs() > lim_y {
                    return Err(StepError::Assertion(format!(
                        "enclosed pocket cut ({:.2}, {:.2}) exceeded pocket wall clearance ±({lim_x:.2}, {lim_y:.2})",
                        pt.x, pt.y
                    )));
                }
            }
        }
    }
    if helical_ramps == 0 {
        return Err(StepError::Assertion(
            "enclosed pocket toolpath contained zero descending helical Ramp arcs".to_string(),
        ));
    }
    if !tp.warnings.is_empty() {
        return Err(StepError::Assertion(format!(
            "enclosed pocket helical entry emitted unexpected warnings: {:?}",
            tp.warnings
        )));
    }
    Ok(())
}

fn then_enclosed_pocket_uses_helical_entry(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    verify_enclosed_pocket_helical_entry(
        &tp,
        0.5 * st.pocket_enclosed_w_mm,
        0.5 * st.pocket_enclosed_h_mm,
        st.pocket_tool_r_mm,
    )
}

fn then_outside_boss_pocket_uses_open_air_entry_and_spares_boss(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 1)?;
    let stock_hx = 0.5 * st.pocket_stock_x_mm;
    let stock_hy = 0.5 * st.pocket_stock_y_mm;
    let boss_hx = 0.5 * st.pocket_boss_w_mm;
    let boss_hy = 0.5 * st.pocket_boss_h_mm;
    let tool_r = st.pocket_tool_r_mm;

    let mut first_plunge_xy: Option<DVec2> = None;
    let mut cut_count = 0usize;
    for seg in &tp.segments_wcs {
        if first_plunge_xy.is_none()
            && matches!(
                seg.motion,
                SegmentMotion3D::Linear {
                    role: MotionRole::Plunge,
                    ..
                }
            )
            && seg.end_wcs.z < -0.5
        {
            first_plunge_xy = Some(DVec2::new(seg.end_wcs.x, seg.end_wcs.y));
        }

        if is_cut_or_finish_motion(seg) {
            cut_count += 1;
            for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
                let p = seg.sample_point(t);
                // Exact Euclidean distance from cutter center to the raised boss rectangle MUST be >= tool_r!
                let dx = (p.x.abs() - boss_hx).max(0.0);
                let dy = (p.y.abs() - boss_hy).max(0.0);
                let dist_to_boss = dx.hypot(dy);
                if dist_to_boss < tool_r - 0.15 {
                    return Err(StepError::Assertion(format!(
                        "outside-boss clearing gouged raised boss at ({:.2}, {:.2}): distance to boss {dist_to_boss:.3} mm < tool_r {tool_r:.3} mm",
                        p.x, p.y
                    )));
                }
            }
        }
    }

    if cut_count == 0 {
        return Err(StepError::Assertion(
            "outside-boss clearing produced zero cutting segments".to_string(),
        ));
    }
    let plunge = first_plunge_xy.ok_or_else(|| {
        StepError::Assertion(
            "outside-boss clearing did not perform an open-air vertical plunge entry".to_string(),
        )
    })?;
    if plunge.x.abs() < stock_hx - 0.1 && plunge.y.abs() < stock_hy - 0.1 {
        return Err(StepError::Assertion(format!(
            "outside-boss entry plunge at ({:.2}, {:.2}) fell inside raw stock ±({stock_hx:.2}, {stock_hy:.2}) instead of open air",
            plunge.x, plunge.y
        )));
    }
    Ok(())
}

fn given_setup_with_narrow_pocket(world: &mut BddWorld) -> Result<(), StepError> {
    let tool_d = world.rng.f64_step("narrow_tool_d_mm", 6.0, 12.0, 2.0);
    let pocket_w = tool_d * world.rng.f64_range("narrow_ratio", 0.55, 0.85);
    let pocket_h = tool_d * 3.0;

    let tool = flat_endmill("narrow_flat", 1, tool_d)
        .overall_length(60.0)
        .build();
    let mut project = ProjectDocument::new("Narrow Pocket Error Project");
    project.ensure_tool_embedded(&tool);

    let mut sk = SketchLayer::new("sk_narrow", "Narrow Slot", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_narrow".to_string(),
        name: "Narrow Pocket".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(0.0, 0.0, pocket_w, pocket_h)),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing narrow pocket region".to_string()))?;
    project.sketches.push(sk);

    let mut setup = Setup::new("setup_1", "Setup 1 — Narrow Pocket", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(60.0),
        depth_y: ParamLength::from_mm(60.0),
        height_z: ParamLength::from_mm(12.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mut op = Operation::new("op_narrow", "Narrow Pocket", OperationKind::Pocket2D);
    op.tool_id = Some(tool.id.clone());
    op.preset_id = tool.presets.first().map(|p| p.id.clone());
    op.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_narrow".to_string(),
        region_id: reg_id,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -4.0);
    setup.operations.push(op);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    Ok(())
}

fn then_narrow_pocket_generation_fails(world: &mut BddWorld) -> Result<(), StepError> {
    let matched = world.cam_2d.last_gen_errors.iter().any(|(_, msg)| {
        let lower = msg.to_ascii_lowercase();
        lower.contains("cannot accommodate cutter")
            || lower.contains("narrow")
            || lower.contains("no collision-free interior offset")
    });
    if !matched {
        return Err(StepError::Assertion(format!(
            "expected PocketTooNarrowForTool error, got: {:?}",
            world.cam_2d.last_gen_errors
        )));
    }
    Ok(())
}

fn given_setup_with_wide_inside_out_pocket_small_leaf(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    // Wide enclosed pocket (`> 5 * tool_d`) whose half-height modulo `stepover` leaves a thin
    // innermost leaf offset ring (`< min_helix_r`), exercising the inside-out helical entry defect
    // where `collect_tree_inside_out` checks only the innermost collapsed leaf ring instead of the
    // full collision-free eroded cavity.
    let tool_d = world.rng.f64_step("io_pkt_tool_d_mm", 4.0, 6.0, 1.0);
    let stepover = tool_d * 0.45;
    let rings = world.rng.u32_range("io_pkt_rings", 4, 6) as f64;
    let finish_step = 0.2;
    let leaf_rem = tool_d * 0.04; // strictly positive, strictly < min_helix_r (0.2 * tool_d)
    let enc_h = 2.0 * (0.5 * tool_d + finish_step + rings * stepover + leaf_rem);
    let enc_w = enc_h + world.rng.f64_step("io_pkt_extra_w_mm", 8.0, 16.0, 2.0);
    let depth = world.rng.f64_step("io_pkt_depth_mm", 4.0, 6.0, 1.0);

    let tool = flat_endmill("io_pkt_flat", 1, tool_d)
        .overall_length(60.0)
        .build();
    let mut project = ProjectDocument::new("Inside-Out Wide Pocket Helical Entry Project");
    project.ensure_tool_embedded(&tool);

    let mut sk = SketchLayer::new("sk_io_pkt", "Wide Pocket", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_io_pkt".to_string(),
        name: "Wide Enclosed Pocket".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(0.0, 0.0, enc_w, enc_h)),
    });
    sk.rebuild_regions(None);
    let reg_id =
        sk.regions.first().map(|r| r.id.clone()).ok_or_else(|| {
            StepError::Execution("missing wide inside-out pocket region".to_string())
        })?;
    project.sketches.push(sk);

    let mut setup = Setup::new(
        "setup_1",
        "Setup 1 — Inside-Out Pocket",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(enc_w + 20.0),
        depth_y: ParamLength::from_mm(enc_h + 20.0),
        height_z: ParamLength::from_mm(14.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mut op = Operation::new("op_io_pkt", "Inside-Out Pocket", OperationKind::Pocket2D);
    op.tool_id = Some(tool.id.clone());
    op.preset_id = tool.presets.first().map(|p| p.id.clone());
    op.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_io_pkt".to_string(),
        region_id: reg_id,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op.passes.multiple_depths = false;
    op.linking.entry_mode = EntryStrategy::HelicalRamp;
    op.linking.min_ramp_diameter = ParamLength::from_mm(tool_d * 0.4);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.pass_order = PocketPassOrder::InsideOut;
        p.stepover = ParamLength::from_mm(stepover);
        p.finish_wall_pass = true;
        p.finish_wall_stepover = ParamLength::from_mm(finish_step);
    }

    setup.operations.push(op);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.pocket_enclosed_w_mm = enc_w;
    world.cam_2d.pocket_enclosed_h_mm = enc_h;
    world.cam_2d.pocket_tool_r_mm = 0.5 * tool_d;
    world.cam_2d.pocket_depth_mm = depth;
    Ok(())
}

// ── File 4: Rectangular Holding Tabs & 2D Rest Machining ─────────────────────────────────────────

fn given_setup_with_outer_contour_rectangular_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    // Keep `lx > ly` strictly so the longest-edge contour seam sits on `y = ±half_y` near `x = 0`,
    // cleanly separated from manual tab positions (the seam-crossing edge case is tracked separately).
    let lx = world.rng.f64_step("rtabs_lx_mm", 56.0, 72.0, 4.0);
    let ly = world.rng.f64_step("rtabs_ly_mm", 36.0, 48.0, 4.0);
    let lz = world.rng.f64_step("rtabs_lz_mm", 8.0, 14.0, 2.0);
    let tab_count = world.rng.u32_range("rtabs_count", 2, 4);
    let tab_width = world.rng.f64_step("rtabs_width_mm", 5.0, 8.0, 1.0);
    let tab_height = world
        .rng
        .f64_step("rtabs_height_mm", 2.0, (lz * 0.4).min(4.0), 0.5);
    let tool_d = world.rng.f64_step("rtabs_tool_d_mm", 3.0, 5.0, 1.0);

    let step = build_parametric_plate_step("bdd_rtabs.step", [lx, ly, lz], 0.0, &[], &[], false)?;
    let doc = MonstertruckKernel
        .load_step_bytes("bdd_rtabs.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load rectangular tabs STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let bottom_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                    if normal.z < -0.99 && origin_mm.z.abs() < 0.05
            )
        })
        .ok_or_else(|| {
            StepError::Execution("missing bottom face for rectangular tabs".to_string())
        })?;
    let outer_loop = bottom_face
        .outer_loop
        .ok_or_else(|| StepError::Execution("bottom face missing outer_loop".to_string()))?;
    let loop_bind = doc
        .bind_loop(outer_loop)
        .ok_or_else(|| StepError::Execution("bind outer_loop".to_string()))?;

    let tool = flat_endmill("rtabs_flat", 1, tool_d)
        .overall_length(60.0)
        .build();
    let mut project = ProjectDocument::new("Rectangular Holding Tabs Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_rtabs.step", &sha));
    world.set_primary_model_bytes("bdd_rtabs.step", step.into_bytes());
    project.ensure_tool_embedded(&tool);

    let xy_margin = tool_d + 4.0;
    let mut setup = Setup::new("setup_1", "Setup 1 — Rect Tabs", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(xy_margin),
        side_neg_x: ParamLength::from_mm(xy_margin),
        side_pos_y: ParamLength::from_mm(xy_margin),
        side_neg_y: ParamLength::from_mm(xy_margin),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(lz),
        round_increment_mm: None,
    };

    let resolved = setup
        .resolve_immutable(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve rect tabs setup: {e}")))?;
    let part_bottom_z_wcs = resolved.model_aabb_wcs.min.z;

    let half_x = 0.5 * lx;
    let half_y = 0.5 * ly;
    let candidate_xy = [
        DVec2::new(-half_x, world.rng.f64_step("rtab_0_y", -4.0, 4.0, 1.0)),
        DVec2::new(half_x, world.rng.f64_step("rtab_1_y", -4.0, 4.0, 1.0)),
        DVec2::new(world.rng.f64_step("rtab_2_x", -14.0, -9.0, 1.0), half_y),
        DVec2::new(world.rng.f64_step("rtab_3_x", 9.0, 14.0, 1.0), -half_y),
    ];

    let sel_items = vec![GeometrySelectionItem::ClosedLoop {
        binding: loop_bind,
        reverse: false,
        side_flip: false,
    }];
    let extracted =
        chip_cam::extract_selection_features_with_sketches(&doc, &[], &resolved, &sel_items)
            .map_err(|e| StepError::Execution(format!("extract rect tabs contour: {e}")))?;
    let contour_poly = extracted
        .features
        .iter()
        .find_map(|f| match f {
            chip_cam::ExtractedFeature25D::Contour { polyline_wcs, .. } => Some(polyline_wcs),
            _ => None,
        })
        .ok_or_else(|| StepError::Execution("missing contour polyline".to_string()))?;
    let perim = contour_poly.perimeter().max(1.0);
    let mut manual_anchors = Vec::with_capacity(tab_count as usize);
    for pt_xy in candidate_xy.into_iter().take(tab_count as usize) {
        let proj = contour_poly
            .project_point(pt_xy)
            .ok_or_else(|| StepError::Execution("project rect tab anchor".to_string()))?;
        let world_pt = resolved.frame.local_to_world_point(DVec3::new(
            proj.point.x,
            proj.point.y,
            part_bottom_z_wcs,
        ));
        manual_anchors.push(ManualTabAnchor {
            contour_index: 0,
            s_norm: (proj.s_mm / perim).clamp(0.0, 1.0),
            world_point_mm: world_pt,
        });
    }

    let mut op = Operation::new(
        "op_rect_tabs",
        "Outer Contour Rect Tabs",
        OperationKind::Contour2D,
    );
    op.tool_id = Some(tool.id.clone());
    op.preset_id = tool.presets.first().map(|p| p.id.clone());
    op.selections = sel_items;
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm((lz * 0.45).max(2.0));
    if let StrategyParams::Contour2D(p) = op.strategy_mut() {
        p.compensation = ContourCompensation::LeftClimb;
        p.tabs.enabled = true;
        p.tabs.placement = TabPlacementMode::Manual;
        p.tabs.manual_anchors = manual_anchors;
        p.tabs.profile = TabProfileKind::Rectangular;
        p.tabs.width = ParamLength::from_mm(tab_width);
        p.tabs.height = ParamLength::from_mm(tab_height);
    }

    setup.operations.push(op);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    // Populate shared `holding_tabs` state so canonical `sim.rs` tab bridge assertion works seamlessly!
    world.holding_tabs = Some(HoldingTabsState {
        part_height_mm: lz,
        tab_count,
        tab_width_mm: tab_width,
        tab_height_mm: tab_height,
        ramp_angle_deg: 90.0,
        part_bottom_z_wcs,
        outer_contour_wcs: contour_poly.clone(),
    });
    Ok(())
}

/// Verifies rectangular holding tabs emit vertical lift (`TabRamp`), horizontal bridge at `tab_top_z`,
/// and vertical plunge (`Plunge`) over every generated tab location.
/// Exposed publicly for negative unit testing.
pub fn verify_rectangular_tab_vertical_retracts(
    tp: &GeneratedToolpath,
    expected_tab_count: u32,
    tab_top_z_wcs: f64,
    tool_r: f64,
) -> Result<(), StepError> {
    if tp.tab_markers_wcs.len() != expected_tab_count as usize {
        return Err(StepError::Assertion(format!(
            "expected {expected_tab_count} tab markers, got {}",
            tp.tab_markers_wcs.len()
        )));
    }
    if tp.tab_markers_wcs.iter().any(|m| m.is_triangular) {
        return Err(StepError::Assertion(
            "rectangular tab markers were incorrectly marked triangular".to_string(),
        ));
    }

    // Collect pure vertical lifts (`TabRamp`), flat bridge spans (`TabRamp` at `tab_top_z`), and vertical plunges (`Plunge`)
    let mut lifts: Vec<DVec2> = Vec::new();
    let mut bridges: Vec<DVec2> = Vec::new();
    let mut plunges: Vec<DVec2> = Vec::new();
    for seg in &tp.segments_wcs {
        let xy_len = DVec2::new(
            seg.end_wcs.x - seg.start_wcs.x,
            seg.end_wcs.y - seg.start_wcs.y,
        )
        .length();
        let dz = seg.end_wcs.z - seg.start_wcs.z;
        match seg.motion {
            SegmentMotion3D::Linear {
                role: MotionRole::TabRamp,
                ..
            } => {
                if xy_len < 1e-4 && dz > 0.1 && (seg.end_wcs.z - tab_top_z_wcs).abs() < 0.08 {
                    lifts.push(DVec2::new(seg.start_wcs.x, seg.start_wcs.y));
                } else if xy_len > 0.2
                    && (seg.start_wcs.z - tab_top_z_wcs).abs() < 0.08
                    && (seg.end_wcs.z - tab_top_z_wcs).abs() < 0.08
                {
                    let mid = seg.sample_point(0.5);
                    bridges.push(DVec2::new(mid.x, mid.y));
                }
            }
            SegmentMotion3D::Linear {
                role: MotionRole::Plunge,
                ..
            } if xy_len < 1e-4 && dz < -0.1 && (seg.start_wcs.z - tab_top_z_wcs).abs() < 0.08 => {
                plunges.push(DVec2::new(seg.start_wcs.x, seg.start_wcs.y));
            }
            _ => {}
        }
    }

    for (idx, tab) in tp.tab_markers_wcs.iter().enumerate() {
        let c = DVec2::new(tab.center_wcs.x, tab.center_wcs.y);
        let max_dist = 0.5 * tab.width_mm + tool_r + 2.5;
        let has_lift = lifts.iter().any(|p| p.distance(c) <= max_dist);
        let has_bridge = bridges.iter().any(|p| p.distance(c) <= tool_r + 2.0);
        let has_plunge = plunges.iter().any(|p| p.distance(c) <= max_dist);
        if !has_lift || !has_bridge || !has_plunge {
            return Err(StepError::Assertion(format!(
                "rectangular tab #{idx} at ({:.2}, {:.2}) missing vertical retract pattern (lift={has_lift}, bridge={has_bridge}, plunge={has_plunge})",
                c.x, c.y
            )));
        }
    }
    Ok(())
}

fn then_toolpath_retracts_vertically_over_rectangular_tabs(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .holding_tabs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("holding_tabs".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tp = active_op_toolpath(world, 0)?;
    let tool_id = project.setups[world.active_setup_idx].operations[0]
        .tool_id
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rect tab tool_id".to_string()))?;
    let tool = project
        .tool(tool_id)
        .ok_or_else(|| StepError::MissingState("rect tab tool".to_string()))?;
    let tab_top_z = st.part_bottom_z_wcs + st.tab_height_mm;
    verify_rectangular_tab_vertical_retracts(
        &tp,
        st.tab_count,
        tab_top_z,
        0.5 * tool.geometry.cutting_diameter_mm(),
    )
}

fn given_setup_with_2d_rest_machining(world: &mut BddWorld) -> Result<(), StepError> {
    let pw = world.rng.f64_step("rest_pw_mm", 44.0, 60.0, 4.0);
    let ph = world.rng.f64_step("rest_ph_mm", 36.0, 52.0, 4.0);
    let d_rough = world.rng.f64_step("rest_d_rough_mm", 10.0, 14.0, 2.0);
    let d_finish = world.rng.f64_step("rest_d_finish_mm", 3.0, 4.0, 0.5);
    let depth = world.rng.f64_step("rest_depth_mm", 4.0, 7.0, 1.0);

    let rough_tool = flat_endmill("rest_rough", 1, d_rough)
        .overall_length(60.0)
        .build();
    let finish_tool = flat_endmill("rest_finish", 2, d_finish)
        .overall_length(60.0)
        .build();

    let mut project = ProjectDocument::new("2D Rest Machining Project");
    project.ensure_tool_embedded(&rough_tool);
    project.ensure_tool_embedded(&finish_tool);

    let mut sk = SketchLayer::new("sk_rest", "Sharp-Corner Pocket", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_rest_pkt".to_string(),
        name: "Square-Corner Pocket".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(0.0, 0.0, pw, ph)),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing rest pocket region".to_string()))?;
    project.sketches.push(sk);

    let mut setup = Setup::new("setup_1", "Setup 1 — 2D Rest", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(pw + 20.0),
        depth_y: ParamLength::from_mm(ph + 20.0),
        height_z: ParamLength::from_mm(14.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mut op_rough = Operation::new("op_rough", "Rough Pocket", OperationKind::Pocket2D);
    op_rough.tool_id = Some(rough_tool.id.clone());
    op_rough.preset_id = rough_tool.presets.first().map(|p| p.id.clone());
    op_rough
        .selections
        .push(GeometrySelectionItem::SketchRegion {
            sketch_id: "sk_rest".to_string(),
            region_id: reg_id.clone(),
        });
    op_rough.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_rough.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op_rough.passes.multiple_depths = false;
    if let StrategyParams::Pocket2D(p) = op_rough.strategy_mut() {
        p.stepover = ParamLength::from_mm(d_rough * 0.45);
    }

    let mut op_rest = Operation::new("op_rest", "Rest Corner Finish", OperationKind::Pocket2D);
    op_rest.tool_id = Some(finish_tool.id.clone());
    op_rest.preset_id = finish_tool.presets.first().map(|p| p.id.clone());
    op_rest
        .selections
        .push(GeometrySelectionItem::SketchRegion {
            sketch_id: "sk_rest".to_string(),
            region_id: reg_id,
        });
    op_rest.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_rest.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op_rest.passes.multiple_depths = false;
    op_rest.passes.rest_machining = RestMachiningConfig {
        mode: RestMachiningMode::FromPrecedingOperations {
            source_op_ids: vec!["op_rough".to_string()],
        },
        rest_overlap: ParamLength::from_mm(0.3),
        min_rest_thickness: ParamLength::from_mm(0.05),
    };
    if let StrategyParams::Pocket2D(p) = op_rest.strategy_mut() {
        p.stepover = ParamLength::from_mm(d_finish * 0.4);
    }

    setup.operations = vec![op_rough, op_rest];
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_2d.rest_pocket_w_mm = pw;
    world.cam_2d.rest_pocket_h_mm = ph;
    world.cam_2d.rest_rough_d_mm = d_rough;
    world.cam_2d.rest_finish_d_mm = d_finish;
    Ok(())
}

/// Verifies 2D rest machining cuts tight corners without cutting inside the cleared central core.
/// Exposed publicly for negative unit testing.
pub fn verify_rest_cuts_restricted_to_corners(
    tp: &GeneratedToolpath,
    pocket_w: f64,
    pocket_h: f64,
    rough_r: f64,
) -> Result<(), StepError> {
    let hx = 0.5 * pocket_w;
    let hy = 0.5 * pocket_h;
    // Central interior core already fully cleared by roughing cutter (inset well inside rough_r)
    let core_hx = (hx - rough_r - 2.0).max(2.0);
    let core_hy = (hy - rough_r - 2.0).max(2.0);

    let corners = [
        DVec2::new(-hx, -hy),
        DVec2::new(hx, -hy),
        DVec2::new(hx, hy),
        DVec2::new(-hx, hy),
    ];
    let mut corner_hit = [false; 4];
    let mut cut_segs = 0usize;

    for seg in &tp.segments_wcs {
        if !is_cut_or_finish_motion(seg) {
            continue;
        }
        cut_segs += 1;
        for t in [0.0, 0.5, 1.0] {
            let p3 = seg.sample_point(t);
            let p2 = DVec2::new(p3.x, p3.y);
            if p2.x.abs() < core_hx && p2.y.abs() < core_hy {
                return Err(StepError::Assertion(format!(
                    "rest machining cut inside already-cleared central core at ({:.2}, {:.2}) (core ±{core_hx:.2} x ±{core_hy:.2})",
                    p2.x, p2.y
                )));
            }
            for (ci, &corner) in corners.iter().enumerate() {
                if p2.distance(corner) <= rough_r * 1.8 {
                    corner_hit[ci] = true;
                }
            }
        }
    }

    if cut_segs == 0 {
        return Err(StepError::Assertion(
            "2D rest machining produced zero cutting passes".to_string(),
        ));
    }
    if !corner_hit.iter().all(|&h| h) {
        return Err(StepError::Assertion(format!(
            "2D rest machining missed one or more uncut corners: {corner_hit:?}"
        )));
    }
    Ok(())
}

fn then_rest_machining_cuts_only_uncut_corners(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp_rest = active_op_toolpath(world, 1)?;
    verify_rest_cuts_restricted_to_corners(
        &tp_rest,
        st.rest_pocket_w_mm,
        st.rest_pocket_h_mm,
        0.5 * st.rest_rough_d_mm,
    )
}
