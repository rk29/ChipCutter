//! Rotary and indexed 3+1 fixture/keep-out avoidance BDD steps:
//! scenarios K5–K6 (rotary axial keep-out band with safe radial retracts, and
//! indexed 3+1 orientation-aware fixture avoidance).

use chip_cad::{MeshImportOptions, load_mesh_cad_document};
use chip_cam::{
    AvoidRegionConfig, BoxAnchor27, FacingParams, FixtureBody, FixtureKind, HeightReference,
    HeightSpec, MachiningBoundaryMode, Operation, OperationKind, OperationRotaryMode,
    Rotary2LinearParams, Rotary4AxisPattern, Rotary4AxisSimParams, RotaryAxisKind, RotaryDriveMode,
    RotaryPatternMode, StockAxis, StockConfig, StrategyParams, ToolContainmentMode, WcsOriginMode,
};
use chip_math::{DVec3, ParamLength};
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};
use chip_sim::SimIssueKind;

use crate::{
    registry::{StepError, StepRegistry},
    steps::common::{ball_endmill, box_stl_bytes, cached_toolpath, flat_endmill, make_rect_sketch},
    world::BddWorld,
};

use super::{
    fixtures::{
        build_rotary_lobe_stl_bytes, count_cutting_samples_within_rect_clearance, sketch_layer_all,
    },
    state::{IndexedFixtureAvoidState, RotaryAxialKeepoutState},
    verify::{verify_no_cuts_inside_keepout_rect, verify_rotary_axial_keepout_band},
};

pub(super) fn register(reg: &mut StepRegistry) {
    // K5
    reg.given(
        "a 4th-axis rotary setup with a rotary axial keep-out band across the center of the workpiece",
        given_rotary_axial_keepout_setup,
    );
    reg.then(
        "rotary passes machine both sides of the axial keep-out band with safe radial retracts across the obstruction and zero collisions",
        then_rotary_axial_keepout_ok,
    );

    // K6
    reg.given(
        "an indexed 3+1 rotary setup with a top-side workholding fixture and facing operations at opposite index angles with fixture avoidance enabled",
        given_indexed_fixture_avoid_setup,
    );
    reg.then(
        "the active-face indexed pass excludes the top-side fixture while the opposite-face indexed pass machines across the center unobstructed",
        then_indexed_fixture_avoid_ok,
    );
}

// ── Scenario K5: Rotary axial keep-out splits passes with safe radial retracts ───────────────────

fn given_rotary_axial_keepout_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let stl_bytes = build_rotary_lobe_stl_bytes(-30.0, 30.0, 12.0, 3.0);
    let cad_doc =
        load_mesh_cad_document("rotary_lobe.stl", &stl_bytes, &MeshImportOptions::default())
            .map_err(|e| StepError::Execution(format!("load rotary lobe STL: {e}")))?;

    let band_half_x = world.rng.f64_step("band_half_x_mm", 3.5, 4.5, 0.5);
    let axial_clr = world.rng.f64_step("axial_clearance_mm", 0.8, 1.4, 0.2);
    let clr_offset = world
        .rng
        .f64_step("clearance_radial_offset_mm", 8.5, 11.0, 0.5);
    let stock_r = 17.0;

    let mut project = ProjectDocument::new("Rotary Axial Keep-Out");
    let sha = compute_sha256_hex(&stl_bytes);
    project
        .models
        .push(ModelEntry::new("model_1", "rotary_lobe.stl", &sha));
    world.set_primary_model_bytes("rotary_lobe.stl", stl_bytes);
    let ball6 = ball_endmill("ball_6", 1, 6.0)
        .flute_length(24.0)
        .stickout(42.0)
        .build();
    project.tools.push(ball6.clone());

    let setup = &mut project.setups[0];
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(2.0 * stock_r),
        length: ParamLength::from_mm(60.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.chuck_length = ParamLength::from_mm(25.0);
    setup.rotary.chuck_diameter = ParamLength::from_mm(60.0);
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(clr_offset);

    let sk_band = make_rect_sketch(
        "sk_band",
        "Steady Rest Band",
        &setup.id,
        -band_half_x,
        -15.0,
        2.0 * band_half_x,
        30.0,
    );
    project.sketches.push(sk_band);

    let mut op_2lin = Operation::new("op_r2l", "Rotary 2-Linear", OperationKind::Rotary2Linear);
    op_2lin.tool_id = Some(ball6.id.clone());
    op_2lin.passes.multiple_depths = false;
    op_2lin.strategy = Some(StrategyParams::Rotary2Linear(Rotary2LinearParams {
        pattern: RotaryPatternMode::ContinuousSpiral,
        stepover: ParamLength::from_mm(2.5),
        use_cusp_height: false,
        ..Default::default()
    }));
    op_2lin.avoid.selections.push(sketch_layer_all("sk_band"));
    op_2lin.avoid.axial_clearance = ParamLength::from_mm(axial_clr);
    project.setups[0].operations.push(op_2lin);

    let mut op_4ax = Operation::new("op_r4a", "Rotary 4-Axis Sim", OperationKind::Rotary4AxisSim);
    op_4ax.tool_id = Some(ball6.id.clone());
    op_4ax.passes.multiple_depths = false;
    op_4ax.strategy = Some(StrategyParams::Rotary4AxisSim(Rotary4AxisSimParams {
        pattern: Rotary4AxisPattern::HelicalFlowline,
        stepover: ParamLength::from_mm(3.0),
        use_cusp_height: false,
        ..Default::default()
    }));
    op_4ax.avoid.selections.push(sketch_layer_all("sk_band"));
    op_4ax.avoid.axial_clearance = ParamLength::from_mm(axial_clr);
    project.setups[0].operations.push(op_4ax);

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.active_setup_idx = 0;
    world.rotary_keepout_mig.sim_both_engines = true;
    world.rotary_keepout_mig.rotary_axial_keepout = Some(RotaryAxialKeepoutState {
        excluded_half_x_mm: band_half_x + 3.0 + axial_clr,
        safe_retract_z_min_mm: stock_r + clr_offset - 1.0,
    });
    Ok(())
}

fn then_rotary_axial_keepout_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .rotary_keepout_mig
        .rotary_axial_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_axial_keepout".to_string()))?;

    for (o_idx, label) in [(0, "Rotary2Linear"), (1, "Rotary4AxisSim")] {
        let tp = cached_toolpath(world, 0, o_idx, &format!("{label} toolpath"))?;
        verify_rotary_axial_keepout_band(
            label,
            &tp,
            st.excluded_half_x_mm,
            st.safe_retract_z_min_mm,
        )?;
    }

    if world.driver_sim_results.len() < 2 {
        return Err(StepError::Assertion(
            "expected both cylindrical and volumetric rotary simulation results".to_string(),
        ));
    }
    for (idx, sim) in world.driver_sim_results.iter().enumerate() {
        let bad: Vec<_> = sim
            .diagnostics
            .iter()
            .filter(|d| {
                matches!(
                    d.kind,
                    SimIssueKind::RapidIntoStock
                        | SimIssueKind::TargetModelGouge
                        | SimIssueKind::FixtureCollision
                )
            })
            .collect();
        if !bad.is_empty() {
            return Err(StepError::Assertion(format!(
                "rotary axial keep-out sim #{idx} reported crashes/gouges: {bad:?}"
            )));
        }
    }
    Ok(())
}

// ── Scenario K6: Indexed 3+1 fixture avoidance orientation awareness ─────────────────────────────

fn given_indexed_fixture_avoid_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let box_bytes = box_stl_bytes(-20.0, -15.0, -15.0, 20.0, 15.0, 15.0);
    let cad_doc = load_mesh_cad_document(
        "indexed_block.stl",
        &box_bytes,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load indexed block STL: {e}")))?;

    let clamp_w = world.rng.f64_step("clamp_box_width_mm", 8.0, 11.0, 1.0);
    let radial_clr = world.rng.f64_step("radial_clearance_mm", 0.4, 0.8, 0.2);
    let cut_depth = world.rng.f64_step("face_cut_depth_mm", 1.5, 2.5, 0.5);

    let mut project = ProjectDocument::new("Indexed Fixture Avoidance");
    let sha = compute_sha256_hex(&box_bytes);
    project
        .models
        .push(ModelEntry::new("model_1", "indexed_block.stl", &sha));
    world.set_primary_model_bytes("indexed_block.stl", box_bytes);
    let flat6 = flat_endmill("flat_6", 1, 6.0)
        .flute_length(20.0)
        .stickout(35.0)
        .build();
    project.tools.push(flat6.clone());

    let setup = &mut project.setups[0];
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(34.0),
        length: ParamLength::from_mm(40.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Indexed3Plus1;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.chuck_length = ParamLength::from_mm(20.0);
    setup.rotary.chuck_diameter = ParamLength::from_mm(50.0);
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(9.0);

    let mut top_fix =
        FixtureBody::default_box_keepout("top_blk", "Top Clamp Block", DVec3::new(0.0, 0.0, 15.0));
    if let FixtureKind::BoxKeepOut { size_wcs, .. } = &mut top_fix.kind {
        *size_wcs = [
            ParamLength::from_mm(clamp_w),
            ParamLength::from_mm(clamp_w),
            ParamLength::from_mm(10.0),
        ];
    }
    setup.fixtures.push(top_fix);

    let mut face_p = FacingParams::default();
    face_p.boundary.boundary_mode = MachiningBoundaryMode::ModelBoundingBox;
    face_p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
    face_p.boundary.model_bounds_offset_x_neg = ParamLength::from_mm(-2.0);

    let mut op_0 = Operation::new("op_a0", "Face A0", OperationKind::Facing);
    op_0.tool_id = Some(flat6.id.clone());
    op_0.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg: 0.0 };
    op_0.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_0.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cut_depth);
    op_0.strategy = Some(StrategyParams::Facing(face_p));
    op_0.avoid = AvoidRegionConfig {
        avoid_all_fixtures: true,
        radial_clearance: ParamLength::from_mm(radial_clr),
        axial_clearance: ParamLength::from_mm(0.5),
        ..AvoidRegionConfig::default()
    };

    let mut op_180 = op_0.clone();
    op_180.id = "op_a180".to_string();
    op_180.name = "Face A180".to_string();
    op_180.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg: 180.0 };

    project.setups[0].operations.push(op_0);
    project.setups[0].operations.push(op_180);

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.active_setup_idx = 0;
    world.rotary_keepout_mig.indexed_fixture_avoid = Some(IndexedFixtureAvoidState {
        clamp_half_xy_mm: 0.5 * clamp_w,
        min_clearance_mm: 3.0 + radial_clr - 0.15,
    });
    Ok(())
}

fn then_indexed_fixture_avoid_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .rotary_keepout_mig
        .indexed_fixture_avoid
        .as_ref()
        .ok_or_else(|| StepError::MissingState("indexed_fixture_avoid".to_string()))?;

    let tp_0 = cached_toolpath(world, 0, 0, "op_a0 toolpath")?;
    let tp_180 = cached_toolpath(world, 0, 1, "op_a180 toolpath")?;

    let h = st.clamp_half_xy_mm;
    verify_no_cuts_inside_keepout_rect("Indexed A=0°", &tp_0, [-h, -h, h, h], st.min_clearance_mm)?;

    let hits_a180 =
        count_cutting_samples_within_rect_clearance(&tp_180, [-3.0, -3.0, 3.0, 3.0], 1e-6);
    if hits_a180 == 0 {
        return Err(StepError::Assertion(
            "Indexed A=180° rotated top fixture underneath workpiece, so center should be machined!"
                .to_string(),
        ));
    }
    Ok(())
}
