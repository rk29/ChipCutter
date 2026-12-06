//! Driver-agnostic orientation, stock placement, and workholding workflows:
//! - 4th-axis rotary module collision fixtures (`run_rotary_module_fixture`)
//! - SMW 20mm staggered default grid, `"makera-z1"` alias, and opposing clamps
//!   (`run_smw_plate_alias_and_opposing_clamps`)
//! - Per-setup model pose independence, two-setup volumetric carryover, and Undo
//!   (`run_per_setup_model_pose_carryover_and_undo`)
//! - Arbitrary oriented/tilted stock volumetric promotion & round-trip persistence
//!   (`run_oriented_stock_volumetric_sim_and_roundtrip`)

use chip_cad::CadDocument;
use chip_cam::{
    AxisAnchor, BoxAnchor27, FacingParams, FixtureGridPattern, FixtureKind, FixturePlatePreset,
    HeightReference, HeightSpec, MachiningBoundaryMode, Operation, OperationKind,
    OperationRotaryMode, RotaryAxisKind, RotaryChuckKind, RotaryDriveMode, RotaryFixturePreset,
    RotaryJawOrientation, Setup, SetupModelTransform, StockAxis, StockTransform, StrategyParams,
    WcsOriginMode, WorkOffsetSlot, resolve_setup_fixtures_parametric,
};
use chip_fixtures::sample_rotary_shaft_stl_bytes;
use chip_math::{DVec2, DVec3, DisplayUnit, ParamLength};
use chip_project::{
    FixturePlateWorkflowConfig, FlipAxis, FlipJigPinCount, ProjectDocument, ToolpathCache,
};
use chip_sim::{SimDiagnosticCounts, SimEngineKind, SimResolution, SimVerificationConfig};

use crate::{
    builders::{
        project::{
            ProjectBuilder, adaptive_3d_op, build_plate_project_and_doc, facing_op,
            fixed_cylinder_stock, relative_box_stock,
        },
        tools::find_flat_endmill_id,
    },
    driver::{
        BddDriver, DriverFixturePlateRequest, DriverGenerateRequest, DriverModelPoseSpec,
        DriverSimResult, DriverSimSetupRequest,
    },
    registry::StepError,
};

/// Request parameters for verifying built-in 4th-axis rotary module collision fixtures.
#[derive(Debug, Clone)]
pub struct RotaryFixtureRequest {
    pub preset: RotaryFixturePreset,
    pub chuck_kind: RotaryChuckKind,
    pub jaw_orientation: RotaryJawOrientation,
    pub include_tailstock: bool,
    pub stock_diameter_mm: f64,
    pub stock_length_mm: f64,
}

/// Outcome of [`run_rotary_module_fixture`].
#[derive(Debug, Clone)]
pub struct RotaryFixtureOutcome {
    pub default_chuck_is_four_jaw: bool,
    pub applied_chuck_kind: RotaryChuckKind,
    pub applied_jaw_orientation: RotaryJawOrientation,
    pub has_tailstock: bool,
    pub resolved_triangle_count: usize,
    pub resolved_span_u_mm: f64,
    pub encroaching_fixture_collisions: usize,
    pub safe_fixture_collisions: usize,
}

/// Request parameters for verifying SMW 20mm staggered default grid, `"makera-z1"` alias
/// resolution, and opposite-end/side balanced clamps.
#[derive(Debug, Clone)]
pub struct SmwAliasClampsRequest {
    pub part_size_xyz_mm: [f64; 3],
    pub flip_axis: FlipAxis,
}

/// Outcome of [`run_smw_plate_alias_and_opposing_clamps`].
#[derive(Debug, Clone)]
pub struct SmwAliasClampsOutcome {
    pub smw_default_pattern: FixtureGridPattern,
    pub alias_resolved_id: String,
    pub alias_resolved_name: String,
    pub clamp_count: usize,
    pub clamp_inward_dot: f64,
    pub sim_fixture_collisions: usize,
    pub sim_rapid_crashes: usize,
}

/// Request parameters for verifying independent per-setup model orientation & placement,
/// two-setup volumetric carryover, and Undo rollback.
#[derive(Debug, Clone)]
pub struct PerSetupModelPoseRequest {
    pub part_size_xyz_mm: [f64; 3],
    pub setup1_axis: [f64; 3],
    pub setup1_angle_deg: f64,
    pub setup1_translate_mm: [f64; 3],
    pub setup2_euler_deg: [f64; 3],
    pub setup2_translate_mm: [f64; 3],
}

/// Outcome of [`run_per_setup_model_pose_carryover_and_undo`].
#[derive(Debug, Clone)]
pub struct PerSetupModelPoseOutcome {
    pub setup1_model_aabb_size: [f64; 3],
    pub setup2_model_aabb_size: [f64; 3],
    pub setup1_pose_unchanged_after_setup2_edit: bool,
    pub setup1_pose_applied: SetupModelTransform,
    pub setup2_pose_applied: SetupModelTransform,
    pub carryover_from_setup1: Option<String>,
    pub setup1_removed_volume_mm3: f64,
    pub setup2_starting_volume_mm3: f64,
    pub setup2_initial_volume_mm3: f64,
    pub total_critical_errors: usize,
    pub pose_restored_after_undo: bool,
}

/// Request parameters for verifying arbitrary rotated/translated stock orientation, automatic
/// volumetric Tri-Dexel promotion, facing + 3D roughing clearance, and `.chip.toml` round-trip
/// persistence.
#[derive(Debug, Clone)]
pub struct OrientedStockRequest {
    pub part_size_xyz_mm: [f64; 3],
    pub tilt_rx_deg: f64,
    pub tilt_ry_deg: f64,
    pub yaw_rz_deg: f64,
    pub translate_mm: [f64; 3],
    pub stock_margin_xy_mm: f64,
    pub stock_margin_top_mm: f64,
    pub stock_margin_bottom_mm: f64,
}

/// Outcome of [`run_oriented_stock_volumetric_sim_and_roundtrip`].
#[derive(Debug, Clone)]
pub struct OrientedStockOutcome {
    pub requires_volumetric_sim: bool,
    pub sim_stock_kind: String,
    pub facing_and_roughing_generated: bool,
    pub removed_volume_mm3: f64,
    pub critical_error_count: usize,
    pub reloaded_stock_transform: StockTransform,
}

/// Computes the exact [`SetupModelTransform`] from a [`DriverModelPoseSpec`] and `cad_doc`.
pub(crate) fn compute_model_pose_from_spec(
    spec: &DriverModelPoseSpec,
    cad_doc: &CadDocument,
) -> Result<SetupModelTransform, StepError> {
    let pose = match spec {
        DriverModelPoseSpec::AxisAngle {
            axis,
            angle_deg,
            translate_mm,
        } => {
            let pivot = cad_doc.aabb_mm.center();
            SetupModelTransform::IDENTITY
                .rotated_axis_angle_deg(DVec3::from_array(*axis), *angle_deg, pivot)
                .map_err(|e| StepError::Execution(format!("compute axis-angle model pose: {e}")))?
                .translated_by(DVec3::from_array(*translate_mm))
        }
        DriverModelPoseSpec::Euler {
            euler_deg,
            translate_mm,
        } => SetupModelTransform::with_euler_deg(*euler_deg, *translate_mm),
    };
    pose.validate()
        .map_err(|e| StepError::Execution(format!("validate model pose: {e}")))?;
    Ok(pose)
}

/// Executes Scenario 1: built-in 4th-axis rotary module collision fixtures + encroaching vs. safe
/// simulation using atomic [`BddDriver`] primitives.
pub(crate) fn run_rotary_module_fixture(
    driver: &mut dyn BddDriver,
    req: &RotaryFixtureRequest,
) -> Result<RotaryFixtureOutcome, StepError> {
    // 1. Default preset check (no chuck/jaw override) verifies Carvera Air & Makera Z1 default 4-jaw.
    let (mut default_proj, cad_doc, stl_bytes) = build_rotary_fixture_project(req, true)?;
    let def_idx = driver.add_rotary_module_fixture(
        &mut default_proj,
        0,
        &cad_doc,
        Some(("shaft.stl", &stl_bytes)),
        req.preset,
        None,
        None,
        req.include_tailstock,
    )?;
    let default_chuck_is_four_jaw = matches!(
        &default_proj.setups[0].fixtures[def_idx].kind,
        FixtureKind::RotaryModule(rot) if rot.chuck_kind == RotaryChuckKind::FourJaw
    );

    // 2. Encroaching setup: add rotary fixture with requested chuck/jaws/tailstock, generate & sim.
    let (mut enc_proj, _, _) = build_rotary_fixture_project(req, true)?;
    let enc_idx = driver.add_rotary_module_fixture(
        &mut enc_proj,
        0,
        &cad_doc,
        Some(("shaft.stl", &stl_bytes)),
        req.preset,
        Some(req.chuck_kind),
        Some(req.jaw_orientation),
        req.include_tailstock,
    )?;
    let (applied_chuck_kind, applied_jaw_orientation, has_tailstock) =
        match &enc_proj.setups[0].fixtures[enc_idx].kind {
            FixtureKind::RotaryModule(rot) => {
                (rot.chuck_kind, rot.jaw_orientation, rot.include_tailstock)
            }
            _ => {
                return Err(StepError::Assertion(
                    "expected FixtureKind::RotaryModule after add_rotary_module_fixture"
                        .to_string(),
                ));
            }
        };
    let (resolved_triangle_count, resolved_span_u_mm) =
        inspect_rotary_fixture_geometry(&enc_proj.setups[0], &cad_doc, enc_proj.display_units)?;

    let mut enc_cache = ToolpathCache::new(32);
    let enc_gen = driver.generate_project(DriverGenerateRequest {
        project: &mut enc_proj,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &mut enc_cache,
        model_bytes: Some(("shaft.stl", &stl_bytes)),
        setup_filter: None,
        op_filter: None,
    })?;
    if !enc_gen.is_ok() {
        return Err(StepError::Execution(format!(
            "encroaching rotary op generation failed: {:?}",
            enc_gen.errors
        )));
    }
    let enc_sim = driver.simulate_setup(DriverSimSetupRequest::new(
        &enc_proj,
        0,
        &cad_doc,
        1,
        &enc_cache,
        Some(("shaft.stl", &stl_bytes)),
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    ))?;
    let encroaching_fixture_collisions = enc_sim.diagnostic_counts().fixture_collision;

    // 3. Safe-clearance setup: same rotary fixture, safe pass over middle of bar stock.
    let (mut safe_proj, _, _) = build_rotary_fixture_project(req, false)?;
    let _ = driver.add_rotary_module_fixture(
        &mut safe_proj,
        0,
        &cad_doc,
        Some(("shaft.stl", &stl_bytes)),
        req.preset,
        Some(req.chuck_kind),
        Some(req.jaw_orientation),
        req.include_tailstock,
    )?;
    let mut safe_cache = ToolpathCache::new(32);
    let safe_gen = driver.generate_project(DriverGenerateRequest {
        project: &mut safe_proj,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &mut safe_cache,
        model_bytes: Some(("shaft.stl", &stl_bytes)),
        setup_filter: None,
        op_filter: None,
    })?;
    if !safe_gen.is_ok() {
        return Err(StepError::Execution(format!(
            "safe rotary op generation failed: {:?}",
            safe_gen.errors
        )));
    }
    let safe_sim = driver.simulate_setup(DriverSimSetupRequest::new(
        &safe_proj,
        0,
        &cad_doc,
        1,
        &safe_cache,
        Some(("shaft.stl", &stl_bytes)),
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    ))?;
    let safe_fixture_collisions = safe_sim.diagnostic_counts().fixture_collision;

    Ok(RotaryFixtureOutcome {
        default_chuck_is_four_jaw,
        applied_chuck_kind,
        applied_jaw_orientation,
        has_tailstock,
        resolved_triangle_count,
        resolved_span_u_mm,
        encroaching_fixture_collisions,
        safe_fixture_collisions,
    })
}

/// Executes Scenario 2: SMW 20mm staggered default grid, `"makera-z1"` alias resolution, and
/// balanced opposing 2-clamp plate flip wizard + multi-setup simulation.
pub(crate) fn run_smw_plate_alias_and_opposing_clamps(
    driver: &mut dyn BddDriver,
    req: &SmwAliasClampsRequest,
) -> Result<SmwAliasClampsOutcome, StepError> {
    let resolved_m = driver.resolve_machine_profile("makera-z1")?;

    // 1. Verify adding SMW 20mm plate through driver defaults to StaggeredCombined hole pattern.
    let (mut plate_proj, cad_doc, step_text, cfg) =
        build_smw_plate_flip_project(req.part_size_xyz_mm, req.flip_axis)?;
    let model_bytes = Some(("part.step", step_text.as_bytes()));
    let plate_summary = driver.add_fixture_plate_with_hardware(
        &mut plate_proj,
        0,
        &cad_doc,
        model_bytes,
        &DriverFixturePlateRequest {
            preset: FixturePlatePreset::SmwMetric20mm,
            pins: Vec::new(),
            clamps: Vec::new(),
            snap_to_nearest_valid: true,
            invalid_pin_grid: None,
            invalid_clamp_grid: None,
        },
    )?;
    let smw_default_pattern = match &plate_proj.setups[0].fixtures[plate_summary.fixture_idx].kind {
        FixtureKind::FixturePlate { hole_pattern, .. } => *hole_pattern,
        _ => {
            return Err(StepError::Assertion(
                "expected FixtureKind::FixturePlate after add_fixture_plate_with_hardware"
                    .to_string(),
            ));
        }
    };

    // 2. Run modular fixture plate flip wizard with 2 clamps & simulate all setups.
    let (mut flip_proj, _, _, _) =
        build_smw_plate_flip_project(req.part_size_xyz_mm, req.flip_axis)?;
    let flip_out =
        driver.run_fixture_plate_flip_wizard(&mut flip_proj, 0, &cad_doc, model_bytes, &cfg)?;
    let (clamp_count, clamp_inward_dot) =
        inspect_plate_opposing_clamps(&flip_proj.setups[flip_out.setup1_idx])?;

    let mut cache = ToolpathCache::new(64);
    let gen_out = driver.generate_project(DriverGenerateRequest {
        project: &mut flip_proj,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &mut cache,
        model_bytes,
        setup_filter: None,
        op_filter: None,
    })?;
    if !gen_out.is_ok() {
        return Err(StepError::Execution(format!(
            "generate SMW plate flip ops: {:?}",
            gen_out.errors
        )));
    }
    let sims = driver.simulate_all_setups(&mut flip_proj, &cad_doc, 1, &mut cache, model_bytes)?;
    let sim_counts: SimDiagnosticCounts = sims.iter().map(DriverSimResult::diagnostic_counts).sum();

    Ok(SmwAliasClampsOutcome {
        smw_default_pattern,
        alias_resolved_id: resolved_m.id,
        alias_resolved_name: resolved_m.name,
        clamp_count,
        clamp_inward_dot,
        sim_fixture_collisions: sim_counts.fixture_collision,
        sim_rapid_crashes: sim_counts.rapid_into_stock,
    })
}

/// Executes Scenario 3: independent per-setup `SetupModelTransform`, two-setup volumetric stock
/// carryover simulation, and Undo/revert restoration.
pub(crate) fn run_per_setup_model_pose_carryover_and_undo(
    driver: &mut dyn BddDriver,
    req: &PerSetupModelPoseRequest,
) -> Result<PerSetupModelPoseOutcome, StepError> {
    let (mut project, cad_doc, step_text) = build_two_setup_model_pose_project(req)?;
    let model_bytes = Some(("part.step", step_text.as_bytes()));

    // 1. Orient Setup 1 via arbitrary axis-angle + linear placement.
    driver.set_setup_model_pose(
        &mut project,
        0,
        &cad_doc,
        model_bytes,
        &DriverModelPoseSpec::AxisAngle {
            axis: req.setup1_axis,
            angle_deg: req.setup1_angle_deg,
            translate_mm: req.setup1_translate_mm,
        },
    )?;
    let setup1_pose_before_s2 = project.setups[0].model_transform;

    // 2. Orient Setup 2 independently via Euler Rx/Ry/Rz + linear placement.
    driver.set_setup_model_pose(
        &mut project,
        1,
        &cad_doc,
        model_bytes,
        &DriverModelPoseSpec::Euler {
            euler_deg: req.setup2_euler_deg,
            translate_mm: req.setup2_translate_mm,
        },
    )?;
    let setup1_pose_applied = project.setups[0].model_transform;
    let setup2_pose_applied = project.setups[1].model_transform;
    let setup1_pose_unchanged_after_setup2_edit = setup1_pose_applied == setup1_pose_before_s2;

    // Snapshot posed two-setup project before reverting Setup 2 so stateful drivers (InProcess/GUI)
    // exercise real Undo immediately after the Setup 2 edit before simulation resets scene state.
    let mut posed_project = project.clone();
    let undone = driver.revert_setup_model_pose(&mut project, 1, &cad_doc, model_bytes)?;
    let pose_restored_after_undo = undone
        && project.setups[1].model_transform.is_identity()
        && project.setups[0].model_transform == setup1_pose_applied;

    // 3. Resolve independent model bounds in Setup 1 and Setup 2 through the driver.
    let rs1 = driver.resolve_setup(&posed_project, 0, &cad_doc, model_bytes)?;
    let rs2 = driver.resolve_setup(&posed_project, 1, &cad_doc, model_bytes)?;
    let s1_sz = rs1.model_aabb_wcs.size();
    let s2_sz = rs2.model_aabb_wcs.size();

    // 4. Generate and run full two-setup volumetric carryover simulation.
    let mut cache = ToolpathCache::new(64);
    let gen_out = driver.generate_project(DriverGenerateRequest {
        project: &mut posed_project,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &mut cache,
        model_bytes,
        setup_filter: None,
        op_filter: None,
    })?;
    if !gen_out.is_ok() {
        return Err(StepError::Execution(format!(
            "generate two-setup posed ops: {:?}",
            gen_out.errors
        )));
    }
    let sims =
        driver.simulate_all_setups(&mut posed_project, &cad_doc, 1, &mut cache, model_bytes)?;
    if sims.len() < 2 {
        return Err(StepError::Assertion(
            "expected 2 setup simulation results".to_string(),
        ));
    }
    let sim1 = &sims[0];
    let sim2 = &sims[1];
    let total_critical_errors = sim1.critical_error_count + sim2.critical_error_count;

    Ok(PerSetupModelPoseOutcome {
        setup1_model_aabb_size: [s1_sz.x, s1_sz.y, s1_sz.z],
        setup2_model_aabb_size: [s2_sz.x, s2_sz.y, s2_sz.z],
        setup1_pose_unchanged_after_setup2_edit,
        setup1_pose_applied,
        setup2_pose_applied,
        carryover_from_setup1: sim2.carried_over_from_setup.clone(),
        setup1_removed_volume_mm3: sim1.removed_volume_mm3,
        setup2_starting_volume_mm3: sim2.starting_stock_volume_mm3,
        setup2_initial_volume_mm3: sim2.initial_stock_volume_mm3,
        total_critical_errors,
        pose_restored_after_undo,
    })
}

/// Executes Scenario 4: arbitrary rotated & translated `StockTransform`, automatic volumetric
/// Tri-Dexel promotion on X/Y tilt, facing + 3D roughing clearance, and `.chip.toml` round-trip.
pub(crate) fn run_oriented_stock_volumetric_sim_and_roundtrip(
    driver: &mut dyn BddDriver,
    req: &OrientedStockRequest,
) -> Result<OrientedStockOutcome, StepError> {
    let (mut project, cad_doc, step_text, stock_xf) = build_oriented_stock_project(req)?;
    let model_bytes = Some(("part.step", step_text.as_bytes()));

    driver.set_setup_stock_transform(&mut project, 0, &cad_doc, model_bytes, stock_xf)?;
    let requires_volumetric_sim = project.setups[0].requires_volumetric_sim(&project.tools);

    let reloaded = driver.save_and_reload_project(&project)?;
    let reloaded_stock_transform = reloaded.setups[0].stock_transform;

    let mut cache = ToolpathCache::new(64);
    let gen_out = driver.generate_project(DriverGenerateRequest {
        project: &mut project,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &mut cache,
        model_bytes,
        setup_filter: None,
        op_filter: None,
    })?;
    if !gen_out.is_ok() {
        return Err(StepError::Execution(format!(
            "generate oriented stock ops: {:?}",
            gen_out.errors
        )));
    }
    let facing_and_roughing_generated = gen_out.generated.len() >= 2
        && gen_out
            .generated
            .iter()
            .all(|(_, _, tp)| !tp.events.is_empty());

    // Pass Heightmap to prove Setup::requires_volumetric_sim() auto-promotes to TriDexel.
    let sim = driver.simulate_setup(DriverSimSetupRequest::new(
        &project,
        0,
        &cad_doc,
        1,
        &cache,
        model_bytes,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    ))?;

    Ok(OrientedStockOutcome {
        requires_volumetric_sim,
        sim_stock_kind: sim.stock_kind,
        facing_and_roughing_generated,
        removed_volume_mm3: sim.removed_volume_mm3,
        critical_error_count: sim.critical_error_count,
        reloaded_stock_transform,
    })
}

// ── Shared geometry/project builders & inspectors ───────────────────────────────────────────────

fn build_rotary_fixture_project(
    req: &RotaryFixtureRequest,
    encroach_chuck: bool,
) -> Result<(ProjectDocument, CadDocument, Vec<u8>), StepError> {
    let stl_bytes = sample_rotary_shaft_stl_bytes();
    let cad_doc = chip_cad::load_mesh_cad_document(
        "shaft.stl",
        &stl_bytes,
        &chip_cad::MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load sample rotary shaft STL: {e}")))?;

    let machine_id = match req.preset {
        RotaryFixturePreset::MakeraZ14thAxis => "carvera-z1",
        RotaryFixturePreset::CarveraAir4thAxis | RotaryFixturePreset::Custom => "carvera-air",
    };
    let mut project = ProjectBuilder::new("Rotary Module Fixture")
        .machine_id(machine_id)
        .with_starter_tools()
        .with_model_bytes("model_shaft", "shaft.stl", &stl_bytes)
        .with_setup_wcs_origin(WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27 {
                x: AxisAnchor::Center,
                y: AxisAnchor::Center,
                z: AxisAnchor::Center,
            },
        })
        .with_setup_stock(fixed_cylinder_stock(
            StockAxis::X,
            req.stock_diameter_mm,
            req.stock_length_mm,
            0.0,
        ))
        .build();

    let tool_id = find_flat_endmill_id(&project)?;
    let stock_r = 0.5 * req.stock_diameter_mm;
    let setup = &mut project.setups[0];
    setup.name = "Rotary 4th-Axis Setup".to_string();
    setup.rotary.mode = RotaryDriveMode::Indexed3Plus1;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.chuck_end_positive = false;
    setup.rotary.chuck_diameter = ParamLength::from_mm(50.0);
    setup.rotary.chuck_length = ParamLength::from_mm(32.0);
    setup.auto_avoid_fixtures_on_rapids = true;

    let mut face_op = Operation::new("op_face", "Rotary Top Flat", OperationKind::Facing);
    face_op.tool_id = Some(tool_id);
    face_op.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg: 0.0 };
    let mut fp = FacingParams {
        stepover: ParamLength::from_mm(3.0),
        pass_extension: ParamLength::from_mm(1.0),
        ..FacingParams::default()
    };
    fp.boundary.boundary_mode = MachiningBoundaryMode::ModelBoundingBox;
    if encroach_chuck {
        fp.boundary.model_bounds_offset_x_neg = ParamLength::from_mm(-22.0);
        fp.boundary.model_bounds_offset_x_pos = ParamLength::from_mm(40.0);
    } else {
        fp.boundary.model_bounds_offset_x_neg = ParamLength::from_mm(-22.0);
        fp.boundary.model_bounds_offset_x_pos = ParamLength::from_mm(-22.0);
    }
    face_op.strategy = Some(StrategyParams::Facing(fp));
    face_op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    face_op.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, (stock_r - 1.5).max(4.0));
    face_op.passes.max_stepdown = ParamLength::from_mm(1.5);
    setup.operations.push(face_op);

    Ok((project, cad_doc, stl_bytes))
}

fn inspect_rotary_fixture_geometry(
    setup: &Setup,
    cad_doc: &CadDocument,
    display_unit: DisplayUnit,
) -> Result<(usize, f64), StepError> {
    let rs = setup
        .resolve_with_sketches(cad_doc, &[], display_unit)
        .map_err(|e| StepError::Execution(format!("resolve rotary setup: {e}")))?;
    let resolved_fixtures = resolve_setup_fixtures_parametric(setup, &rs, display_unit)
        .map_err(|e| StepError::Execution(format!("resolve rotary fixtures: {e}")))?;
    let rotary = resolved_fixtures
        .iter()
        .find(|f| f.fixture_id.contains("rotary"))
        .or_else(|| resolved_fixtures.first())
        .ok_or_else(|| {
            StepError::Assertion("expected resolved rotary module fixture".to_string())
        })?;
    let span_u = rotary.aabb_wcs.max.x - rotary.aabb_wcs.min.x;
    Ok((rotary.mesh_wcs.triangles.len(), span_u))
}

fn inspect_plate_opposing_clamps(setup: &Setup) -> Result<(usize, f64), StepError> {
    let clamps = setup
        .fixtures
        .iter()
        .find_map(|f| match &f.kind {
            FixtureKind::FixturePlate { clamps, .. } => Some(clamps.as_slice()),
            _ => None,
        })
        .ok_or_else(|| StepError::Assertion("setup missing modular FixturePlate".to_string()))?;
    if clamps.len() != 2 {
        return Ok((clamps.len(), 1.0));
    }
    let dir = |yaw_deg: f64| {
        let r = yaw_deg.to_radians();
        DVec2::new(r.cos(), r.sin())
    };
    let dot = dir(clamps[0].yaw_deg).dot(dir(clamps[1].yaw_deg));
    Ok((clamps.len(), dot))
}

fn build_smw_plate_flip_project(
    part_size_xyz_mm: [f64; 3],
    flip_axis: FlipAxis,
) -> Result<
    (
        ProjectDocument,
        CadDocument,
        String,
        FixturePlateWorkflowConfig,
    ),
    StepError,
> {
    let [lx, ly, lz] = part_size_xyz_mm;
    let (mut project, cad_doc, step_bytes) =
        build_plate_project_and_doc("SMW Staggered Clamps", lx, ly, lz)?;
    let step_text = String::from_utf8(step_bytes)
        .map_err(|e| StepError::Execution(format!("plate STEP UTF-8: {e}")))?;
    project.setups[0].stock = relative_box_stock(4.0, 1.5, 3.0);

    let cfg = FixturePlateWorkflowConfig {
        plate_preset: FixturePlatePreset::SmwMetric20mm,
        flip_axis,
        pin_count: FlipJigPinCount::default(),
        clamp_count: 2,
        ..FixturePlateWorkflowConfig::default()
    };
    Ok((project, cad_doc, step_text, cfg))
}

fn build_two_setup_model_pose_project(
    req: &PerSetupModelPoseRequest,
) -> Result<(ProjectDocument, CadDocument, String), StepError> {
    let [lx, ly, lz] = req.part_size_xyz_mm;
    let (mut project, cad_doc, step_bytes) =
        build_plate_project_and_doc("Per-Setup Model Pose", lx, ly, lz)?;
    let step_text = String::from_utf8(step_bytes)
        .map_err(|e| StepError::Execution(format!("plate STEP UTF-8: {e}")))?;

    let stock_cfg = relative_box_stock(4.0, 2.0, 2.0);
    let tool_id = find_flat_endmill_id(&project)?;

    let s1 = &mut project.setups[0];
    s1.id = "setup_1".to_string();
    s1.name = "Setup 1 (Op 1)".to_string();
    s1.wcs_slot = WorkOffsetSlot::G54;
    s1.stock = stock_cfg.clone();
    s1.operations.push(facing_op(
        "op1_face",
        "Op 1 Facing",
        tool_id.clone(),
        1.5,
        3.0,
    ));

    let mut s2 = Setup::new("setup_2", "Setup 2 (Op 2)", WorkOffsetSlot::G55);
    s2.stock = stock_cfg;
    s2.carryover_from_setup_id = Some("setup_1".to_string());
    s2.operations
        .push(facing_op("op2_face", "Op 2 Facing", tool_id, 1.5, 3.0));
    project.setups.push(s2);

    Ok((project, cad_doc, step_text))
}

fn build_oriented_stock_project(
    req: &OrientedStockRequest,
) -> Result<(ProjectDocument, CadDocument, String, StockTransform), StepError> {
    let [lx, ly, lz] = req.part_size_xyz_mm;
    let (mut project, cad_doc, step_bytes) =
        build_plate_project_and_doc("Oriented Stock", lx, ly, lz)?;
    let step_text = String::from_utf8(step_bytes)
        .map_err(|e| StepError::Execution(format!("plate STEP UTF-8: {e}")))?;
    let tool_id = find_flat_endmill_id(&project)?;

    let setup = &mut project.setups[0];
    setup.name = "Tilted Stock Setup".to_string();
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = relative_box_stock(
        req.stock_margin_xy_mm,
        req.stock_margin_top_mm,
        req.stock_margin_bottom_mm,
    );

    let mut face_op = facing_op("op_face", "Face Sloped Top", tool_id.clone(), 2.0, 3.5);
    face_op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.5);
    setup.operations.push(face_op);

    let mut rough_op = adaptive_3d_op("op_rough3d", "3D Adaptive Rough", tool_id, 3.0);
    rough_op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.5);
    rough_op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -3.0);
    rough_op.passes.stock_to_leave_radial = ParamLength::from_mm(0.4);
    rough_op.passes.stock_to_leave_axial = ParamLength::from_mm(0.4);
    setup.operations.push(rough_op);

    let stock_xf = StockTransform::with_euler_deg(
        [req.tilt_rx_deg, req.tilt_ry_deg, req.yaw_rz_deg],
        req.translate_mm,
    );
    stock_xf
        .validate()
        .map_err(|e| StepError::Execution(format!("validate stock_transform: {e}")))?;

    Ok((project, cad_doc, step_text, stock_xf))
}
