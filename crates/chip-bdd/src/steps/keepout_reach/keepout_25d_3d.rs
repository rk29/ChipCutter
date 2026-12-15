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
use chip_project::{ModelEntry, ProjectDocument, ToolpathCache, compute_sha256_hex};
use chip_sim::{SimEngineKind, SimIssueKind};

use crate::{
    registry::{StepError, StepRegistry},
    steps::{
        common::{
            ball_endmill, box_stl_bytes, flat_endmill, generate_for_project,
            generate_project_for_world, make_rect_sketch, simulate_project_setup, sketch_layer_all,
        },
        params::EnableDisable,
    },
    world::BddWorld,
};

use super::{
    state::{FixtureTrim25d3dState, FixtureTrimSimCheck, SketchedKeepoutCheck},
    verify::{
        verify_drill_skips_blocked_hole, verify_no_cuts_inside_keepout_rect,
        verify_unblocked_cuts_remain,
    },
};

pub(super) fn register(reg: &mut StepRegistry) {
    // K1
    reg.when_param(
        "I {toggle:EnableDisable} automatic rapid fixture avoidance for the setup",
        when_toggle_rapid_avoid,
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
    reg.then(
        "cutting passes remove expected material while ignoring the spoilboard beneath the stock",
        then_fixture_trimmed_removes_expected_material,
    );

    // K3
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
}

// ── Scenario K1: Automatic rapid fixture avoidance off vs on ─────────────────────────────────────

fn when_toggle_rapid_avoid(world: &mut BddWorld, toggle: EnableDisable) -> Result<(), StepError> {
    match toggle {
        EnableDisable::Disable => when_disable_rapid_avoid(world),
        EnableDisable::Enable => when_enable_rapid_avoid(world),
    }
}

fn when_disable_rapid_avoid(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .keepout_reach
        .rapid_avoid
        .as_mut()
        .ok_or_else(|| StepError::MissingState("rapid_avoid".to_string()))?;
    st.rapid_avoid_enabled = false;
    Ok(())
}

fn when_enable_rapid_avoid(world: &mut BddWorld) -> Result<(), StepError> {
    // Capture the fixture collision result from the immediately preceding disabled-mode simulation.
    let clamp_id = world
        .keepout_reach
        .rapid_avoid
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rapid_avoid".to_string()))?
        .clamp_id
        .clone();
    let collided_off = world
        .driver_sim_results
        .first()
        .is_some_and(|sim| sim.colliding_fixture_ids().contains(&clamp_id));
    let st = world
        .keepout_reach
        .rapid_avoid
        .as_mut()
        .ok_or_else(|| StepError::MissingState("rapid_avoid".to_string()))?;
    st.collision_off = collided_off;
    st.rapid_avoid_enabled = true;
    Ok(())
}

pub(super) fn when_gen_rapid_avoid(world: &mut BddWorld) -> Result<(), StepError> {
    let enabled = world
        .keepout_reach
        .rapid_avoid
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rapid_avoid".to_string()))?
        .rapid_avoid_enabled;
    generate_rapid_avoid_mode(world, enabled)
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
    let collision_on = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?
        .diagnostic_counts()
        .has_kind(SimIssueKind::FixtureCollision);

    if st.lifts_on < 1 {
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

// ── Scenario K2: Avoid All Setup Fixtures trims 2.5D & 3D while ignoring spoilboard ──────────────

pub(crate) fn setup_fixture_trimmed_25d_and_3d(world: &mut BddWorld) -> Result<(), StepError> {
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

pub(super) fn when_gen_fixture_trimmed_25d_and_3d(world: &mut BddWorld) -> Result<(), StepError> {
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

pub(super) fn when_sim_fixture_trimmed_25d_and_3d(world: &mut BddWorld) -> Result<(), StepError> {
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

pub(super) fn then_fixture_trimmed_zero_collisions_and_crashes(
    world: &mut BddWorld,
) -> Result<(), StepError> {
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
