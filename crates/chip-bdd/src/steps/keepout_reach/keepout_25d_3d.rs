//! 2.5D and 3D fixture/keep-out avoidance BDD steps:
//! scenarios K1–K4 (automatic rapid fixture avoidance off vs on, Avoid All Setup Fixtures
//! trimming 2.5D & 3D while ignoring spoilboard, multi-op sketch keep-out across
//! Contour/VCarve/Drill/Deburr3D/Waterline3D, and 100%-blocked EmptyToolpath).

use chip_cad::{
    CadDocument, MeshImportOptions, SurfaceKind, find_same_diameter_holes, load_mesh_cad_document,
};
use chip_cam::{
    Adaptive3DParams, BoxAnchor27, Contour2DParams, Deburr3DParams, DrillBoreParams,
    FixedBoxXyAlign, FixedBoxZAlign, FixtureBody, FixtureKind, FixtureZRef, GeometrySelectionItem,
    HeightReference, HeightSpec, HoleMachiningMode, MachiningBoundaryMode, Operation,
    OperationKind, Parallel3DParams, Pocket2DParams, PocketStrategyKind, StockConfig,
    StrategyParams, ToolContainmentMode, VCarveParams, Waterline3DParams, WcsOriginMode,
    extract_selection_features,
};
use chip_fixtures::sample_sculpted_dome_stl_bytes;
use chip_math::{DVec2, DisplayUnit, ParamLength};
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};
use chip_sim::{SimEngineKind, SimIssueKind};

use crate::{
    registry::{StepError, StepRegistry},
    steps::{
        common::{ball_endmill, box_stl_bytes, flat_endmill, make_rect_sketch, sketch_layer_all},
        params::EnableDisable,
    },
    template::StepArgs,
    world::BddWorld,
};

use super::{
    state::SketchedKeepoutCheck,
    verify::{
        verify_drill_skips_blocked_hole, verify_no_cuts_inside_keepout_rect,
        verify_unblocked_cuts_remain,
    },
};

pub(super) fn register(reg: &mut StepRegistry) {
    // K1: automatic rapid fixture avoidance disabled vs enabled
    reg.given_param(
        "automatic rapid fixture avoidance is {toggle:EnableDisable} for the setup",
        given_set_rapid_avoid_mode,
    );
    reg.then(
        "disabling automatic rapid fixture avoidance inserts zero rapid lifts and reports a fixture collision",
        then_rapid_avoid_disabled_collides,
    );
    reg.then(
        "enabling automatic rapid fixture avoidance lifts rapid moves over the clamp with zero fixture collisions",
        then_rapid_avoid_enabled_lifts_cleanly,
    );

    // K2: honest single-project 2.5D and 3D Avoid All Setup Fixtures setups
    reg.given(
        "a 2.5D block setup with an east toe clamp, an MDF spoilboard, and avoid-all-fixtures enabled",
        given_25d_block_with_clamp_and_spoilboard,
    );
    reg.given(
        "a 3D circular-dome setup with a pedestal toe clamp and avoid-all-fixtures enabled",
        given_3d_dome_with_pedestal_clamp,
    );
    reg.then_template(
        "cutting passes remove at least {min_vol:usize} mm3 of stock while ignoring the spoilboard beneath the stock",
        then_removed_volume_at_least,
    );
    reg.then_template(
        "cutting passes remove at least {min_vol:usize} mm3 of stock while avoiding the pedestal clamp",
        then_removed_volume_at_least,
    );

    // K3: sketched keep-out regions
    reg.then(
        "every operation excludes cutting moves inside its inflated keep-out region",
        then_multi_op_keepout_excludes_blocked_moves,
    );
    reg.then(
        "the drilling operation skips blocked holes with a warning",
        then_multi_op_keepout_drill_skips_blocked_hole,
    );
    reg.then(
        "every operation still cuts its remaining unblocked areas",
        then_multi_op_keepout_cuts_unblocked_areas,
    );

    // K4: 100%-excluded cutting area fails with empty-toolpath error
    reg.then(
        "toolpath generation fails with a keepout-excludes-all-geometry error",
        then_fully_blocked_empty_toolpath,
    );
}

// ── Scenario K1: Automatic rapid fixture avoidance disabled vs enabled ───────────────────────────

fn given_set_rapid_avoid_mode(
    world: &mut BddWorld,
    toggle: EnableDisable,
) -> Result<(), StepError> {
    let enabled = matches!(toggle, EnableDisable::Enable);
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    project.setups[0].auto_avoid_fixtures_on_rapids = enabled;
    world.toolpath_cache.clear();
    Ok(())
}

fn total_rapid_lifts_for_setup0(world: &BddWorld) -> Result<usize, StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let mut lifts = 0usize;
    for op_idx in 0..project.setups[0].operations.len() {
        let (_, tp) = world
            .toolpath_cache
            .get_for_operation(project, 0, op_idx, world.cad_revision)
            .ok_or_else(|| StepError::MissingState(format!("toolpath for setup 0 op {op_idx}")))?;
        lifts += tp.rapid_lifts_inserted;
    }
    Ok(lifts)
}

fn then_rapid_avoid_disabled_collides(world: &mut BddWorld) -> Result<(), StepError> {
    let clamp_id = world
        .keepout_reach
        .rapid_avoid
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rapid_avoid".to_string()))?
        .clamp_id
        .clone();
    let lifts_off = total_rapid_lifts_for_setup0(world)?;
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    let collision_off = sim.colliding_fixture_ids().contains(&clamp_id);

    if lifts_off != 0 {
        return Err(StepError::Assertion(format!(
            "expected 0 rapid lifts when disabled, got {lifts_off}"
        )));
    }
    if !collision_off {
        return Err(StepError::Assertion(
            "expected FixtureCollision on bridge clamp when automatic rapid avoidance is disabled"
                .to_string(),
        ));
    }
    Ok(())
}

fn then_rapid_avoid_enabled_lifts_cleanly(world: &mut BddWorld) -> Result<(), StepError> {
    let lifts_on = total_rapid_lifts_for_setup0(world)?;
    let collision_on = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?
        .diagnostic_counts()
        .has_kind(SimIssueKind::FixtureCollision);

    if lifts_on < 1 {
        return Err(StepError::Assertion(
            "expected >= 1 rapid lift inserted when automatic rapid avoidance is enabled"
                .to_string(),
        ));
    }
    if collision_on {
        return Err(StepError::Assertion(
            "expected 0 FixtureCollision diagnostics once automatic rapid avoidance is enabled"
                .to_string(),
        ));
    }
    Ok(())
}

// ── Scenario K2: Avoid All Setup Fixtures (split into honest 2.5D and 3D single-project setups) ──

fn given_25d_block_with_clamp_and_spoilboard(world: &mut BddWorld) -> Result<(), StepError> {
    let radial_clr = world
        .rng
        .f64_step("avoid_radial_clearance_mm", 0.8, 1.4, 0.2);
    let overhang_25d = world.rng.f64_step("clamp_25d_overhang_mm", 7.0, 9.5, 0.5);

    let mut project = ProjectDocument::new("Fixture Trimmed 2.5D");
    let tool_25d = flat_endmill("flat_6", 1, 6.0)
        .flute_length(20.0)
        .stickout(40.0)
        .build();
    project.tools.push(tool_25d.clone());
    let box_bytes = box_stl_bytes(-40.0, -30.0, -20.0, 40.0, 30.0, -1.0);
    let sha_25d = compute_sha256_hex(&box_bytes);
    project
        .models
        .push(ModelEntry::new("model_1", "block.stl", &sha_25d));
    let cad_25d = load_mesh_cad_document("block.stl", &box_bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load 2.5D block STL: {e}")))?;

    let setup = &mut project.setups[0];
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(80.0),
        depth_y: ParamLength::from_mm(60.0),
        height_z: ParamLength::from_mm(20.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    setup.auto_avoid_fixtures_on_rapids = true;
    let mut clamp =
        FixtureBody::default_toe_clamp("clamp_east", "East Toe Clamp", DVec2::new(40.0, 0.0), 0.0);
    if let FixtureKind::ToeClamp {
        nose_overhang,
        strap_height,
        stud_height_above_strap,
        ..
    } = &mut clamp.kind
    {
        *nose_overhang = ParamLength::from_mm(overhang_25d);
        *strap_height = ParamLength::from_mm(8.0);
        *stud_height_above_strap = ParamLength::from_mm(6.0);
    }
    setup.fixtures.push(clamp);
    setup
        .fixtures
        .push(FixtureBody::default_spoilboard("spoil_1", "MDF Spoilboard"));

    let sk_pkt = make_rect_sketch("sk_pkt", "Top Pocket", &setup.id, -35.0, -22.0, 70.0, 44.0);
    project.sketches.push(sk_pkt);

    let mut op_face = Operation::new("op_face", "Face Around Clamp", OperationKind::Facing);
    op_face.tool_id = Some(tool_25d.id.clone());
    op_face.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_face.heights.bottom = HeightSpec::new(HeightReference::StockTop, -1.0);
    op_face.avoid.avoid_all_fixtures = true;
    op_face.avoid.radial_clearance = ParamLength::from_mm(radial_clr);
    project.setups[0].operations.push(op_face);

    let mut op_pkt = Operation::new("op_pkt", "Pocket Around Clamp", OperationKind::Pocket2D);
    op_pkt.tool_id = Some(tool_25d.id.clone());
    op_pkt.selections.push(sketch_layer_all("sk_pkt"));
    op_pkt.heights.top = HeightSpec::new(HeightReference::StockTop, -1.0);
    op_pkt.heights.bottom = HeightSpec::new(HeightReference::StockTop, -5.0);
    op_pkt.strategy = Some(StrategyParams::Pocket2D(Pocket2DParams {
        strategy: PocketStrategyKind::ContourParallel,
        stepover: ParamLength::from_mm(2.5),
        ..Pocket2DParams::default()
    }));
    op_pkt.avoid.avoid_all_fixtures = true;
    op_pkt.avoid.radial_clearance = ParamLength::from_mm(radial_clr);
    project.setups[0].operations.push(op_pkt);

    world.project = Some(project);
    world.cad_doc = Some(cad_25d);
    world.set_primary_model_bytes("block.stl", box_bytes);
    world.set_active_setup(0);
    world.cursor.sim_plan.preferred_engine = Some(SimEngineKind::Heightmap);
    Ok(())
}

fn given_3d_dome_with_pedestal_clamp(world: &mut BddWorld) -> Result<(), StepError> {
    let radial_clr = world
        .rng
        .f64_step("avoid_radial_clearance_mm", 0.8, 1.4, 0.2);
    let overhang_3d = world.rng.f64_step("clamp_3d_overhang_mm", 9.0, 11.0, 0.5);

    let dome_stl = sample_sculpted_dome_stl_bytes();
    let cad_3d = load_mesh_cad_document(
        "sculpted_dome.stl",
        &dome_stl,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load dome STL: {e}")))?;

    let mut project = ProjectDocument::new("Fixture Trimmed 3D");
    let sha_3d = compute_sha256_hex(&dome_stl);
    project
        .models
        .push(ModelEntry::new("model_1", "sculpted_dome.stl", &sha_3d));
    let rough_tool = flat_endmill("flat_6", 1, 6.0)
        .flute_length(26.0)
        .stickout(48.0)
        .build();
    let fin_tool = ball_endmill("ball_6", 2, 6.0)
        .flute_length(26.0)
        .stickout(48.0)
        .build();
    project.tools = vec![rough_tool.clone(), fin_tool.clone()];

    let s3 = &mut project.setups[0];
    s3.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    s3.stock = crate::steps::common::relative_box_stock_z(0.0, 1.0, 0.0, 12.0);
    s3.auto_avoid_fixtures_on_rapids = true;

    let mut dome_clamp = FixtureBody::default_toe_clamp(
        "clamp_dome_east",
        "Pedestal Toe Clamp",
        DVec2::new(70.0, 35.0),
        0.0,
    );
    if let FixtureKind::ToeClamp {
        z_reference,
        z_offset,
        nose_overhang,
        strap_height,
        stud_height_above_strap,
        ..
    } = &mut dome_clamp.kind
    {
        *z_reference = FixtureZRef::StockBottom;
        *z_offset = ParamLength::from_mm(8.0);
        *nose_overhang = ParamLength::from_mm(overhang_3d);
        *strap_height = ParamLength::from_mm(10.0);
        *stud_height_above_strap = ParamLength::from_mm(8.0);
    }
    s3.fixtures.push(dome_clamp);

    let mut op_adap = Operation::new("op_adap3d", "Adaptive 3D", OperationKind::Adaptive3D);
    op_adap.tool_id = Some(rough_tool.id.clone());
    op_adap.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_adap.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 8.0);
    op_adap.passes.stock_to_leave_radial = ParamLength::from_mm(0.5);
    op_adap.passes.stock_to_leave_axial = ParamLength::from_mm(0.3);
    let mut adap_p = Adaptive3DParams {
        max_roughing_stepdown: ParamLength::from_mm(6.0),
        fine_stepdown: ParamLength::from_mm(0.0),
        ..Default::default()
    };
    adap_p.boundary.boundary_mode = MachiningBoundaryMode::ModelBoundingBox;
    adap_p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
    op_adap.strategy = Some(StrategyParams::Adaptive3D(adap_p));
    op_adap.avoid.avoid_all_fixtures = true;
    op_adap.avoid.radial_clearance = ParamLength::from_mm(radial_clr);
    project.setups[0].operations.push(op_adap);

    let mut op_par = Operation::new("op_par3d", "Parallel 3D", OperationKind::Parallel3D);
    op_par.tool_id = Some(fin_tool.id.clone());
    op_par.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_par.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 8.0);
    let mut par_p = Parallel3DParams {
        stepover: ParamLength::from_mm(2.0),
        use_cusp_height: false,
        ..Default::default()
    };
    par_p.boundary.boundary_mode = MachiningBoundaryMode::ModelBoundingBox;
    par_p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
    op_par.strategy = Some(StrategyParams::Parallel3D(par_p));
    op_par.avoid.avoid_all_fixtures = true;
    op_par.avoid.radial_clearance = ParamLength::from_mm(radial_clr);
    project.setups[0].operations.push(op_par);

    world.project = Some(project);
    world.cad_doc = Some(cad_3d);
    world.set_primary_model_bytes("sculpted_dome.stl", dome_stl);
    world.set_active_setup(0);
    Ok(())
}

fn then_removed_volume_at_least(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let min_vol = args.usize("min_vol")? as f64;
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    if sim.removed_volume_mm3 < min_vol {
        return Err(StepError::Assertion(format!(
            "removed {:.1} mm³ < expected minimum {min_vol:.1} mm³",
            sim.removed_volume_mm3
        )));
    }
    Ok(())
}

// ── Scenario K3 (H13): Honest per-strategy sketched keep-out on the real Given project ──────────

pub(crate) fn setup_sketched_partial_keepout_on_active_op(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let radial_clr = world.rng.f64_step("radial_clearance_mm", 1.0, 1.6, 0.2);

    let (setup_id, op_kind, tool_r) = {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup {setup_idx}")))?;
        let op = setup
            .operations
            .get(op_idx)
            .ok_or_else(|| StepError::MissingState(format!("op {op_idx}")))?;
        let r = op
            .tool_id
            .as_ref()
            .and_then(|tid| project.tool(tid))
            .map_or(3.0, |t| 0.5 * t.geometry.cutting_diameter_mm());
        (setup.id.clone(), op.kind, r)
    };

    match op_kind {
        OperationKind::Contour2D => {
            let contour_depth = world.rng.f64_step("contour_depth_mm", 3.0, 5.0, 0.5);
            let sk_part = make_rect_sketch(
                "sk_part",
                "Part Profile",
                &setup_id,
                -40.0,
                -25.0,
                80.0,
                50.0,
            );
            let sk_avoid =
                make_rect_sketch("sk_avoid", "Keep-Out", &setup_id, 30.0, -12.0, 20.0, 24.0);
            let cad_empty = CadDocument::empty();

            let (ox, oy) = {
                let project = world
                    .project
                    .as_mut()
                    .ok_or_else(|| StepError::MissingState("project".to_string()))?;
                let setup = &mut project.setups[setup_idx];
                setup.wcs.origin = WcsOriginMode::StockBoxPoint {
                    anchor: BoxAnchor27::TOP_CENTER,
                };
                setup.stock = StockConfig::FixedBox {
                    width_x: ParamLength::from_mm(120.0),
                    depth_y: ParamLength::from_mm(80.0),
                    height_z: ParamLength::from_mm(15.0),
                    xy_align: FixedBoxXyAlign::CenterXy,
                    z_align: FixedBoxZAlign::CenterZ,
                };
                project.sketches.push(sk_part);
                project.sketches.push(sk_avoid);
                let rs = project.setups[setup_idx]
                    .resolve_with_sketches(&cad_empty, &project.sketches, DisplayUnit::Millimeter)
                    .map_err(|e| {
                        StepError::Execution(format!("resolve contour keepout setup: {e}"))
                    })?;
                let op = &mut project.setups[setup_idx].operations[op_idx];
                op.selections = vec![sketch_layer_all("sk_part")];
                op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -contour_depth);
                op.strategy = Some(StrategyParams::Contour2D(Contour2DParams::default()));
                op.avoid.selections.push(sketch_layer_all("sk_avoid"));
                op.avoid.radial_clearance = ParamLength::from_mm(radial_clr);
                (rs.frame.origin_mm.x, rs.frame.origin_mm.y)
            };

            world
                .keepout_reach
                .sketched_keepouts
                .push(SketchedKeepoutCheck {
                    setup_idx,
                    op_idx,
                    label: "Contour2D".to_string(),
                    rect_wcs: [30.0 - ox, -12.0 - oy, 50.0 - ox, 12.0 - oy],
                    min_clearance_mm: tool_r + radial_clr - 0.15,
                    min_passes: 1,
                    drill_total_holes: None,
                });
            Ok(())
        }
        OperationKind::VCarve => {
            let sk_v = make_rect_sketch("sk_vstrip", "V-Strip", &setup_id, -40.0, -4.0, 80.0, 8.0);
            let sk_v_avoid =
                make_rect_sketch("sk_vavoid", "V-Avoid", &setup_id, -5.0, -10.0, 10.0, 20.0);
            let cad_empty = CadDocument::empty();

            let (ox, oy) = {
                let project = world
                    .project
                    .as_mut()
                    .ok_or_else(|| StepError::MissingState("project".to_string()))?;
                let setup = &mut project.setups[setup_idx];
                setup.wcs.origin = WcsOriginMode::StockBoxPoint {
                    anchor: BoxAnchor27::TOP_CENTER,
                };
                setup.stock = StockConfig::FixedBox {
                    width_x: ParamLength::from_mm(120.0),
                    depth_y: ParamLength::from_mm(80.0),
                    height_z: ParamLength::from_mm(15.0),
                    xy_align: FixedBoxXyAlign::CenterXy,
                    z_align: FixedBoxZAlign::CenterZ,
                };
                project.sketches.push(sk_v);
                project.sketches.push(sk_v_avoid);
                let rs = project.setups[setup_idx]
                    .resolve_with_sketches(&cad_empty, &project.sketches, DisplayUnit::Millimeter)
                    .map_err(|e| {
                        StepError::Execution(format!("resolve vcarve keepout setup: {e}"))
                    })?;
                let op = &mut project.setups[setup_idx].operations[op_idx];
                op.selections = vec![sketch_layer_all("sk_vstrip")];
                op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -4.0);
                op.strategy = Some(StrategyParams::VCarve(VCarveParams::default()));
                op.avoid.selections.push(sketch_layer_all("sk_vavoid"));
                op.avoid.radial_clearance = ParamLength::from_mm(radial_clr);
                (rs.frame.origin_mm.x, rs.frame.origin_mm.y)
            };

            world
                .keepout_reach
                .sketched_keepouts
                .push(SketchedKeepoutCheck {
                    setup_idx,
                    op_idx,
                    label: "VCarve".to_string(),
                    rect_wcs: [-5.0 - ox, -10.0 - oy, 5.0 - ox, 10.0 - oy],
                    min_clearance_mm: tool_r + radial_clr - 0.15,
                    min_passes: 2,
                    drill_total_holes: None,
                });
            Ok(())
        }
        OperationKind::DrillBore => {
            let doc = world
                .cad_doc
                .as_ref()
                .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?
                .clone();
            let r3_seed = doc
                .faces
                .iter()
                .find(|f| {
                    matches!(
                        f.surface,
                        SurfaceKind::Cylinder {
                            radius_mm,
                            is_internal: true,
                            ..
                        } if (radius_mm - 3.0).abs() < 1e-3
                    )
                })
                .ok_or_else(|| StepError::Execution("missing Ø6mm hole on bracket".to_string()))?
                .id;
            let mut hole_items = Vec::new();
            for fid in find_same_diameter_holes(&doc, r3_seed, 1e-3, 1e-3) {
                let binding = doc
                    .bind_face(fid)
                    .ok_or_else(|| StepError::Execution("bind bracket hole failed".to_string()))?;
                hole_items.push(GeometrySelectionItem::CylindricalHole { binding });
            }

            let project = world
                .project
                .as_mut()
                .ok_or_else(|| StepError::MissingState("project".to_string()))?;
            let rs = project.setups[setup_idx]
                .resolve(&doc, DisplayUnit::Millimeter)
                .map_err(|e| StepError::Execution(format!("resolve bracket drill setup: {e}")))?;
            let sum = extract_selection_features(&doc, &rs, &hole_items)
                .map_err(|e| StepError::Execution(format!("extract hole features: {e}")))?;
            let total_holes = sum.features.len();
            let first_hole_xy = match sum.features.first() {
                Some(chip_cam::ExtractedFeature25D::CylindricalHole { center_wcs, .. }) => {
                    *center_wcs
                }
                _ => {
                    return Err(StepError::Execution(
                        "expected cylindrical hole feature on bracket".to_string(),
                    ));
                }
            };

            let sk_hole_avoid = make_rect_sketch(
                "sk_hole_avoid",
                "Clamp Over Hole 1",
                &setup_id,
                first_hole_xy.x - 7.0,
                first_hole_xy.y - 7.0,
                14.0,
                14.0,
            );
            project.sketches.push(sk_hole_avoid);
            let op = &mut project.setups[setup_idx].operations[op_idx];
            op.selections = hole_items;
            op.strategy = Some(StrategyParams::DrillBore(DrillBoreParams {
                mode: HoleMachiningMode::Drill,
                ..DrillBoreParams::default()
            }));
            op.avoid.selections.push(sketch_layer_all("sk_hole_avoid"));

            world
                .keepout_reach
                .sketched_keepouts
                .push(SketchedKeepoutCheck {
                    setup_idx,
                    op_idx,
                    label: "DrillBore".to_string(),
                    rect_wcs: [
                        first_hole_xy.x - 7.0,
                        first_hole_xy.y - 7.0,
                        first_hole_xy.x + 7.0,
                        first_hole_xy.y + 7.0,
                    ],
                    min_clearance_mm: 0.0,
                    min_passes: total_holes.saturating_sub(1),
                    drill_total_holes: Some(total_holes),
                });
            Ok(())
        }
        OperationKind::Deburr3D => {
            let doc = world
                .cad_doc
                .as_ref()
                .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?
                .clone();
            let r3_seed = doc
                .faces
                .iter()
                .find(|f| {
                    matches!(
                        f.surface,
                        SurfaceKind::Cylinder {
                            radius_mm,
                            is_internal: true,
                            ..
                        } if (radius_mm - 3.0).abs() < 1e-3
                    )
                })
                .ok_or_else(|| StepError::Execution("missing Ø6mm hole on bracket".to_string()))?
                .id;
            let hole_binding = doc
                .bind_face(r3_seed)
                .ok_or_else(|| StepError::Execution("bind bracket hole failed".to_string()))?;

            let project = world
                .project
                .as_mut()
                .ok_or_else(|| StepError::MissingState("project".to_string()))?;
            let rs = project.setups[setup_idx]
                .resolve(&doc, DisplayUnit::Millimeter)
                .map_err(|e| StepError::Execution(format!("resolve bracket deburr setup: {e}")))?;
            let sum = extract_selection_features(
                &doc,
                &rs,
                &[GeometrySelectionItem::CylindricalHole {
                    binding: hole_binding,
                }],
            )
            .map_err(|e| StepError::Execution(format!("extract hole features: {e}")))?;
            let hole_xy = match sum.features.first() {
                Some(chip_cam::ExtractedFeature25D::CylindricalHole { center_wcs, .. }) => {
                    *center_wcs
                }
                _ => {
                    return Err(StepError::Execution(
                        "expected cylindrical hole feature on bracket".to_string(),
                    ));
                }
            };

            let sk_avoid = make_rect_sketch(
                "sk_deburr_avoid",
                "Deburr Keep-Out",
                &setup_id,
                hole_xy.x - 7.0,
                hole_xy.y - 7.0,
                14.0,
                14.0,
            );
            project.sketches.push(sk_avoid);
            let op = &mut project.setups[setup_idx].operations[op_idx];
            op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
            op.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams::default()));
            op.avoid
                .selections
                .push(sketch_layer_all("sk_deburr_avoid"));
            op.avoid.radial_clearance = ParamLength::from_mm(radial_clr);

            world
                .keepout_reach
                .sketched_keepouts
                .push(SketchedKeepoutCheck {
                    setup_idx,
                    op_idx,
                    label: "Deburr3D".to_string(),
                    rect_wcs: [
                        hole_xy.x - 7.0,
                        hole_xy.y - 7.0,
                        hole_xy.x + 7.0,
                        hole_xy.y + 7.0,
                    ],
                    min_clearance_mm: tool_r + radial_clr - 0.15,
                    min_passes: 1,
                    drill_total_holes: None,
                });
            Ok(())
        }
        OperationKind::Waterline3D => {
            let dome_r = world
                .cursor
                .model_features
                .as_ref()
                .and_then(|f| f.outer_radius_mm)
                .unwrap_or(18.0);
            let rx0 = 4.0;
            let ry0 = -(dome_r + 12.0);
            let rw = dome_r + 14.0;
            let rh = 2.0 * (dome_r + 12.0);
            let sk_right =
                make_rect_sketch("sk_right", "Right Half Avoid", &setup_id, rx0, ry0, rw, rh);

            let project = world
                .project
                .as_mut()
                .ok_or_else(|| StepError::MissingState("project".to_string()))?;
            project.sketches.push(sk_right);
            let op = &mut project.setups[setup_idx].operations[op_idx];
            op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 6.0);
            op.passes.max_stepdown = ParamLength::from_mm(4.0);
            op.strategy = Some(StrategyParams::Waterline3D(Waterline3DParams::default()));
            op.avoid.selections.push(sketch_layer_all("sk_right"));

            world
                .keepout_reach
                .sketched_keepouts
                .push(SketchedKeepoutCheck {
                    setup_idx,
                    op_idx,
                    label: "Waterline3D".to_string(),
                    rect_wcs: [rx0, ry0, rx0 + rw, ry0 + rh],
                    min_clearance_mm: (tool_r - 0.25).max(0.0),
                    min_passes: 0,
                    drill_total_holes: None,
                });
            Ok(())
        }
        other => Err(StepError::InvalidParameter(format!(
            "sketched-partial-avoidance keep-out is not configured for operation kind {other:?}"
        ))),
    }
}

fn then_multi_op_keepout_excludes_blocked_moves(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    if world.keepout_reach.sketched_keepouts.is_empty() {
        return Err(StepError::MissingState("sketched_keepouts".to_string()));
    }
    for chk in &world.keepout_reach.sketched_keepouts {
        let (_, tp) = world
            .toolpath_cache
            .get_for_operation(project, chk.setup_idx, chk.op_idx, world.cad_revision)
            .ok_or_else(|| StepError::MissingState(format!("toolpath for {}", chk.label)))?;
        verify_no_cuts_inside_keepout_rect(&chk.label, &tp, chk.rect_wcs, chk.min_clearance_mm)?;
    }
    Ok(())
}

fn then_multi_op_keepout_drill_skips_blocked_hole(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let chk = world
        .keepout_reach
        .sketched_keepouts
        .iter()
        .find(|c| c.drill_total_holes.is_some())
        .ok_or_else(|| StepError::MissingState("drilling sketched keepout".to_string()))?;
    let total_holes = chk.drill_total_holes.unwrap_or(0);
    let (_, tp) = world
        .toolpath_cache
        .get_for_operation(project, chk.setup_idx, chk.op_idx, world.cad_revision)
        .ok_or_else(|| StepError::MissingState("drilling toolpath".to_string()))?;
    verify_drill_skips_blocked_hole(&tp, total_holes)
}

fn then_multi_op_keepout_cuts_unblocked_areas(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    if world.keepout_reach.sketched_keepouts.is_empty() {
        return Err(StepError::MissingState("sketched_keepouts".to_string()));
    }
    for chk in &world.keepout_reach.sketched_keepouts {
        let (_, tp) = world
            .toolpath_cache
            .get_for_operation(project, chk.setup_idx, chk.op_idx, world.cad_revision)
            .ok_or_else(|| StepError::MissingState(format!("toolpath for {}", chk.label)))?;
        verify_unblocked_cuts_remain(&chk.label, &tp, chk.min_passes)?;
    }
    Ok(())
}

// ── Scenario K4: 100%-excluded cutting area returns EmptyToolpath ────────────────────────────────

pub(crate) fn then_fully_blocked_empty_toolpath(world: &mut BddWorld) -> Result<(), StepError> {
    let err_msg = world
        .cam_2d
        .last_gen_errors
        .first()
        .map(|(_, m)| m.as_str());
    match err_msg {
        Some(msg) if msg.to_ascii_lowercase().contains("empty toolpath") => Ok(()),
        other => Err(StepError::Assertion(format!(
            "expected EmptyToolpath error when keep-out covers entire area, got {other:?}"
        ))),
    }
}
