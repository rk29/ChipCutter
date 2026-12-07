//! 2.5D Machining Boundary BDD steps (Scenarios 9–14):
//! L-shape Facing with raised boss, `Pocket2D` closed vs open outer boundary,
//! inside-out island pocket helical entry, `Adaptive2D` circular island rest machining,
//! and `Contour2D` open-chain extension & stock-bound clipping.

use chip_cad::{
    CadDocument, CadKernel, MeshImportOptions, MonstertruckKernel, SurfaceKind,
    load_mesh_cad_document,
};
use chip_cam::{
    AdaptiveClearingParams, BoxAnchor27, ContourCompensation, EntryStrategy, FixedBoxXyAlign,
    FixedBoxZAlign, GeometrySelectionItem, HeightReference, HeightSpec, MachiningBoundaryMode,
    MotionRole, Operation, OperationKind, PocketBoundaryMode, PocketPassOrder, PocketStrategyKind,
    RestMachiningConfig, RestMachiningMode, SegmentMotion3D, Setup, StockConfig, StrategyParams,
    ToolContainmentMode, WcsOriginMode, WorkOffsetSlot,
};
use chip_fixtures::tutorial_adaptive_pocket_step;
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, ParamLength, approx_eq};
use chip_project::ProjectDocument;
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};

use super::verify::verify_cut_x_span_within;
use crate::{
    registry::{StepError, StepRegistry},
    steps::common::{
        box_stl_bytes, cached_toolpath, closed_polygon_polyline, encode_binary_stl, flat_endmill,
        make_centered_rect_sketch, open_polyline, project_with_model, push_box_tris,
        rect_ccw_centered, seg_role,
    },
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given(
        "a setup with an L-shaped part featuring a raised boss and a facing operation bound to the L-shaped region around the boss",
        given_facing_l_shape_with_raised_boss,
    );
    reg.then(
        "the facing toolpath avoids the raised boss and empty quadrant with a finishing pass",
        then_facing_l_shape_toolpath_avoids_boss_and_quadrant,
    );
    reg.then(
        "simulated stock clears the L-shaped deck to target depth while leaving the raised boss and empty quadrant untouched",
        then_facing_l_shape_sim_clears_deck_leaves_boss_untouched,
    );

    reg.given(
        "a pure-2D setup with rectangular pocket operations comparing closed containment against treating the outer boundary as open",
        given_pocket2d_closed_vs_open_outer_boundary,
    );
    reg.then(
        "the closed 2D pocket stays strictly inside the pocket boundary",
        then_pocket2d_closed_stays_inside_boundary,
    );
    reg.then(
        "the open-boundary 2D pockets approach from outside the boundary",
        then_pocket2d_open_approaches_outside_boundary,
    );

    reg.given(
        "a setup with an inside-out 2D Pocket operation around a central island whose channel width leaves a narrow stepover remainder",
        given_inside_out_island_pocket_thin_leaf,
    );
    reg.then(
        "the inside-out island pocket enters via a helical ramp",
        then_inside_out_island_pocket_enters_via_helical_ramp,
    );
    reg.then(
        "every cutting pass stays clear of the central island",
        then_inside_out_island_pocket_passes_clear_of_island,
    );

    reg.given(
        "a setup with a pocketed part containing an internal circular island roughed by a larger endmill and rest-machined by a smaller 2D Adaptive endmill",
        given_adaptive2d_rest_circular_island,
    );
    reg.then(
        "the rest-machined 2D Adaptive operation emits finishing arcs that remove the remaining radial stock around the circular island",
        then_adaptive2d_rest_finishes_circular_island,
    );

    reg.given(
        "a setup with an open-chain 2D contour operation configured with a positive open-chain tangential extension",
        given_contour2d_open_chain_extension,
    );
    reg.then(
        "the open-chain 2D contour cutting pass extends tangentially beyond both original endpoints by the generated extension distance",
        then_contour2d_extends_tangentially,
    );

    reg.given(
        "a setup with an oversized open-chain 2D contour operation extending past raw stock with clip to stock bounds enabled",
        given_contour2d_clip_to_stock_bounds,
    );
    reg.then(
        "the clipped 2D contour cutting pass trims cleanly to the raw stock footprint without overtravel",
        then_contour2d_clips_to_stock_bounds,
    );
}

// ── Facing L-Shape with Raised Boss ──────────────────────────────────────────────────────────────

fn given_facing_l_shape_with_raised_boss(world: &mut BddWorld) -> Result<(), StepError> {
    let arm = world.rng.f64_step("l_arm_mm", 38.0, 44.0, 2.0);
    let deck_z = world.rng.f64_step("l_deck_z_mm", 9.0, 11.0, 1.0);
    let boss_h = world.rng.f64_step("l_boss_h_mm", 5.0, 7.0, 1.0);
    let boss_w = world.rng.f64_step("l_boss_w_mm", 10.0, 14.0, 2.0);
    let boss_top_z = deck_z + boss_h;
    let boss_c = 0.5 * arm;
    let boss_min = boss_c - 0.5 * boss_w;
    let boss_max = boss_c + 0.5 * boss_w;
    let full = 2.0 * arm;

    let mut tris = Vec::new();
    push_box_tris(&mut tris, 0.0, 0.0, 0.0, full, arm, deck_z);
    push_box_tris(&mut tris, 0.0, arm, 0.0, arm, full, deck_z);
    push_box_tris(
        &mut tris, boss_min, boss_min, deck_z, boss_max, boss_max, boss_top_z,
    );
    let stl = encode_binary_stl(&tris);
    let doc = load_mesh_cad_document("l_boss.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load L-boss STL: {e}")))?;

    let mut setup = Setup::new("s_l_boss", "L-Boss Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(full),
        depth_y: ParamLength::from_mm(full),
        height_z: ParamLength::from_mm(boss_top_z),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromBottom {
            bottom_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mut sk = SketchLayer::new("sk_l_boss", "L-Shape + Raised Boss", &setup.id);
    let pts = [
        DVec2::new(0.0, 0.0),
        DVec2::new(full, 0.0),
        DVec2::new(full, arm),
        DVec2::new(arm, arm),
        DVec2::new(arm, full),
        DVec2::new(0.0, full),
    ];
    sk.entities.push(SketchEntityEntry {
        id: "e_l_outer".to_string(),
        name: "L Outer".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(closed_polygon_polyline(&pts)),
    });
    sk.entities.push(SketchEntityEntry {
        id: "e_boss".to_string(),
        name: "Raised Boss".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(boss_c),
            y: ParamLength::from_mm(boss_c),
            width: ParamLength::from_mm(boss_w),
            height: ParamLength::from_mm(boss_w),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    let l_region_id = sk
        .regions
        .iter()
        .find(|r| !r.islands_cw.is_empty())
        .ok_or_else(|| StepError::Execution("missing L-shape region with boss island".to_string()))?
        .id
        .clone();

    let tool = flat_endmill("t_face_6", 1, 6.0)
        .flute_length(24.0)
        .stickout(30.0)
        .build();
    let mut op = Operation::new(
        "op_face_l",
        "Face L-Deck Around Boss",
        OperationKind::Facing,
    );
    op.tool_id = Some(tool.id.clone());
    op.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: sk.id.clone(),
        region_id: l_region_id,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, deck_z);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(2.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    if let StrategyParams::Facing(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::SelectedRegions;
        p.boundary.tool_containment = ToolContainmentMode::ToolOutsideBoundary;
        p.boundary.boundary_offset = ParamLength::from_mm(0.0);
        p.stepover = ParamLength::from_mm(4.0);
        p.pass_extension = ParamLength::from_mm(2.0);
        p.finishing_stepdown = Some(ParamLength::from_mm(0.4));
    }
    setup.operations.push(op);

    let mut project = project_with_model(world, "L-Shape Facing", "l_boss.stl", &stl, setup);
    project.sketches.push(sk);
    project.ensure_tool_embedded(&tool);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_boundaries.l_arm_mm = arm;
    world.cam_boundaries.l_deck_z_mm = deck_z;
    world.cam_boundaries.l_boss_top_z_mm = boss_top_z;
    world.cam_boundaries.l_boss_min_mm = boss_min;
    world.cam_boundaries.l_boss_max_mm = boss_max;
    world.cam_boundaries.l_tool_r_mm = 3.0;
    Ok(())
}

fn then_facing_l_shape_toolpath_avoids_boss_and_quadrant(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = &world.cam_boundaries;
    let tp = cached_toolpath(world, 0, 0, "op_face_l")?;

    if !tp
        .segments_wcs
        .iter()
        .any(|s| seg_role(s) == Some(MotionRole::FinishCut))
    {
        return Err(StepError::Assertion(
            "finishing_stepdown must emit FinishCut segments".to_string(),
        ));
    }

    let missing_lim = st.l_arm_mm + st.l_tool_r_mm + 4.5;
    for seg in &tp.segments_wcs {
        if matches!(seg.motion, SegmentMotion3D::Rapid) {
            continue;
        }
        if seg.start_wcs.z > st.l_boss_top_z_mm - 0.1 && seg.end_wcs.z > st.l_boss_top_z_mm - 0.1 {
            continue;
        }
        for k in 0..=16 {
            let p = seg.sample_point(f64::from(k) / 16.0);
            if p.x > missing_lim && p.y > missing_lim {
                return Err(StepError::Assertion(format!(
                    "Facing pass intruded into missing quadrant at ({:.2}, {:.2}, {:.2})",
                    p.x, p.y, p.z
                )));
            }
            let clamped_x = p.x.clamp(st.l_boss_min_mm, st.l_boss_max_mm);
            let clamped_y = p.y.clamp(st.l_boss_min_mm, st.l_boss_max_mm);
            let dist_to_boss = (p.x - clamped_x).hypot(p.y - clamped_y);
            if dist_to_boss < st.l_tool_r_mm - 0.05 {
                return Err(StepError::Assertion(format!(
                    "Facing pass gouged raised boss keep-out at ({:.2}, {:.2}, {:.2}) (dist={dist_to_boss:.3} < tool_r={:.2})",
                    p.x, p.y, p.z, st.l_tool_r_mm
                )));
            }
        }
    }
    Ok(())
}

fn then_facing_l_shape_sim_clears_deck_leaves_boss_untouched(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = &world.cam_boundaries;
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    let sample_probe_z = |idx: usize, label: &str| -> Result<f64, StepError> {
        sim.ray_probes
            .get(idx)
            .and_then(|p| p.spans.first())
            .map(|s| s.exit_wcs[2])
            .ok_or_else(|| StepError::Assertion(format!("{label} missing from stock")))
    };
    let boss_c = 0.5 * st.l_arm_mm;
    let z_boss = sample_probe_z(0, "boss center")?;
    if z_boss < st.l_boss_top_z_mm - 0.1 {
        return Err(StepError::Assertion(format!(
            "Raised boss center gouged: expected >= {:.2}, got {z_boss:.3}",
            st.l_boss_top_z_mm - 0.1
        )));
    }
    let far = 1.6 * st.l_arm_mm;
    for (probe_idx, label, x, y) in [
        (1usize, "lower-right arm", far, boss_c),
        (2usize, "upper-left arm", boss_c, far),
        (3usize, "lower-left corner", 5.0, 5.0),
    ] {
        let z_deck = sample_probe_z(probe_idx, label)?;
        if (z_deck - st.l_deck_z_mm).abs() > 0.15 {
            return Err(StepError::Assertion(format!(
                "L-shape {label} ({x:.1}, {y:.1}) expected cleared to {:.2}, got {z_deck:.3}",
                st.l_deck_z_mm
            )));
        }
    }
    let z_missing = sample_probe_z(4, "missing quadrant probe")?;
    if z_missing < st.l_boss_top_z_mm - 0.1 {
        return Err(StepError::Assertion(format!(
            "Missing quadrant ({far:.1}, {far:.1}) must stay untouched at {:.2}, got {z_missing:.3}",
            st.l_boss_top_z_mm
        )));
    }
    Ok(())
}

// ── Pocket2D Closed vs Open Outer Boundary ───────────────────────────────────────────────────────

fn given_pocket2d_closed_vs_open_outer_boundary(world: &mut BddWorld) -> Result<(), StepError> {
    let stock_w = world.rng.f64_step("open_pkt_stock_w_mm", 60.0, 72.0, 4.0);
    let stock_h = world.rng.f64_step("open_pkt_stock_h_mm", 50.0, 62.0, 4.0);
    let pkt_w = world.rng.f64_step("open_pkt_w_mm", 26.0, 34.0, 2.0);
    let pkt_h = world.rng.f64_step("open_pkt_h_mm", 18.0, 24.0, 2.0);
    let cx = 0.5 * stock_w;
    let cy = 0.5 * stock_h;

    let mut setup = Setup::new("s_2d_open", "2D Open Sketch Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_FRONT_LEFT,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(stock_w),
        depth_y: ParamLength::from_mm(stock_h),
        height_z: ParamLength::from_mm(10.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let sk = make_centered_rect_sketch(
        "sk_open",
        "Boundary Sketch",
        &setup.id,
        cx,
        cy,
        pkt_w,
        pkt_h,
    );
    let tool = flat_endmill("t_open_6", 1, 6.0)
        .flute_length(20.0)
        .stickout(28.0)
        .build();

    let make_op = |id: &str, open_outer: bool, strategy: PocketStrategyKind| {
        let mut op = Operation::new(id, id, OperationKind::Pocket2D);
        op.tool_id = Some(tool.id.clone());
        op.selections.push(GeometrySelectionItem::SketchEntity {
            sketch_id: sk.id.clone(),
            entity_id: "rect_1".to_string(),
            reverse: false,
            side_flip: false,
        });
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -4.0);
        op.passes.multiple_depths = false;
        op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
        op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
        if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
            p.treat_outer_boundary_as_open = open_outer;
            p.strategy = strategy;
            p.stepover = ParamLength::from_mm(2.4);
        }
        op
    };

    setup.operations.push(make_op(
        "op_closed",
        false,
        PocketStrategyKind::ContourParallel,
    ));
    setup.operations.push(make_op(
        "op_open_cp",
        true,
        PocketStrategyKind::ContourParallel,
    ));
    setup.operations.push(make_op(
        "op_open_ad",
        true,
        PocketStrategyKind::Adaptive(AdaptiveClearingParams::default()),
    ));

    let mut project = ProjectDocument::new("2D Open Outer Pocket");
    project.setups = vec![setup];
    project.sketches.push(sk);
    project.ensure_tool_embedded(&tool);

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.active_setup_idx = 0;
    world.cam_boundaries.open_pkt_min_x_mm = cx - 0.5 * pkt_w;
    world.cam_boundaries.open_pkt_max_x_mm = cx + 0.5 * pkt_w;
    world.cam_boundaries.open_pkt_min_y_mm = cy - 0.5 * pkt_h;
    world.cam_boundaries.open_pkt_max_y_mm = cy + 0.5 * pkt_h;
    world.cam_boundaries.open_pkt_tool_r_mm = 3.0;
    Ok(())
}

fn then_pocket2d_closed_stays_inside_boundary(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_boundaries;
    let r = st.open_pkt_tool_r_mm;
    let tp_closed = cached_toolpath(world, 0, 0, "op_closed")?;
    for seg in &tp_closed.segments_wcs {
        if matches!(seg.motion, SegmentMotion3D::Rapid) {
            continue;
        }
        for p in [seg.start_wcs, seg.end_wcs] {
            if p.x < st.open_pkt_min_x_mm + r - 0.1
                || p.x > st.open_pkt_max_x_mm - r + 0.1
                || p.y < st.open_pkt_min_y_mm + r - 0.1
                || p.y > st.open_pkt_max_y_mm - r + 0.1
            {
                return Err(StepError::Assertion(format!(
                    "Closed pocket escaped inset boundary at ({:.2}, {:.2})",
                    p.x, p.y
                )));
            }
        }
    }
    Ok(())
}

fn then_pocket2d_open_approaches_outside_boundary(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_boundaries;
    for (idx, label) in [(1, "ContourParallel open"), (2, "Adaptive2D open")] {
        let tp_open = cached_toolpath(world, 0, idx, label)?;
        let entered_outside = tp_open.segments_wcs.iter().any(|seg| {
            !matches!(seg.motion, SegmentMotion3D::Rapid)
                && (seg.start_wcs.x < st.open_pkt_min_x_mm - 0.5
                    || seg.start_wcs.x > st.open_pkt_max_x_mm + 0.5
                    || seg.start_wcs.y < st.open_pkt_min_y_mm - 0.5
                    || seg.start_wcs.y > st.open_pkt_max_y_mm + 0.5)
        });
        if !entered_outside {
            return Err(StepError::Assertion(format!(
                "{label} must approach from outside the pocket boundary"
            )));
        }
    }
    Ok(())
}

// ── Inside-Out Island Pocket Helical Entry ───────────────────────────────────────────────────────

fn given_inside_out_island_pocket_thin_leaf(world: &mut BddWorld) -> Result<(), StepError> {
    let tool_d = world.rng.f64_step("isl_tool_d_mm", 3.5, 5.0, 0.5);
    let tool_r = 0.5 * tool_d;
    let stepover = tool_d * 0.45;
    let island_half = world.rng.f64_step("isl_half_mm", 4.5, 6.5, 0.5);
    let rem = world.rng.f64_step("isl_sliver_rem_mm", 0.10, 0.25, 0.05);
    let channel_w = 2.0 * tool_r + 2.0 * (2.0 * stepover + rem);
    let outer_w = 2.0 * (island_half + channel_w);
    let outer_h = outer_w + 6.0;

    let mut sk = SketchLayer::new("sk_isl", "Island Pocket", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_outer".to_string(),
        name: "Outer".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(0.0, 0.0, outer_w, outer_h)),
    });
    sk.entities.push(SketchEntityEntry {
        id: "ent_island".to_string(),
        name: "Island".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(
            0.0,
            0.0,
            2.0 * island_half,
            2.0 * island_half,
        )),
    });
    sk.rebuild_regions(None);
    let annular_reg = sk
        .regions
        .iter()
        .find(|r| !r.islands_cw.is_empty())
        .ok_or_else(|| StepError::Execution("missing annular island pocket region".to_string()))?
        .id
        .clone();

    let mut setup = Setup::new("setup_1", "Top", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(outer_w + 16.0),
        depth_y: ParamLength::from_mm(outer_h + 16.0),
        height_z: ParamLength::from_mm(12.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let tool = flat_endmill("t_isl", 1, tool_d)
        .flute_length(16.0)
        .stickout(25.0)
        .build();
    let mut op = Operation::new("op_isl", "Island Inside-Out", OperationKind::Pocket2D);
    op.tool_id = Some(tool.id.clone());
    op.preset_id = Some("al_flat".to_string());
    op.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_isl".to_string(),
        region_id: annular_reg,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -4.0);
    op.passes.multiple_depths = false;
    op.linking.entry_mode = EntryStrategy::HelicalRamp;
    op.linking.min_ramp_diameter = ParamLength::from_mm(tool_d * 0.4);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.pass_order = PocketPassOrder::InsideOut;
        p.stepover = ParamLength::from_mm(stepover);
        p.finish_wall_pass = false;
    }
    setup.operations.push(op);

    let mut project = ProjectDocument::new("Inside-Out Island Pocket");
    project.setups = vec![setup];
    project.sketches.push(sk);
    project.ensure_tool_embedded(&tool);

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.active_setup_idx = 0;
    world.cam_boundaries.island_half_mm = island_half;
    world.cam_boundaries.island_tool_r_mm = tool_r;
    Ok(())
}

fn then_inside_out_island_pocket_enters_via_helical_ramp(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let tp = cached_toolpath(world, 0, 0, "op_isl")?;

    let helical_arcs = tp
        .segments_wcs
        .iter()
        .filter(|s| {
            matches!(
                s.motion,
                SegmentMotion3D::Arc {
                    role: MotionRole::Ramp,
                    ..
                }
            ) && s.end_wcs.z < s.start_wcs.z - 1e-4
        })
        .count();
    if helical_arcs < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 helical ramp entry arcs in wide annular island pocket, got {helical_arcs}"
        )));
    }
    Ok(())
}

fn then_inside_out_island_pocket_passes_clear_of_island(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let island_half = world.cam_boundaries.island_half_mm;
    let tool_r = world.cam_boundaries.island_tool_r_mm;
    let tp = cached_toolpath(world, 0, 0, "op_isl")?;

    for seg in &tp.segments_wcs {
        if matches!(seg.motion, SegmentMotion3D::Rapid)
            || seg.start_wcs.z.min(seg.end_wcs.z) >= -0.05
        {
            continue;
        }
        let steps = ((seg.length_mm() / 0.5).ceil() as usize).clamp(2, 32);
        for k in 0..=steps {
            let pt = seg.sample_point(k as f64 / steps as f64);
            let dx = (pt.x.abs() - island_half).max(0.0);
            let dy = (pt.y.abs() - island_half).max(0.0);
            let dist = (dx * dx + dy * dy).sqrt();
            if dist < tool_r - 0.05 {
                return Err(StepError::Assertion(format!(
                    "island pocket segment gouged central island at ({:.2}, {:.2}, {:.2}): dist={dist:.3} < tool_r={tool_r:.2}",
                    pt.x, pt.y, pt.z
                )));
            }
        }
    }
    Ok(())
}

// ── 2D Adaptive Rest Around Circular Island ──────────────────────────────────────────────────────

fn given_adaptive2d_rest_circular_island(world: &mut BddWorld) -> Result<(), StepError> {
    let rough_stl = world.rng.f64_step("rest_rough_stl_mm", 0.15, 0.30, 0.05);
    let step = tutorial_adaptive_pocket_step()
        .map_err(|e| StepError::Execution(format!("build tutorial adaptive STEP: {e}")))?;
    let doc = MonstertruckKernel
        .load_step_bytes("adap.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load tutorial adaptive STEP: {e}")))?;

    let mut setup = Setup::new("setup_1", "Top", WorkOffsetSlot::G54);
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(20.0),
        round_increment_mm: None,
    };

    let floor = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && approx_eq(origin_mm.z, 10.0, 1e-2)
            )
        })
        .ok_or_else(|| StepError::Execution("missing pocket floor face at Z=10".to_string()))?;
    let bind = doc
        .bind_face(floor.id)
        .ok_or_else(|| StepError::Execution("failed to bind pocket floor face".to_string()))?;

    let t10 = flat_endmill("t10_rough", 10, 10.0)
        .flute_length(22.0)
        .stickout(30.0)
        .build();
    let t3 = flat_endmill("t3_rest", 3, 3.0)
        .flute_length(12.0)
        .stickout(18.0)
        .build();

    let mut op1 = Operation::new_adaptive_2d("op1", "Rough");
    op1.tool_id = Some(t10.id.clone());
    op1.passes.stock_to_leave_radial = ParamLength::from_mm(rough_stl);
    op1.selections.push(GeometrySelectionItem::PlanarFace {
        binding: bind.clone(),
    });

    let mut op2 = Operation::new_adaptive_2d("op2", "Rest");
    op2.tool_id = Some(t3.id.clone());
    op2.selections
        .push(GeometrySelectionItem::PlanarFace { binding: bind });
    op2.passes.rest_machining = RestMachiningConfig {
        mode: RestMachiningMode::FromPrecedingOperations {
            source_op_ids: vec!["op1".to_string()],
        },
        rest_overlap: ParamLength::from_mm(0.30),
        min_rest_thickness: ParamLength::from_mm(0.08),
    };
    if let StrategyParams::Pocket2D(p) = op2.strategy_mut() {
        p.strategy = PocketStrategyKind::Adaptive(AdaptiveClearingParams::default());
    }

    setup.operations.push(op1);
    setup.operations.push(op2);

    let mut project = project_with_model(
        world,
        "Adaptive Rest Island",
        "adap.step",
        step.as_bytes(),
        setup,
    );
    project.ensure_tool_embedded(&t10);
    project.ensure_tool_embedded(&t3);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_boundaries.rest_island_radius_mm = 8.0; // Ø16 mm circular island in tutorial_adaptive_pocket_step
    world.cam_boundaries.rest_finish_tool_r_mm = 1.5;
    Ok(())
}

fn then_adaptive2d_rest_finishes_circular_island(world: &mut BddWorld) -> Result<(), StepError> {
    let expected_arc_r =
        world.cam_boundaries.rest_island_radius_mm + world.cam_boundaries.rest_finish_tool_r_mm;
    let tp2 = cached_toolpath(world, 0, 1, "op2")?;
    let island_fin_segs = tp2
        .segments_wcs
        .iter()
        .filter(|s| {
            matches!(
                s.motion,
                SegmentMotion3D::Arc {
                    radius_mm,
                    role: MotionRole::FinishCut,
                    ..
                } if (radius_mm - expected_arc_r).abs() < 0.05
            )
        })
        .count();
    if island_fin_segs < 4 {
        return Err(StepError::Assertion(format!(
            "Rest finish pass must emit >= 4 finishing arcs around circular island (expected r={expected_arc_r:.2}), got {island_fin_segs}"
        )));
    }
    Ok(())
}

// ── Scenarios 13 & 14: Contour2D Open-Chain Extension & Clip to Stock Bounds ─────────────────────

fn build_contour_plate_project(
    world: &mut BddWorld,
    lx: f64,
    ly: f64,
    line_x0: f64,
    line_x1: f64,
    extension_mm: f64,
    clip_to_stock: bool,
) -> Result<(ProjectDocument, CadDocument), StepError> {
    let stl = box_stl_bytes(0.0, 0.0, 0.0, lx, ly, 10.0);
    let doc = load_mesh_cad_document("stock_plate.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load stock plate STL: {e}")))?;

    let mut setup = Setup::new("s_cnt", "Contour Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(lx),
        depth_y: ParamLength::from_mm(ly),
        height_z: ParamLength::from_mm(10.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromBottom {
            bottom_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mid_y = 0.5 * ly;
    let mut sk = SketchLayer::new("sk_cnt", "Open Chain", &setup.id);
    sk.entities.push(SketchEntityEntry {
        id: "e_line".to_string(),
        name: "Open Line".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(line_x0, mid_y),
            DVec2::new(line_x1, mid_y),
        ])),
    });
    sk.rebuild_regions(None);

    let tool = flat_endmill("t_cnt_6", 1, 6.0)
        .flute_length(20.0)
        .stickout(28.0)
        .build();
    let mut op = Operation::new("op_cnt", "Open Chain Contour", OperationKind::Contour2D);
    op.tool_id = Some(tool.id.clone());
    op.selections.push(GeometrySelectionItem::SketchEntity {
        sketch_id: sk.id.clone(),
        entity_id: "e_line".to_string(),
        reverse: false,
        side_flip: false,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -3.0);
    op.passes.multiple_depths = false;
    op.linking.lead_in.enabled = false;
    if let StrategyParams::Contour2D(p) = op.strategy_mut() {
        p.compensation = ContourCompensation::CenterOff;
        p.open_chain_extension = ParamLength::from_mm(extension_mm);
        p.clip_to_stock_bounds = clip_to_stock;
    }
    setup.operations.push(op);

    let mut project = project_with_model(world, "Contour Bounds", "stock_plate.stl", &stl, setup);
    project.sketches.push(sk);
    project.ensure_tool_embedded(&tool);
    Ok((project, doc))
}

fn given_contour2d_open_chain_extension(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("cnt_ext_lx_mm", 46.0, 58.0, 2.0);
    let ly = world.rng.f64_step("cnt_ext_ly_mm", 36.0, 44.0, 2.0);
    let inset = world.rng.f64_step("cnt_ext_inset_mm", 4.0, 7.0, 1.0);
    let ext = world.rng.f64_step("cnt_ext_mm", 4.0, 8.0, 1.0);
    let x0 = inset;
    let x1 = lx - inset;

    let (project, doc) = build_contour_plate_project(world, lx, ly, x0, x1, ext, false)?;
    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_boundaries.contour_line_x0_mm = x0;
    world.cam_boundaries.contour_line_x1_mm = x1;
    world.cam_boundaries.contour_ext_mm = ext;
    Ok(())
}

fn then_contour2d_extends_tangentially(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_boundaries;
    let tp = cached_toolpath(world, 0, 0, "op_cnt")?;
    let expected_min = st.contour_line_x0_mm - st.contour_ext_mm;
    let expected_max = st.contour_line_x1_mm + st.contour_ext_mm;
    let (obs_min, obs_max) = verify_cut_x_span_within(
        &tp,
        expected_min - 1e-2,
        expected_max + 1e-2,
        "Contour2D open-chain extension",
    )?;
    if (obs_min - expected_min).abs() > 1e-3 || (obs_max - expected_max).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "open-chain extension expected [{expected_min:.3}, {expected_max:.3}], got [{obs_min:.3}, {obs_max:.3}]"
        )));
    }
    Ok(())
}

fn given_contour2d_clip_to_stock_bounds(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("cnt_clip_lx_mm", 46.0, 58.0, 2.0);
    let ly = world.rng.f64_step("cnt_clip_ly_mm", 36.0, 44.0, 2.0);
    let over = world.rng.f64_step("cnt_clip_over_mm", 8.0, 14.0, 2.0);

    let (project, doc) = build_contour_plate_project(world, lx, ly, -over, lx + over, 0.0, true)?;
    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_boundaries.contour_stock_lx_mm = lx;
    Ok(())
}

fn then_contour2d_clips_to_stock_bounds(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.cam_boundaries.contour_stock_lx_mm;
    let tp = cached_toolpath(world, 0, 0, "op_cnt")?;
    let (obs_min, obs_max) =
        verify_cut_x_span_within(&tp, -1e-3, lx + 1e-3, "Contour2D clip_to_stock_bounds")?;
    if ((obs_max - obs_min) - lx).abs() > 1e-2 {
        return Err(StepError::Assertion(format!(
            "clip_to_stock_bounds expected span [0..{lx:.2}], got [{obs_min:.4}..{obs_max:.4}]"
        )));
    }
    Ok(())
}
