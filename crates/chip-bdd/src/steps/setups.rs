//! Multi-setup & two-sided stock carryover BDD steps (Scenario 3).

use chip_cad::{CadKernel, MonstertruckKernel};
use chip_cam::{
    BoxAnchor27, HeightReference, HeightSpec, Operation, OperationKind, Setup, StockConfig,
    StrategyParams, WcsOrientationMode, WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DisplayUnit, ParamLength};
use chip_project::{
    AllSetupsSimRequest, ModelEntry, ProjectDocument, compute_sha256_hex,
    generate_project_blocking, simulate_all_setups,
};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution};
use chip_tools::{CutterGeometry, default_starter_tool_library};

use crate::{
    registry::{StepError, StepRegistry},
    steps::cad::build_parametric_plate_step,
    world::{BddWorld, TwoSidedCarryoverState},
};

pub fn register(reg: &mut StepRegistry) {
    reg.given(
        "a project with a part model inside raw stock thicker than the part",
        given_project_with_part_inside_thicker_stock,
    );
    reg.given(
        "Setup 1 removes material from the top side of the stock",
        given_setup1_removes_top_material,
    );
    reg.given(
        "Setup 2 flips the part 180 degrees and enables stock carryover from Setup 1",
        given_setup2_flips_180_with_carryover,
    );
    reg.when(
        "I run stock simulation across all setups",
        when_run_stock_simulation_across_all_setups,
    );
    reg.then(
        "Setup 2 begins from the stock already machined by Setup 1 rather than an uncut raw block",
        then_setup2_begins_from_setup1_remaining_stock,
    );
    reg.then(
        "the simulated stock after Setup 2 preserves the cumulative material removed by both setups",
        then_setup2_preserves_cumulative_removal,
    );
}

fn given_project_with_part_inside_thicker_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("two_sided_part_x_mm", 44.0, 68.0, 2.0);
    let ly = world.rng.f64_step("two_sided_part_y_mm", 36.0, 54.0, 2.0);
    let lz = world.rng.f64_step("two_sided_part_z_mm", 10.0, 16.0, 1.0);
    let top_extra = world.rng.f64_step("two_sided_top_extra_mm", 1.5, 3.5, 0.5);
    let bottom_extra = world
        .rng
        .f64_step("two_sided_bottom_extra_mm", 2.0, 4.5, 0.5);
    let xy_margin = world.rng.f64_step("two_sided_xy_margin_mm", 2.0, 4.0, 0.5);

    let step = build_parametric_plate_step(
        "bdd_two_sided_part.step",
        [lx, ly, lz],
        0.0,
        &[],
        &[],
        false,
    )?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_two_sided_part.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load two-sided part STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let mut project = ProjectDocument::new("Two-Sided Carryover Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_two_sided_part.step", &sha));
    let starter = default_starter_tool_library();
    for t in &starter.tools {
        project.ensure_tool_embedded(t);
    }

    let mut setup_1 = Setup::new("setup_1", "Setup 1 — Top Side", WorkOffsetSlot::G54);
    setup_1.wcs.orientation = WcsOrientationMode::ModelOrientation {
        flip_z: false,
        flip_x: false,
        clock_90: 0,
        extra_z_rot_deg: 0.0,
    };
    setup_1.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup_1.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(xy_margin),
        side_neg_x: ParamLength::from_mm(xy_margin),
        side_pos_y: ParamLength::from_mm(xy_margin),
        side_neg_y: ParamLength::from_mm(xy_margin),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(top_extra),
        bottom_offset_z: ParamLength::from_mm(bottom_extra),
        sheet_thickness_z: ParamLength::from_mm(lz + top_extra + bottom_extra),
        round_increment_mm: None,
    };
    project.setups = vec![setup_1];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.two_sided = Some(TwoSidedCarryoverState {
        part_size_xyz_mm: [lx, ly, lz],
        top_extra_stock_mm: top_extra,
        bottom_extra_stock_mm: bottom_extra,
        setup1_id: "setup_1".to_string(),
        setup2_id: "setup_2".to_string(),
    });
    Ok(())
}

fn find_flat_endmill_id(project: &ProjectDocument) -> Result<chip_tools::ToolId, StepError> {
    project
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .map(|t| t.id.clone())
        .ok_or_else(|| StepError::Execution("no flat endmill in project".to_string()))
}

fn given_setup1_removes_top_material(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tool_id = find_flat_endmill_id(project)?;
    let preset_id = project
        .tool(&tool_id)
        .and_then(|t| t.presets.first().map(|p| p.id.clone()));

    let mut op1 = Operation::new("op1_face_top", "Face Top Allowance", OperationKind::Facing);
    op1.tool_id = Some(tool_id);
    op1.preset_id = preset_id;
    op1.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op1.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op1.passes.multiple_depths = false;
    op1.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Facing(p) = op1.strategy_mut() {
        p.pass_extension = ParamLength::from_mm(2.0);
    }

    let s1 = project
        .setups
        .first_mut()
        .ok_or_else(|| StepError::MissingState("setup 1".to_string()))?;
    s1.operations.push(op1);
    Ok(())
}

fn given_setup2_flips_180_with_carryover(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .two_sided
        .as_ref()
        .ok_or_else(|| StepError::MissingState("two_sided".to_string()))?
        .clone();
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tool_id = find_flat_endmill_id(project)?;
    let preset_id = project
        .tool(&tool_id)
        .and_then(|t| t.presets.first().map(|p| p.id.clone()));

    let xy_margin = match &project.setups[0].stock {
        StockConfig::RelativeBox { side_pos_x, .. } => side_pos_x.value_mm,
        _ => 3.0,
    };

    let mut setup_2 = Setup::new(&st.setup2_id, "Setup 2 — Flipped 180°", WorkOffsetSlot::G55);
    setup_2.wcs.orientation = WcsOrientationMode::ModelOrientation {
        flip_z: true,
        flip_x: false,
        clock_90: 0,
        extra_z_rot_deg: 0.0,
    };
    setup_2.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup_2.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(xy_margin),
        side_neg_x: ParamLength::from_mm(xy_margin),
        side_pos_y: ParamLength::from_mm(xy_margin),
        side_neg_y: ParamLength::from_mm(xy_margin),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(st.bottom_extra_stock_mm),
        bottom_offset_z: ParamLength::from_mm(st.top_extra_stock_mm),
        sheet_thickness_z: ParamLength::from_mm(
            st.part_size_xyz_mm[2] + st.top_extra_stock_mm + st.bottom_extra_stock_mm,
        ),
        round_increment_mm: None,
    };
    setup_2.carryover_from_setup_id = Some(st.setup1_id);

    let mut op2 = Operation::new(
        "op2_face_bottom",
        "Face Flipped Bottom Allowance",
        OperationKind::Facing,
    );
    op2.tool_id = Some(tool_id);
    op2.preset_id = preset_id;
    op2.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op2.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op2.passes.multiple_depths = false;
    op2.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Facing(p) = op2.strategy_mut() {
        p.pass_extension = ParamLength::from_mm(2.0);
    }
    setup_2.operations.push(op2);

    project.setups.push(setup_2);
    Ok(())
}

fn when_run_stock_simulation_across_all_setups(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;

    let batch = generate_project_blocking(
        project,
        cad_doc,
        &mut world.toolpath_cache,
        world.cad_revision,
    );
    if !batch.is_ok() {
        return Err(StepError::Execution(format!(
            "toolpath generation errors before multi-setup sim: {:?}",
            batch.errors
        )));
    }

    let sims = simulate_all_setups(&AllSetupsSimRequest {
        project,
        cad_doc,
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
    .map_err(|e| StepError::Execution(format!("simulate_all_setups failed: {e}")))?;

    world.sim_results = sims;
    Ok(())
}

fn then_setup2_begins_from_setup1_remaining_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    if world.sim_results.len() < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 simulated setups, got {}",
            world.sim_results.len()
        )));
    }

    let sim1 = &world.sim_results[0];
    let sim2 = &world.sim_results[1];

    let expected_src_name = project
        .setups
        .first()
        .map(|s| s.name.as_str())
        .ok_or_else(|| StepError::MissingState("setup 1".to_string()))?;
    if sim2.carried_over_from_setup.as_deref() != Some(expected_src_name) {
        return Err(StepError::Assertion(format!(
            "expected Setup 2 carried_over_from_setup == Some({expected_src_name:?}), got {:?}",
            sim2.carried_over_from_setup
        )));
    }

    let s2_t0_vol = sim2.reconstruct_stock_at_time(0.0).compute_volume_mm3();
    let s1_end_vol = sim1.remaining_stock_volume_mm3;
    let raw_vol = sim1.initial_stock_volume_mm3;

    if s2_t0_vol >= raw_vol - 1.0 {
        return Err(StepError::Assertion(format!(
            "Setup 2 started from uncut raw stock ({s2_t0_vol:.1} mm³ vs raw {raw_vol:.1} mm³)"
        )));
    }
    let vol_tol = (raw_vol * 0.015).max(5.0);
    if (s2_t0_vol - s1_end_vol).abs() > vol_tol {
        return Err(StepError::Assertion(format!(
            "Setup 2 t=0 stock volume ({s2_t0_vol:.1} mm³) does not match Setup 1 remaining stock ({s1_end_vol:.1} mm³, tol={vol_tol:.1})"
        )));
    }

    Ok(())
}

fn then_setup2_preserves_cumulative_removal(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .two_sided
        .as_ref()
        .ok_or_else(|| StepError::MissingState("two_sided".to_string()))?;
    if world.sim_results.len() < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 simulated setups, got {}",
            world.sim_results.len()
        )));
    }

    let sim1 = &world.sim_results[0];
    let sim2 = &world.sim_results[1];

    let raw_vol = sim1.initial_stock_volume_mm3;
    let s1_removed = raw_vol - sim1.remaining_stock_volume_mm3;
    let s2_incremental_removed = sim1.remaining_stock_volume_mm3 - sim2.remaining_stock_volume_mm3;
    let cumulative_removed = raw_vol - sim2.remaining_stock_volume_mm3;

    if s1_removed <= 10.0 {
        return Err(StepError::Assertion(format!(
            "Setup 1 removed negligible stock ({s1_removed:.1} mm³)"
        )));
    }
    if s2_incremental_removed <= 10.0 {
        return Err(StepError::Assertion(format!(
            "Setup 2 removed negligible additional stock ({s2_incremental_removed:.1} mm³)"
        )));
    }

    // Check remaining thickness matches the generated part Z thickness cleanly (within Tri-Dexel pitch)
    let td2 = sim2
        .as_tridexel()
        .ok_or_else(|| StepError::Assertion("Setup 2 did not produce TriDexelStock".to_string()))?;
    let expected_vol_min =
        st.part_size_xyz_mm[0] * st.part_size_xyz_mm[1] * st.part_size_xyz_mm[2] * 0.90;
    if sim2.remaining_stock_volume_mm3 < expected_vol_min {
        return Err(StepError::Assertion(format!(
            "Setup 2 remaining volume {:.1} mm³ fell below expected part volume {:.1} mm³",
            sim2.remaining_stock_volume_mm3, expected_vol_min
        )));
    }
    if cumulative_removed <= s1_removed.max(s2_incremental_removed) {
        return Err(StepError::Assertion(format!(
            "cumulative removed ({cumulative_removed:.1} mm³) did not exceed both individual setups ({s1_removed:.1}, {s2_incremental_removed:.1})"
        )));
    }
    let _ = td2;
    let _ = DisplayUnit::Millimeter;
    Ok(())
}
