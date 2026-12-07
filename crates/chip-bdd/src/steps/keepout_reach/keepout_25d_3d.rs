//! 2.5D and 3D fixture/keep-out avoidance BDD steps:
//! scenarios K1–K4 (automatic rapid fixture avoidance off vs on, Avoid All Setup Fixtures
//! trimming 2.5D & 3D while ignoring spoilboard, multi-op sketch keep-out across
//! Contour/VCarve/Drill/Deburr3D/Waterline3D, and 100%-blocked EmptyToolpath).

use chip_cad::{
    CadDocument, CadKernel, MeshImportOptions, MonstertruckKernel, SurfaceKind,
    find_same_diameter_holes, load_mesh_cad_document,
};
use chip_cam::{
    Adaptive3DParams, BoxAnchor27, Contour2DParams, Deburr3DParams, DrillBoreParams,
    FixedBoxXyAlign, FixedBoxZAlign, FixtureBody, FixtureKind, FixtureZRef, GeometrySelectionItem,
    HeightReference, HeightSpec, HoleMachiningMode, MachiningBoundaryMode, Operation,
    OperationKind, Parallel3DParams, Pocket2DParams, PocketStrategyKind, Scallop3DParams,
    SegmentMotion3D, Setup, StockConfig, StrategyParams, ToolContainmentMode, VCarveParams,
    Waterline3DParams, WcsOriginMode, WorkOffsetSlot, extract_selection_features,
};
use chip_fixtures::{sample_multi_feature_bracket_step, sample_sculpted_dome_stl_bytes};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, DisplayUnit, ParamLength};
use chip_project::{
    ModelEntry, ProjectDocument, ToolpathCache, compute_sha256_hex, generate_project_blocking,
};
use chip_sim::{SimEngineKind, SimIssueKind, SimResolution, SimVerificationConfig};

use crate::{
    registry::{StepError, StepRegistry},
    steps::{
        cad::build_parametric_plate_step,
        common::{
            ball_endmill, box_stl_bytes, chamfer_mill, flat_endmill, generate_for_project,
            generate_project_for_world, make_rect_sketch, make_single_setup_project,
            simulate_project_setup, simulate_setup_for_world, sketch_layer_all, twist_drill,
        },
    },
    world::BddWorld,
};

use super::{
    state::{FixtureTrim25d3dState, FixtureTrimSimCheck, MultiOpKeepoutState, RapidAvoidState},
    verify::verify_no_cuts_inside_keepout_rect,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // K1
    reg.given(
        "a setup with multiple drilled holes and a toe clamp positioned across the rapid path between holes",
        given_drill_holes_with_bridge_clamp,
    );
    reg.when(
        "I generate toolpaths with automatic rapid fixture avoidance disabled",
        when_gen_rapid_avoid_disabled,
    );
    reg.when(
        "I simulate the setup with automatic rapid fixture avoidance disabled",
        when_sim_rapid_avoid_disabled,
    );
    reg.when(
        "I generate toolpaths with automatic rapid fixture avoidance enabled",
        when_gen_rapid_avoid_enabled,
    );
    reg.when(
        "I simulate the setup with automatic rapid fixture avoidance enabled",
        when_sim_rapid_avoid_enabled,
    );
    reg.then(
        "disabling automatic rapid fixture avoidance inserts zero rapid lifts and reports a fixture collision",
        then_rapid_avoid_disabled_collides,
    );
    reg.then(
        "enabling automatic rapid fixture avoidance lifts rapid moves over the clamp with zero fixture collisions",
        then_rapid_avoid_enabled_lifts_cleanly,
    );

    // K2
    reg.given(
        "2.5D and 3D setups with workholding clamps overlapping the machining zone, a spoilboard beneath the stock, and Avoid All Setup Fixtures enabled",
        given_fixture_trimmed_25d_and_3d,
    );
    reg.when(
        "I generate toolpaths for the fixture-trimmed 2.5D and 3D setups",
        when_gen_fixture_trimmed_25d_and_3d,
    );
    reg.when(
        "I simulate the fixture-trimmed 2.5D and 3D setups",
        when_sim_fixture_trimmed_25d_and_3d,
    );
    reg.then(
        "cutting passes remove expected material while ignoring the spoilboard beneath the stock",
        then_fixture_trimmed_removes_expected_material,
    );
    reg.then(
        "fixture-trimmed simulations report zero fixture collisions or rapid crashes",
        then_fixture_trimmed_zero_collisions_and_crashes,
    );

    // K3
    reg.given(
        "contour, V-Carve, drilling, 3D surfacing, and 3D edge deburring operations paired with sketched keep-out regions",
        given_multi_op_keepout_scenarios,
    );
    reg.when(
        "I generate toolpaths for all keep-out protected operations",
        when_gen_multi_op_keepout,
    );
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

    // K4
    reg.given(
        "a 3D surfacing operation whose keep-out region covers the entire machining area",
        given_fully_blocked_keepout_op,
    );
    reg.then(
        "toolpath generation fails with an empty toolpath error",
        then_fully_blocked_empty_toolpath,
    );
}

// ── Scenario K1: Automatic rapid fixture avoidance off vs on ─────────────────────────────────────

fn given_drill_holes_with_bridge_clamp(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("plate_x_mm", 90.0, 110.0, 5.0);
    let ly = world.rng.f64_step("plate_y_mm", 70.0, 90.0, 5.0);
    let lz = world.rng.f64_step("plate_z_mm", 14.0, 18.0, 2.0);
    let hole_r = 3.0;
    let margin = 15.0;
    let holes = [
        (margin, margin, hole_r),
        (lx - margin, margin, hole_r),
        (lx - margin, ly - margin, hole_r),
        (margin, ly - margin, hole_r),
    ];
    let step = build_parametric_plate_step(
        "rapid_avoid_plate.step",
        [lx, ly, lz],
        0.0,
        &holes,
        &[],
        false,
    )?;
    let cad_doc = MonstertruckKernel
        .load_step_bytes(
            "rapid_avoid_plate.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load parametric plate STEP: {e}")))?;

    let drill = twist_drill("drill_6", 1, 6.0).stickout(40.0).build();
    let retract_z = world.rng.f64_step("retract_z_mm", 3.5, 4.5, 0.5);
    let strap_h = world.rng.f64_step("strap_height_mm", 7.0, 10.0, 1.0);
    let stud_h = world.rng.f64_step("stud_height_mm", 8.0, 12.0, 1.0);

    let mut project = ProjectDocument::new("Rapid Fixture Avoidance");
    let sha = compute_sha256_hex(step.as_bytes());
    project
        .models
        .push(ModelEntry::new("model_1", "rapid_avoid_plate.step", &sha));
    project.tools.push(drill.clone());
    let setup = &mut project.setups[0];
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };

    let seed_hole = cad_doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    radius_mm,
                    is_internal: true,
                    ..
                } if (radius_mm - hole_r).abs() < 1e-2
            )
        })
        .ok_or_else(|| StepError::Execution("failed to find cylindrical hole face".to_string()))?
        .id;

    let mut hole_items = Vec::new();
    for fid in find_same_diameter_holes(&cad_doc, seed_hole, 1e-2, 1e-2) {
        let binding = cad_doc
            .bind_face(fid)
            .ok_or_else(|| StepError::Execution("bind hole face failed".to_string()))?;
        hole_items.push(GeometrySelectionItem::CylindricalHole { binding });
    }

    let mut op = Operation::new("op_drill_4", "Drill 4 Holes", OperationKind::DrillBore);
    op.tool_id = Some(drill.id.clone());
    op.selections = hole_items;
    op.heights.retract = HeightSpec::new(HeightReference::StockTop, retract_z);
    op.heights.feed = HeightSpec::new(HeightReference::StockTop, 2.0);
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -5.0);
    op.strategy = Some(StrategyParams::DrillBore(DrillBoreParams {
        mode: HoleMachiningMode::Drill,
        ..DrillBoreParams::default()
    }));
    project.setups[0].operations.push(op);

    // Generate baseline without fixtures to locate the longest horizontal rapid between holes
    let mut base_cache = ToolpathCache::new(16);
    let base_batch = generate_project_blocking(&mut project, &cad_doc, &mut base_cache, 1);
    if !base_batch.is_ok() || base_batch.generated.is_empty() {
        return Err(StepError::Execution(format!(
            "baseline drill generation failed: {:?}",
            base_batch.errors
        )));
    }
    let longest_rapid = base_batch
        .generated
        .iter()
        .flat_map(|(_, _, tp)| tp.segments_wcs.iter())
        .filter(|seg| matches!(seg.motion, SegmentMotion3D::Rapid))
        .max_by(|a, b| {
            let la = (a.end_wcs.x - a.start_wcs.x).hypot(a.end_wcs.y - a.start_wcs.y);
            let lb = (b.end_wcs.x - b.start_wcs.x).hypot(b.end_wcs.y - b.start_wcs.y);
            la.total_cmp(&lb)
        })
        .ok_or_else(|| {
            StepError::Execution("no horizontal rapid found between holes".to_string())
        })?;

    let dxy = DVec2::new(
        longest_rapid.end_wcs.x - longest_rapid.start_wcs.x,
        longest_rapid.end_wcs.y - longest_rapid.start_wcs.y,
    );
    let mid = longest_rapid.start_wcs.lerp(longest_rapid.end_wcs, 0.5);
    let perp_yaw_deg = dxy.y.atan2(dxy.x).to_degrees() + 90.0;
    let clamp_id = "bridge_clamp".to_string();
    let mut clamp = FixtureBody::default_toe_clamp(
        clamp_id.clone(),
        "Bridge Toe Clamp",
        DVec2::new(mid.x, mid.y),
        perp_yaw_deg,
    );
    if let FixtureKind::ToeClamp {
        strap_length,
        strap_width,
        strap_height,
        stud_height_above_strap,
        ..
    } = &mut clamp.kind
    {
        *strap_length = ParamLength::from_mm(22.0);
        *strap_width = ParamLength::from_mm(8.0);
        *strap_height = ParamLength::from_mm(strap_h);
        *stud_height_above_strap = ParamLength::from_mm(stud_h);
    }
    project.setups[0].fixtures.push(clamp);

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.set_primary_model_bytes("rapid_avoid_plate.step", step.into_bytes());
    world.active_setup_idx = 0;
    world.keepout_reach.rapid_avoid = Some(RapidAvoidState {
        clamp_id,
        lifts_off: 0,
        lifts_on: 0,
        collision_off: false,
        collision_on: false,
    });
    Ok(())
}

fn generate_rapid_avoid_mode(world: &mut BddWorld, enabled: bool) -> Result<(), StepError> {
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.setups[0].auto_avoid_fixtures_on_rapids = enabled;
    }
    world.toolpath_cache = ToolpathCache::new(16);
    let batch = generate_project_for_world(world, None, None)?;
    if !batch.is_ok() {
        return Err(StepError::Execution(format!(
            "auto_avoid={enabled} gen failed: {:?}",
            batch.errors
        )));
    }
    let lifts: usize = batch
        .generated
        .iter()
        .map(|(_, _, tp)| tp.rapid_lifts_inserted)
        .sum();
    let st = world
        .keepout_reach
        .rapid_avoid
        .as_mut()
        .ok_or_else(|| StepError::MissingState("rapid_avoid".to_string()))?;
    if enabled {
        st.lifts_on = lifts;
    } else {
        st.lifts_off = lifts;
    }
    Ok(())
}

fn when_gen_rapid_avoid_disabled(world: &mut BddWorld) -> Result<(), StepError> {
    generate_rapid_avoid_mode(world, false)
}

fn when_sim_rapid_avoid_disabled(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = simulate_setup_for_world(
        world,
        0,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    )?;
    let st = world
        .keepout_reach
        .rapid_avoid
        .as_mut()
        .ok_or_else(|| StepError::MissingState("rapid_avoid".to_string()))?;
    st.collision_off = sim.colliding_fixture_ids().contains(&st.clamp_id);
    Ok(())
}

fn when_gen_rapid_avoid_enabled(world: &mut BddWorld) -> Result<(), StepError> {
    generate_rapid_avoid_mode(world, true)
}

fn when_sim_rapid_avoid_enabled(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = simulate_setup_for_world(
        world,
        0,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    )?;
    let st = world
        .keepout_reach
        .rapid_avoid
        .as_mut()
        .ok_or_else(|| StepError::MissingState("rapid_avoid".to_string()))?;
    st.collision_on = sim
        .diagnostic_counts()
        .has_kind(SimIssueKind::FixtureCollision);
    Ok(())
}

fn then_rapid_avoid_disabled_collides(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .rapid_avoid
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rapid_avoid".to_string()))?;

    if st.lifts_off != 0 {
        return Err(StepError::Assertion(format!(
            "expected 0 rapid lifts when disabled, got {}",
            st.lifts_off
        )));
    }
    if !st.collision_off {
        return Err(StepError::Assertion(
            "expected FixtureCollision on bridge clamp when automatic rapid avoidance is disabled"
                .to_string(),
        ));
    }
    Ok(())
}

fn then_rapid_avoid_enabled_lifts_cleanly(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .rapid_avoid
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rapid_avoid".to_string()))?;

    if st.lifts_on < 1 {
        return Err(StepError::Assertion(
            "expected >= 1 rapid lift inserted when automatic rapid avoidance is enabled"
                .to_string(),
        ));
    }
    if st.collision_on {
        return Err(StepError::Assertion(
            "expected 0 FixtureCollision diagnostics once automatic rapid avoidance is enabled"
                .to_string(),
        ));
    }
    Ok(())
}

// ── Scenario K2: Avoid All Setup Fixtures trims 2.5D & 3D while ignoring spoilboard ──────────────

fn given_fixture_trimmed_25d_and_3d(world: &mut BddWorld) -> Result<(), StepError> {
    let radial_clr = world
        .rng
        .f64_step("avoid_radial_clearance_mm", 0.8, 1.4, 0.2);
    let overhang_25d = world.rng.f64_step("clamp_25d_overhang_mm", 7.0, 9.5, 0.5);
    let overhang_3d = world.rng.f64_step("clamp_3d_overhang_mm", 9.0, 11.0, 0.5);

    // 1. 2.5D Facing + Pocket2D with east toe clamp + spoilboard beneath stock
    let mut project_25d = ProjectDocument::new("Fixture Trimmed 2.5D");
    let tool_25d = flat_endmill("flat_6", 1, 6.0)
        .flute_length(20.0)
        .stickout(40.0)
        .build();
    project_25d.tools.push(tool_25d.clone());
    let box_bytes = box_stl_bytes(-40.0, -30.0, -20.0, 40.0, 30.0, -1.0);
    let sha_25d = compute_sha256_hex(&box_bytes);
    project_25d
        .models
        .push(ModelEntry::new("model_1", "block.stl", &sha_25d));
    let cad_25d = load_mesh_cad_document("block.stl", &box_bytes, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load 2.5D block STL: {e}")))?;

    let setup = &mut project_25d.setups[0];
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
    project_25d.sketches.push(sk_pkt);

    let mut op_face = Operation::new("op_face", "Face Around Clamp", OperationKind::Facing);
    op_face.tool_id = Some(tool_25d.id.clone());
    op_face.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_face.heights.bottom = HeightSpec::new(HeightReference::StockTop, -1.0);
    op_face.avoid.avoid_all_fixtures = true;
    op_face.avoid.radial_clearance = ParamLength::from_mm(radial_clr);
    project_25d.setups[0].operations.push(op_face);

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
    project_25d.setups[0].operations.push(op_pkt);

    // 2. 3D Adaptive + Parallel on sculpted dome with pedestal toe clamp
    let dome_stl = sample_sculpted_dome_stl_bytes();
    let cad_3d = load_mesh_cad_document(
        "sculpted_dome.stl",
        &dome_stl,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load dome STL: {e}")))?;

    let mut project_3d = ProjectDocument::new("Fixture Trimmed 3D");
    let sha_3d = compute_sha256_hex(&dome_stl);
    project_3d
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
    project_3d.tools = vec![rough_tool.clone(), fin_tool.clone()];

    let s3 = &mut project_3d.setups[0];
    s3.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    s3.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(1.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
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
    project_3d.setups[0].operations.push(op_adap);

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
    project_3d.setups[0].operations.push(op_par);

    world.keepout_reach.fixture_trim_25d_3d = Some(FixtureTrim25d3dState {
        project_25d,
        cad_25d,
        bytes_25d: box_bytes,
        cache_25d: ToolpathCache::new(16),
        project_3d,
        cad_3d,
        bytes_3d: dome_stl,
        cache_3d: ToolpathCache::new(16),
        checks: Vec::new(),
    });
    Ok(())
}

fn when_gen_fixture_trimmed_25d_and_3d(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .keepout_reach
        .fixture_trim_25d_3d
        .take()
        .ok_or_else(|| StepError::MissingState("fixture_trim_25d_3d".to_string()))?;

    let rep_25d = generate_for_project(
        world,
        &mut st.project_25d,
        &st.cad_25d,
        1,
        &mut st.cache_25d,
        Some(("block.stl", st.bytes_25d.as_slice())),
    )?;
    if !rep_25d.is_ok() {
        return Err(StepError::Execution(format!(
            "2.5D Facing+Pocket generation errors: {:?}",
            rep_25d.errors
        )));
    }
    let rep_3d = generate_for_project(
        world,
        &mut st.project_3d,
        &st.cad_3d,
        1,
        &mut st.cache_3d,
        Some(("sculpted_dome.stl", st.bytes_3d.as_slice())),
    )?;
    if !rep_3d.is_ok() {
        return Err(StepError::Execution(format!(
            "3D Adaptive+Parallel generation errors: {:?}",
            rep_3d.errors
        )));
    }
    world.keepout_reach.fixture_trim_25d_3d = Some(st);
    Ok(())
}

fn when_sim_fixture_trimmed_25d_and_3d(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .keepout_reach
        .fixture_trim_25d_3d
        .take()
        .ok_or_else(|| StepError::MissingState("fixture_trim_25d_3d".to_string()))?;
    st.checks.clear();
    world.driver_sim_results.clear();

    for (label, proj, cad, cache, model_ref, min_removed, check_target_gouges) in [
        (
            "2.5D Facing+Pocket",
            &st.project_25d,
            &st.cad_25d,
            &st.cache_25d,
            Some(("block.stl", st.bytes_25d.as_slice())),
            5_000.0,
            false,
        ),
        (
            "3D Adaptive+Parallel",
            &st.project_3d,
            &st.cad_3d,
            &st.cache_3d,
            Some(("sculpted_dome.stl", st.bytes_3d.as_slice())),
            20_000.0,
            true,
        ),
    ] {
        for engine in [SimEngineKind::Heightmap, SimEngineKind::TriDexel] {
            let sim = simulate_project_setup(world, proj, cad, cache, model_ref, engine)?;
            let counts = sim.diagnostic_counts();
            st.checks.push(FixtureTrimSimCheck {
                label: format!("{label} ({engine:?})"),
                fixture_collisions: counts.fixture_collision,
                rapid_hits: counts.rapid_into_stock,
                target_gouges: counts.target_model_gouge,
                check_target_gouges,
                removed_volume_mm3: sim.removed_volume_mm3,
                min_expected_removed_mm3: min_removed,
            });
            if check_target_gouges {
                world.driver_sim_results.push(sim);
            }
        }
    }
    world.keepout_reach.fixture_trim_25d_3d = Some(st);
    Ok(())
}

fn then_fixture_trimmed_removes_expected_material(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .fixture_trim_25d_3d
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fixture_trim_25d_3d".to_string()))?;
    if st.checks.len() != 4 {
        return Err(StepError::Assertion(format!(
            "expected 4 fixture-trim simulation checks, got {}",
            st.checks.len()
        )));
    }
    for chk in &st.checks {
        if chk.removed_volume_mm3 <= chk.min_expected_removed_mm3 {
            return Err(StepError::Assertion(format!(
                "{}: removed {:.1} mm³ <= {:.1} mm³ (spoilboard or over-trimming blocked valid cuts)",
                chk.label, chk.removed_volume_mm3, chk.min_expected_removed_mm3
            )));
        }
    }
    Ok(())
}

fn then_fixture_trimmed_zero_collisions_and_crashes(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .fixture_trim_25d_3d
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fixture_trim_25d_3d".to_string()))?;
    if st.checks.len() != 4 {
        return Err(StepError::Assertion(format!(
            "expected 4 fixture-trim simulation checks, got {}",
            st.checks.len()
        )));
    }
    for chk in &st.checks {
        if chk.fixture_collisions != 0 {
            return Err(StepError::Assertion(format!(
                "{}: expected 0 FixtureCollision, got {}",
                chk.label, chk.fixture_collisions
            )));
        }
        if chk.rapid_hits != 0 {
            return Err(StepError::Assertion(format!(
                "{}: expected 0 RapidIntoStock, got {}",
                chk.label, chk.rapid_hits
            )));
        }
        if chk.check_target_gouges && chk.target_gouges != 0 {
            return Err(StepError::Assertion(format!(
                "{}: expected 0 TargetModelGouge, got {}",
                chk.label, chk.target_gouges
            )));
        }
    }
    Ok(())
}

// ── Scenario K3: Multi-op sketch keep-out (Contour, VCarve, Drill, Deburr3D, Waterline3D) ────────

fn given_multi_op_keepout_scenarios(world: &mut BddWorld) -> Result<(), StepError> {
    let radial_clr = world.rng.f64_step("radial_clearance_mm", 1.0, 1.6, 0.2);
    let contour_depth = world.rng.f64_step("contour_depth_mm", 3.0, 5.0, 0.5);
    let vcarve_flat_depth = world.rng.f64_step("vcarve_flat_depth_mm", 1.8, 2.4, 0.2);

    world.keepout_reach.multi_op_keepout = Some(MultiOpKeepoutState {
        contour_rect_wcs: [0.0; 4],
        contour_min_clr_mm: 0.0,
        contour_tp: None,
        vcarve_rect_wcs: [0.0; 4],
        vcarve_min_clr_mm: 0.0,
        vcarve_flat_min_clr_mm: 0.0,
        vcarve_tp: None,
        vcarve_flat_tp: None,
        drill_total_holes: 0,
        drill_tp: None,
        deburr_rect_wcs: [0.0; 4],
        deburr_min_clr_mm: 0.0,
        deburr_tp: None,
        waterline_rect_wcs: [0.0; 4],
        waterline_tp: None,
        radial_clearance_mm: radial_clr,
        contour_depth_mm: contour_depth,
        vcarve_flat_depth_mm: vcarve_flat_depth,
    });
    Ok(())
}

fn when_gen_multi_op_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .keepout_reach
        .multi_op_keepout
        .take()
        .ok_or_else(|| StepError::MissingState("multi_op_keepout".to_string()))?;

    // 1. Contour2D + VCarve (single-stage + two-stage flat clearing)
    let mut setup_2d = Setup::new("s1", "2D Keepout Setup", WorkOffsetSlot::G54);
    setup_2d.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup_2d.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(120.0),
        depth_y: ParamLength::from_mm(80.0),
        height_z: ParamLength::from_mm(15.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    let sk_part = make_rect_sketch("sk_part", "Part Profile", "s1", -40.0, -25.0, 80.0, 50.0);
    let sk_avoid = make_rect_sketch("sk_avoid", "Keep-Out", "s1", 30.0, -12.0, 20.0, 24.0);
    let sketches_cnt = vec![sk_part, sk_avoid];
    let cad_empty = CadDocument::empty();
    let rs_cnt = setup_2d
        .resolve_with_sketches(&cad_empty, &sketches_cnt, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve contour keepout setup: {e}")))?;

    let flat6 = flat_endmill("flat_6", 1, 6.0)
        .flute_length(18.0)
        .stickout(30.0)
        .build();
    let mut op_cnt = Operation::new("op_cnt", "Contour Keepout", OperationKind::Contour2D);
    op_cnt.tool_id = Some(flat6.id.clone());
    op_cnt.selections.push(sketch_layer_all("sk_part"));
    op_cnt.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_cnt.heights.bottom = HeightSpec::new(HeightReference::StockTop, -st.contour_depth_mm);
    op_cnt.strategy = Some(StrategyParams::Contour2D(Contour2DParams::default()));
    op_cnt.avoid.selections.push(sketch_layer_all("sk_avoid"));
    op_cnt.avoid.radial_clearance = ParamLength::from_mm(st.radial_clearance_mm);
    let mut proj_cnt = make_single_setup_project(
        "Contour Keepout",
        None,
        setup_2d.clone(),
        sketches_cnt,
        vec![flat6.clone()],
        vec![op_cnt],
    );
    let mut cache_cnt = ToolpathCache::new(8);
    let out_cnt = generate_for_project(world, &mut proj_cnt, &cad_empty, 1, &mut cache_cnt, None)?;
    if !out_cnt.is_ok() {
        return Err(StepError::Execution(format!(
            "gen contour keepout: {:?}",
            out_cnt.errors
        )));
    }
    let (_, tp_cnt) = cache_cnt
        .get_for_operation(&proj_cnt, 0, 0, 1)
        .ok_or_else(|| StepError::MissingState("tp_cnt".to_string()))?;
    let ox = rs_cnt.frame.origin_mm.x;
    let oy = rs_cnt.frame.origin_mm.y;
    st.contour_rect_wcs = [30.0 - ox, -12.0 - oy, 50.0 - ox, 12.0 - oy];
    st.contour_min_clr_mm = 3.0 + st.radial_clearance_mm - 0.15;
    st.contour_tp = Some((*tp_cnt).clone());

    // VCarve
    let sk_v = make_rect_sketch("sk_vstrip", "V-Strip", "s1", -40.0, -4.0, 80.0, 8.0);
    let sk_v_avoid = make_rect_sketch("sk_vavoid", "V-Avoid", "s1", -5.0, -10.0, 10.0, 20.0);
    let v_sketches = vec![sk_v, sk_v_avoid];
    let rs_vc = setup_2d
        .resolve_with_sketches(&cad_empty, &v_sketches, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve vcarve keepout setup: {e}")))?;
    let vbit = chamfer_mill("v90", 2, 12.0, 90.0).build();
    let mut op_vc = Operation::new("op_vc", "VCarve Keepout", OperationKind::VCarve);
    op_vc.tool_id = Some(vbit.id.clone());
    op_vc.selections.push(sketch_layer_all("sk_vstrip"));
    op_vc.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_vc.heights.bottom = HeightSpec::new(HeightReference::StockTop, -4.0);
    op_vc.strategy = Some(StrategyParams::VCarve(VCarveParams::default()));
    op_vc.avoid.selections.push(sketch_layer_all("sk_vavoid"));
    op_vc.avoid.radial_clearance = ParamLength::from_mm(st.radial_clearance_mm);

    let mut op_vc_flat = op_vc.clone();
    op_vc_flat.id = "op_vc_flat".to_string();
    op_vc_flat.name = "VCarve Flat Keepout".to_string();
    op_vc_flat.strategy = Some(StrategyParams::VCarve(VCarveParams {
        flat_depth: Some(ParamLength::from_mm(st.vcarve_flat_depth_mm)),
        clearing_tool_id: Some(flat6.id.clone()),
        ..Default::default()
    }));
    let mut proj_vc = make_single_setup_project(
        "VCarve Keepout",
        None,
        setup_2d,
        v_sketches,
        vec![vbit, flat6],
        vec![op_vc, op_vc_flat],
    );
    let mut cache_vc = ToolpathCache::new(8);
    let out_vc = generate_for_project(world, &mut proj_vc, &cad_empty, 1, &mut cache_vc, None)?;
    if !out_vc.is_ok() {
        return Err(StepError::Execution(format!(
            "gen vcarve keepout: {:?}",
            out_vc.errors
        )));
    }
    let (_, tp_vc) = cache_vc
        .get_for_operation(&proj_vc, 0, 0, 1)
        .ok_or_else(|| StepError::MissingState("tp_vc".to_string()))?;
    let (_, tp_vc_flat) = cache_vc
        .get_for_operation(&proj_vc, 0, 1, 1)
        .ok_or_else(|| StepError::MissingState("tp_vc_flat".to_string()))?;
    let ox_vc = rs_vc.frame.origin_mm.x;
    let oy_vc = rs_vc.frame.origin_mm.y;
    st.vcarve_rect_wcs = [-5.0 - ox_vc, -10.0 - oy_vc, 5.0 - ox_vc, 10.0 - oy_vc];
    st.vcarve_min_clr_mm = 6.0 + st.radial_clearance_mm - 0.15;
    st.vcarve_flat_min_clr_mm = 3.0 + st.radial_clearance_mm - 0.15;
    st.vcarve_tp = Some((*tp_vc).clone());
    st.vcarve_flat_tp = Some((*tp_vc_flat).clone());

    // 2. DrillBore + Deburr3D on bracket STEP
    let step = sample_multi_feature_bracket_step(false)
        .map_err(|e| StepError::Execution(format!("build bracket step: {e}")))?;
    let doc_br = MonstertruckKernel
        .load_step_bytes("bracket.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load bracket step: {e}")))?;
    let mut setup_br = Setup::new("s1", "Bracket Setup", WorkOffsetSlot::G54);
    setup_br.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    let r3_seed = doc_br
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
    for fid in find_same_diameter_holes(&doc_br, r3_seed, 1e-3, 1e-3) {
        let binding = doc_br
            .bind_face(fid)
            .ok_or_else(|| StepError::Execution("bind bracket hole failed".to_string()))?;
        hole_items.push(GeometrySelectionItem::CylindricalHole { binding });
    }
    let rs_tmp = setup_br
        .resolve(&doc_br, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve bracket setup: {e}")))?;
    let sum = extract_selection_features(&doc_br, &rs_tmp, &hole_items)
        .map_err(|e| StepError::Execution(format!("extract hole features: {e}")))?;
    st.drill_total_holes = sum.features.len();
    let first_hole_xy = match sum.features.first() {
        Some(chip_cam::ExtractedFeature25D::CylindricalHole { center_wcs, .. }) => *center_wcs,
        _ => {
            return Err(StepError::Execution(
                "expected cylindrical hole feature on bracket".to_string(),
            ));
        }
    };

    let sk_hole_avoid = make_rect_sketch(
        "sk_hole_avoid",
        "Clamp Over Hole 1",
        "s1",
        first_hole_xy.x - 7.0,
        first_hole_xy.y - 7.0,
        14.0,
        14.0,
    );
    let br_sketches = vec![sk_hole_avoid];

    let drill6 = twist_drill("d6", 3, 6.0).stickout(40.0).build();
    let mut op_drill = Operation::new("op_drill", "Drill 4 Holes", OperationKind::DrillBore);
    op_drill.tool_id = Some(drill6.id.clone());
    op_drill.selections = hole_items;
    op_drill.strategy = Some(StrategyParams::DrillBore(DrillBoreParams {
        mode: HoleMachiningMode::Drill,
        ..DrillBoreParams::default()
    }));
    op_drill
        .avoid
        .selections
        .push(sketch_layer_all("sk_hole_avoid"));

    let chamf6 = chamfer_mill("ch6", 4, 6.0, 90.0).build();
    let mut op_deb = Operation::new("op_deb", "Deburr Keepout", OperationKind::Deburr3D);
    op_deb.tool_id = Some(chamf6.id.clone());
    op_deb.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_deb.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_deb.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams::default()));
    op_deb
        .avoid
        .selections
        .push(sketch_layer_all("sk_hole_avoid"));
    op_deb.avoid.radial_clearance = ParamLength::from_mm(st.radial_clearance_mm);

    let br_ref = Some(("bracket.step", step.as_bytes()));
    let mut proj_br = make_single_setup_project(
        "Bracket Keepout",
        br_ref,
        setup_br,
        br_sketches,
        vec![drill6, chamf6],
        vec![op_drill, op_deb],
    );
    let mut cache_br = ToolpathCache::new(8);
    let out_br = generate_for_project(world, &mut proj_br, &doc_br, 1, &mut cache_br, br_ref)?;
    if !out_br.is_ok() {
        return Err(StepError::Execution(format!(
            "gen bracket keepout: {:?}",
            out_br.errors
        )));
    }
    let (_, tp_drill) = cache_br
        .get_for_operation(&proj_br, 0, 0, 1)
        .ok_or_else(|| StepError::MissingState("tp_drill".to_string()))?;
    let (_, tp_deb) = cache_br
        .get_for_operation(&proj_br, 0, 1, 1)
        .ok_or_else(|| StepError::MissingState("tp_deb".to_string()))?;
    st.drill_tp = Some((*tp_drill).clone());
    st.deburr_tp = Some((*tp_deb).clone());
    st.deburr_rect_wcs = [
        first_hole_xy.x - 7.0,
        first_hole_xy.y - 7.0,
        first_hole_xy.x + 7.0,
        first_hole_xy.y + 7.0,
    ];
    st.deburr_min_clr_mm = 3.0 + st.radial_clearance_mm - 0.15;

    // 3. Waterline3D on sculpted dome
    let dome_stl = sample_sculpted_dome_stl_bytes();
    let doc_dome = load_mesh_cad_document(
        "sculpted_dome.stl",
        &dome_stl,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load dome STL: {e}")))?;
    let mut setup_dome = Setup::new("s1", "Dome", WorkOffsetSlot::G54);
    setup_dome.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    let sk_half = make_rect_sketch("sk_right", "Right Half Avoid", "s1", 45.0, -5.0, 35.0, 80.0);
    let dome_sketches = vec![sk_half];
    let ball6 = ball_endmill("ball_6", 1, 6.0)
        .flute_length(24.0)
        .stickout(40.0)
        .build();
    let mut op_wl = Operation::new("op_wl", "Waterline Keepout", OperationKind::Waterline3D);
    op_wl.tool_id = Some(ball6.id.clone());
    op_wl.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_wl.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 12.0);
    op_wl.passes.max_stepdown = ParamLength::from_mm(4.0);
    op_wl.strategy = Some(StrategyParams::Waterline3D(Waterline3DParams::default()));
    op_wl.avoid.selections.push(sketch_layer_all("sk_right"));
    let dome_ref = Some(("sculpted_dome.stl", dome_stl.as_slice()));
    let mut proj_dome = make_single_setup_project(
        "Dome Waterline Keepout",
        dome_ref,
        setup_dome,
        dome_sketches,
        vec![ball6],
        vec![op_wl],
    );
    let mut cache_dome = ToolpathCache::new(8);
    let out_dome = generate_for_project(
        world,
        &mut proj_dome,
        &doc_dome,
        1,
        &mut cache_dome,
        dome_ref,
    )?;
    if !out_dome.is_ok() {
        return Err(StepError::Execution(format!(
            "gen waterline keepout: {:?}",
            out_dome.errors
        )));
    }
    let (_, tp_wl) = cache_dome
        .get_for_operation(&proj_dome, 0, 0, 1)
        .ok_or_else(|| StepError::MissingState("tp_wl".to_string()))?;
    st.waterline_tp = Some((*tp_wl).clone());
    st.waterline_rect_wcs = [41.7, -5.0, 80.0, 75.0];
    world.keepout_reach.multi_op_keepout = Some(st);
    Ok(())
}

fn then_multi_op_keepout_excludes_blocked_moves(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .multi_op_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("multi_op_keepout".to_string()))?;

    let tp_cnt = st
        .contour_tp
        .as_ref()
        .ok_or_else(|| StepError::MissingState("contour_tp".to_string()))?;
    verify_no_cuts_inside_keepout_rect(
        "Contour2D",
        tp_cnt,
        st.contour_rect_wcs,
        st.contour_min_clr_mm,
    )?;

    let tp_vc = st
        .vcarve_tp
        .as_ref()
        .ok_or_else(|| StepError::MissingState("vcarve_tp".to_string()))?;
    verify_no_cuts_inside_keepout_rect("VCarve", tp_vc, st.vcarve_rect_wcs, st.vcarve_min_clr_mm)?;

    let tp_vc_flat = st
        .vcarve_flat_tp
        .as_ref()
        .ok_or_else(|| StepError::MissingState("vcarve_flat_tp".to_string()))?;
    verify_no_cuts_inside_keepout_rect(
        "VCarve flat-depth clearing",
        tp_vc_flat,
        st.vcarve_rect_wcs,
        st.vcarve_flat_min_clr_mm,
    )?;

    let tp_deb = st
        .deburr_tp
        .as_ref()
        .ok_or_else(|| StepError::MissingState("deburr_tp".to_string()))?;
    verify_no_cuts_inside_keepout_rect(
        "Deburr3D",
        tp_deb,
        st.deburr_rect_wcs,
        st.deburr_min_clr_mm,
    )?;

    let tp_wl = st
        .waterline_tp
        .as_ref()
        .ok_or_else(|| StepError::MissingState("waterline_tp".to_string()))?;
    verify_no_cuts_inside_keepout_rect("Waterline3D", tp_wl, st.waterline_rect_wcs, 1e-6)?;
    Ok(())
}

fn then_multi_op_keepout_drill_skips_blocked_hole(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .multi_op_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("multi_op_keepout".to_string()))?;

    let tp_drill = st
        .drill_tp
        .as_ref()
        .ok_or_else(|| StepError::MissingState("drill_tp".to_string()))?;
    if tp_drill.stats.pass_count != st.drill_total_holes.saturating_sub(1) {
        return Err(StepError::Assertion(format!(
            "expected {} of {} holes drilled, got {}",
            st.drill_total_holes.saturating_sub(1),
            st.drill_total_holes,
            tp_drill.stats.pass_count
        )));
    }
    if !tp_drill
        .warnings
        .iter()
        .any(|w| w.contains("Skipped 1 hole(s) inside Avoid / Keep-Out region"))
    {
        return Err(StepError::Assertion(format!(
            "expected structured hole skip warning, got {:?}",
            tp_drill.warnings
        )));
    }
    Ok(())
}

fn then_multi_op_keepout_cuts_unblocked_areas(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .multi_op_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("multi_op_keepout".to_string()))?;

    let tp_cnt = st
        .contour_tp
        .as_ref()
        .ok_or_else(|| StepError::MissingState("contour_tp".to_string()))?;
    if tp_cnt.stats.pass_count < 1 {
        return Err(StepError::Assertion(
            "Contour2D produced 0 passes".to_string(),
        ));
    }

    let tp_vc = st
        .vcarve_tp
        .as_ref()
        .ok_or_else(|| StepError::MissingState("vcarve_tp".to_string()))?;
    if tp_vc.stats.pass_count < 2 {
        return Err(StepError::Assertion(format!(
            "VCarve should carve both unblocked halves, got {} pass(es)",
            tp_vc.stats.pass_count
        )));
    }

    let tp_deb = st
        .deburr_tp
        .as_ref()
        .ok_or_else(|| StepError::MissingState("deburr_tp".to_string()))?;
    if tp_deb.stats.pass_count < 1 {
        return Err(StepError::Assertion(
            "Deburr3D produced 0 passes".to_string(),
        ));
    }

    let tp_wl = st
        .waterline_tp
        .as_ref()
        .ok_or_else(|| StepError::MissingState("waterline_tp".to_string()))?;
    if tp_wl.segments_wcs.is_empty() {
        return Err(StepError::Assertion(
            "Waterline3D produced 0 segments on unblocked side".to_string(),
        ));
    }
    Ok(())
}

// ── Scenario K4: 100%-excluded cutting area returns EmptyToolpath ────────────────────────────────

fn given_fully_blocked_keepout_op(world: &mut BddWorld) -> Result<(), StepError> {
    let dome_stl = sample_sculpted_dome_stl_bytes();
    let doc = load_mesh_cad_document(
        "sculpted_dome.stl",
        &dome_stl,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load dome STL: {e}")))?;
    let margin = world.rng.f64_step("cover_margin_mm", 5.0, 15.0, 2.5);
    let radial_clr = world.rng.f64_step("radial_clearance_mm", 0.5, 1.5, 0.25);

    let mut setup = Setup::new("s1", "Dome", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    let sk_full = make_rect_sketch(
        "sk_full",
        "Full Avoid",
        "s1",
        -margin,
        -margin,
        70.0 + 2.0 * margin,
        70.0 + 2.0 * margin,
    );
    let sketches = vec![sk_full];
    let ball6 = ball_endmill("ball_6", 1, 6.0)
        .flute_length(24.0)
        .stickout(40.0)
        .build();

    let mut op = Operation::new("op_sc", "Scallop Blocked", OperationKind::Scallop3D);
    op.tool_id = Some(ball6.id.clone());
    op.strategy = Some(StrategyParams::Scallop3D(Scallop3DParams::default()));
    op.avoid.selections.push(sketch_layer_all("sk_full"));
    op.avoid.radial_clearance = ParamLength::from_mm(radial_clr);

    let model_ref = Some(("sculpted_dome.stl", dome_stl.as_slice()));
    let project = make_single_setup_project(
        "Fully Blocked Keepout",
        model_ref,
        setup,
        sketches,
        vec![ball6],
        vec![op],
    );

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("sculpted_dome.stl", dome_stl);
    world.active_setup_idx = 0;
    Ok(())
}

fn then_fully_blocked_empty_toolpath(world: &mut BddWorld) -> Result<(), StepError> {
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
