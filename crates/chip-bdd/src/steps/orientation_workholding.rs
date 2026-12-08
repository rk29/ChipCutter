//! Composable BDD step definitions for per-setup orientation, stock placement, and workholding:
//! - `behavior/setups/rotary_fixtures_and_plate_clamps.feature`
//! - `behavior/setups/per_setup_orientation_and_stock_placement.feature`

use chip_cam::{
    FixtureGridPattern, FixtureKind, FixturePlatePreset, RotaryChuckKind, RotaryFixturePreset,
    RotaryJawOrientation, SetupModelTransform, StockTransform,
};
use chip_project::{FixturePlateWorkflowConfig, FlipAxis, ToolpathCache};
use chip_sim::{SimDiagnosticCounts, SimEngineKind, SimResolution, SimVerificationConfig};

use crate::{
    driver::{
        DriverFixturePlateRequest, DriverGenerateRequest, DriverModelPoseSpec, DriverSimResult,
        DriverSimSetupRequest,
    },
    registry::{StepError, StepRegistry},
    steps::{common::cached_toolpath, params::PoseRotationMode},
    template::StepArgs,
    workflows::orientation_workholding::{
        OrientedStockOutcome, OrientedStockRequest, PerSetupModelPoseOutcome,
        PerSetupModelPoseRequest, RotaryFixtureOutcome, RotaryFixtureRequest,
        SmwAliasClampsOutcome, SmwAliasClampsRequest, build_oriented_stock_project,
        build_rotary_fixture_project, build_smw_plate_flip_project,
        build_two_setup_model_pose_project, inspect_plate_opposing_clamps,
        inspect_rotary_fixture_geometry,
    },
    world::BddWorld,
};

/// Mutable state for orientation, stock placement, and workholding scenarios.
#[derive(Debug, Default)]
pub struct OrientationWorkholdingState {
    // 4th-axis rotary module fixtures
    pub rotary_req: Option<RotaryFixtureRequest>,
    pub rotary_default_chuck_is_four_jaw: bool,
    pub rotary_applied_chuck_kind: Option<RotaryChuckKind>,
    pub rotary_applied_jaw_orientation: Option<RotaryJawOrientation>,
    pub rotary_has_tailstock: bool,
    pub rotary_resolved_triangle_count: usize,
    pub rotary_resolved_span_u_mm: f64,
    pub pending_rotary_encroach: bool,
    pub rotary_encroaching_collisions: Option<usize>,

    // SMW 20mm staggered default grid, Makera Z1 alias, opposing clamps
    pub smw_req: Option<SmwAliasClampsRequest>,
    pub smw_flip_cfg: Option<FixturePlateWorkflowConfig>,
    pub smw_default_pattern: Option<FixtureGridPattern>,
    pub smw_alias_resolved_id: Option<String>,
    pub smw_alias_resolved_name: Option<String>,
    pub smw_clamp_count: Option<usize>,
    pub smw_clamp_inward_dot: Option<f64>,

    // Per-setup model pose independence, carryover, Undo
    pub model_pose_req: Option<PerSetupModelPoseRequest>,
    pub setup1_pose_before_s2: Option<SetupModelTransform>,
    pub setup1_pose_applied: Option<SetupModelTransform>,
    pub setup2_pose_applied: Option<SetupModelTransform>,
    pub setup1_pose_unchanged_after_s2_edit: bool,
    pub setup1_model_aabb_size: Option<[f64; 3]>,
    pub setup2_model_aabb_size: Option<[f64; 3]>,
    pub pose_restored_after_undo: Option<bool>,

    // Oriented/tilted stock volumetric promotion & round-trip
    pub oriented_stock_req: Option<OrientedStockRequest>,
    pub oriented_stock_target_xf: Option<StockTransform>,
    pub oriented_requires_volumetric_sim: Option<bool>,
}

/// Registers canonical composable step bindings for orientation, stock placement, and workholding.
pub fn register(reg: &mut StepRegistry) {
    // ── rotary_fixtures_and_plate_clamps.feature ──
    reg.given(
        "a 4th-axis rotary setup with cylindrical stock and a built-in rotary machine profile",
        given_rotary_setup_for_module_fixture,
    );
    reg.then(
        "the rotary module fixture defaults to a four-jaw chuck and resolves headstock, chuck, and tailstock keep-out geometry",
        then_rotary_fixture_resolves_geometry_and_jaws,
    );

    reg.given(
        "a part mounted on raw stock ready for a metric modular fixture plate flip setup",
        given_part_for_metric_plate_flip,
    );
    reg.when(
        "I resolve the Makera Z1 machine alias",
        when_resolve_makera_z1_machine_alias,
    );
    reg.then(
        "the metric modular fixture plate defaults to a staggered combined hole grid",
        then_smw_defaults_to_staggered_combined,
    );
    reg.then(
        "the Makera Z1 machine alias resolves cleanly to the Makera Z1 profile",
        then_makera_z1_alias_resolves_cleanly,
    );
    reg.then(
        "the two generated low-profile clamps are positioned on opposing ends or sides of the workpiece",
        then_two_clamps_positioned_on_opposing_sides,
    );

    // ── per_setup_orientation_and_stock_placement.feature ──
    reg.given(
        "a two-setup project sharing one 3D part model with stock carryover from Setup 1 to Setup 2",
        given_two_setup_shared_model_carryover,
    );
    reg.when_template(
        "I orient and position the part in Setup {setup:usize} using {rotation:PoseRotationMode} and linear placement",
        when_orient_part_in_setup_pose,
    );
    reg.then(
        "Setup 1 and Setup 2 resolve independent part bounds without altering each other",
        then_two_setups_resolve_independent_bounds,
    );
    reg.then(
        "two-setup volumetric carryover reduces Setup 2 starting stock with zero critical crashes or gouges",
        then_two_setup_carryover_reduces_stock_cleanly,
    );

    reg.given(
        "a setup with a 3D part model and raw stock ready for arbitrary orientation and placement",
        given_setup_ready_for_oriented_stock,
    );
    reg.when(
        "I rotate and translate the raw stock with an out-of-plane tilt",
        when_rotate_and_translate_raw_stock,
    );
    reg.then(
        "tilted stock automatically selects volumetric stock simulation",
        then_tilted_stock_selects_volumetric_sim,
    );
    reg.then(
        "facing and 3D roughing clear the oriented blank with zero rapid crashes or gouges",
        then_facing_and_roughing_clear_oriented_blank,
    );
}

// ── 4th-axis rotary module fixtures ──────────────────────────────────────────────────────────────

fn given_rotary_setup_for_module_fixture(world: &mut BddWorld) -> Result<(), StepError> {
    let preset = *world
        .rng
        .pick(
            "rotary_fixture_preset",
            &[
                RotaryFixturePreset::CarveraAir4thAxis,
                RotaryFixturePreset::MakeraZ14thAxis,
            ],
        )
        .ok_or_else(|| StepError::Execution("pick rotary fixture preset".to_string()))?;
    let chuck_kind = *world
        .rng
        .pick(
            "rotary_fixture_chuck",
            &[RotaryChuckKind::FourJaw, RotaryChuckKind::ThreeJaw],
        )
        .ok_or_else(|| StepError::Execution("pick rotary chuck kind".to_string()))?;
    let jaw_orientation = *world
        .rng
        .pick(
            "rotary_fixture_jaws",
            &[RotaryJawOrientation::Reverse, RotaryJawOrientation::Forward],
        )
        .ok_or_else(|| StepError::Execution("pick rotary jaw orientation".to_string()))?;
    let stock_diameter_mm = world
        .rng
        .f64_step("rotary_fixture_stock_dia_mm", 46.0, 52.0, 2.0);
    let stock_length_mm = world
        .rng
        .f64_step("rotary_fixture_stock_len_mm", 100.0, 120.0, 5.0);

    let req = RotaryFixtureRequest {
        preset,
        chuck_kind,
        jaw_orientation,
        include_tailstock: true,
        stock_diameter_mm,
        stock_length_mm,
    };
    let (safe_proj, cad_doc, stl_bytes) = build_rotary_fixture_project(&req, false)?;

    world.project = Some(safe_proj);
    world.cad_doc = Some(cad_doc);
    world.set_primary_model_bytes("shaft.stl", stl_bytes);
    world.active_setup_idx = 0;
    world.orientation_workholding.rotary_req = Some(req);
    Ok(())
}

pub(crate) fn when_add_rotary_module_fixture_to_setup(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let req = world
        .orientation_workholding
        .rotary_req
        .clone()
        .ok_or_else(|| StepError::MissingState("rotary_req".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    // Verify default preset chuck without chuck/jaw override (Carvera Air & Makera Z1 default 4-jaw).
    let mut default_proj = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let def_idx = world.driver.add_rotary_module_fixture(
        &mut default_proj,
        0,
        cad_doc,
        model_ref,
        req.preset,
        None,
        None,
        req.include_tailstock,
    )?;
    let default_chuck_is_four_jaw = matches!(
        &default_proj.setups[0].fixtures[def_idx].kind,
        FixtureKind::RotaryModule(rot) if rot.chuck_kind == RotaryChuckKind::FourJaw
    );

    // Apply requested rotary module fixture onto the active world project.
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let f_idx = world.driver.add_rotary_module_fixture(
        &mut project,
        0,
        cad_doc,
        model_ref,
        req.preset,
        Some(req.chuck_kind),
        Some(req.jaw_orientation),
        req.include_tailstock,
    )?;

    let (applied_chuck_kind, applied_jaw_orientation, has_tailstock) =
        match &project.setups[0].fixtures[f_idx].kind {
            FixtureKind::RotaryModule(rot) => {
                (rot.chuck_kind, rot.jaw_orientation, rot.include_tailstock)
            }
            _ => {
                world.project = Some(project);
                return Err(StepError::Assertion(
                    "expected FixtureKind::RotaryModule after add_rotary_module_fixture"
                        .to_string(),
                ));
            }
        };
    let (resolved_triangle_count, resolved_span_u_mm) =
        inspect_rotary_fixture_geometry(&project.setups[0], cad_doc, project.display_units)?;
    world.mark_driver_exercised();

    world.project = Some(project);
    world
        .orientation_workholding
        .rotary_default_chuck_is_four_jaw = default_chuck_is_four_jaw;
    world.orientation_workholding.rotary_applied_chuck_kind = Some(applied_chuck_kind);
    world.orientation_workholding.rotary_applied_jaw_orientation = Some(applied_jaw_orientation);
    world.orientation_workholding.rotary_has_tailstock = has_tailstock;
    world.orientation_workholding.rotary_resolved_triangle_count = resolved_triangle_count;
    world.orientation_workholding.rotary_resolved_span_u_mm = resolved_span_u_mm;
    Ok(())
}

pub(crate) fn try_sim_encroaching_rotary_pass(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    if world.orientation_workholding.pending_rotary_encroach {
        world.orientation_workholding.pending_rotary_encroach = false;
        return Some(when_simulate_encroaching_rotary_cutter_pass(world));
    }
    None
}

fn when_simulate_encroaching_rotary_cutter_pass(world: &mut BddWorld) -> Result<(), StepError> {
    let req = world
        .orientation_workholding
        .rotary_req
        .clone()
        .ok_or_else(|| StepError::MissingState("rotary_req".to_string()))?;
    let (mut enc_proj, cad_doc, stl_bytes) = build_rotary_fixture_project(&req, true)?;
    let model_ref = Some(("shaft.stl", stl_bytes.as_slice()));

    let _ = world.driver.add_rotary_module_fixture(
        &mut enc_proj,
        0,
        &cad_doc,
        model_ref,
        req.preset,
        Some(req.chuck_kind),
        Some(req.jaw_orientation),
        req.include_tailstock,
    )?;
    let mut enc_cache = ToolpathCache::new(32);
    let enc_gen = world.driver.generate_project(DriverGenerateRequest {
        project: &mut enc_proj,
        cad_doc: &cad_doc,
        cad_revision: 1,
        cache: &mut enc_cache,
        model_bytes: model_ref,
        extra_model_files: None,
        setup_filter: None,
        op_filter: None,
    })?;
    if !enc_gen.is_ok() {
        return Err(StepError::Execution(format!(
            "encroaching rotary op generation failed: {:?}",
            enc_gen.errors
        )));
    }
    let enc_sim = world.driver.simulate_setup(DriverSimSetupRequest::new(
        &enc_proj,
        0,
        &cad_doc,
        1,
        &enc_cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    ))?;
    world.mark_driver_exercised();

    world.orientation_workholding.rotary_encroaching_collisions =
        Some(enc_sim.diagnostic_counts().fixture_collision);
    Ok(())
}

pub(crate) fn verify_rotary_fixture_geometry(
    req: &RotaryFixtureRequest,
    out: &RotaryFixtureOutcome,
) -> Result<(), StepError> {
    if !out.default_chuck_is_four_jaw {
        return Err(StepError::Assertion(
            "Carvera Air and Makera Z1 rotary presets must default to 4-jaw chuck".to_string(),
        ));
    }
    if out.applied_chuck_kind != req.chuck_kind {
        return Err(StepError::Assertion(format!(
            "applied chuck kind {:?} != requested {:?}",
            out.applied_chuck_kind, req.chuck_kind
        )));
    }
    if out.applied_jaw_orientation != req.jaw_orientation {
        return Err(StepError::Assertion(format!(
            "applied jaw orientation {:?} != requested {:?}",
            out.applied_jaw_orientation, req.jaw_orientation
        )));
    }
    if out.has_tailstock != req.include_tailstock {
        return Err(StepError::Assertion(format!(
            "tailstock flag {} != requested {}",
            out.has_tailstock, req.include_tailstock
        )));
    }
    if out.resolved_triangle_count < 24 {
        return Err(StepError::Assertion(format!(
            "expected substantial rotary module mesh triangles, got {}",
            out.resolved_triangle_count
        )));
    }
    if out.resolved_span_u_mm <= req.stock_length_mm + 40.0 {
        return Err(StepError::Assertion(format!(
            "rotary module assembly U span ({:.2} mm) must extend past both chuck and tailstock ends of {:.2} mm stock",
            out.resolved_span_u_mm, req.stock_length_mm
        )));
    }
    Ok(())
}

pub(crate) fn verify_rotary_fixture_collisions(
    out: &RotaryFixtureOutcome,
) -> Result<(), StepError> {
    if out.encroaching_fixture_collisions == 0 {
        return Err(StepError::Assertion(
            "expected encroaching pass into rotary chuck/headstock to trigger >= 1 FixtureCollision"
                .to_string(),
        ));
    }
    if out.safe_fixture_collisions != 0 {
        return Err(StepError::Assertion(format!(
            "expected safe-clearance rotary pass to have 0 FixtureCollisions, got {}",
            out.safe_fixture_collisions
        )));
    }
    Ok(())
}

fn rotary_outcome_from_world(world: &BddWorld) -> Result<RotaryFixtureOutcome, StepError> {
    let st = &world.orientation_workholding;
    let safe_fixture_collisions = world
        .driver_sim_results
        .first()
        .map(|s| s.diagnostic_counts().fixture_collision)
        .ok_or_else(|| StepError::MissingState("safe rotary sim result".to_string()))?;
    Ok(RotaryFixtureOutcome {
        default_chuck_is_four_jaw: st.rotary_default_chuck_is_four_jaw,
        applied_chuck_kind: st
            .rotary_applied_chuck_kind
            .ok_or_else(|| StepError::MissingState("rotary_applied_chuck_kind".to_string()))?,
        applied_jaw_orientation: st
            .rotary_applied_jaw_orientation
            .ok_or_else(|| StepError::MissingState("rotary_applied_jaw_orientation".to_string()))?,
        has_tailstock: st.rotary_has_tailstock,
        resolved_triangle_count: st.rotary_resolved_triangle_count,
        resolved_span_u_mm: st.rotary_resolved_span_u_mm,
        encroaching_fixture_collisions: st
            .rotary_encroaching_collisions
            .ok_or_else(|| StepError::MissingState("rotary_encroaching_collisions".to_string()))?,
        safe_fixture_collisions,
    })
}

pub(crate) fn try_verify_safe_rotary_zero_collisions(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    if world.orientation_workholding.rotary_req.is_some() {
        return Some(then_safe_rotary_sim_zero_fixture_collisions(world));
    }
    if world.orientation_workholding.smw_req.is_some() {
        return Some(then_all_setups_sim_zero_fixture_and_rapid_crashes(world));
    }
    None
}

pub(crate) fn try_verify_encroaching_rotary_collision(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    if world
        .orientation_workholding
        .rotary_encroaching_collisions
        .is_some()
    {
        return Some(then_encroaching_rotary_sim_catches_fixture_collision(world));
    }
    None
}

fn then_rotary_fixture_resolves_geometry_and_jaws(world: &mut BddWorld) -> Result<(), StepError> {
    let req = world
        .orientation_workholding
        .rotary_req
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_req".to_string()))?;
    let out = rotary_outcome_from_world(world)?;
    verify_rotary_fixture_geometry(req, &out)
}

fn then_safe_rotary_sim_zero_fixture_collisions(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("safe rotary sim result".to_string()))?;
    let count = sim.diagnostic_counts().fixture_collision;
    if count != 0 {
        return Err(StepError::Assertion(format!(
            "expected safe-clearance rotary pass to have 0 FixtureCollisions, got {count}"
        )));
    }
    Ok(())
}

fn then_encroaching_rotary_sim_catches_fixture_collision(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let out = rotary_outcome_from_world(world)?;
    verify_rotary_fixture_collisions(&out)
}

// ── SMW 20mm Staggered + Makera Z1 Alias + Opposing Clamps ───────────────────────────────────────

fn given_part_for_metric_plate_flip(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("smw_flip_part_x_mm", 56.0, 72.0, 4.0);
    let ly = world.rng.f64_step("smw_flip_part_y_mm", 36.0, 48.0, 4.0);
    let lz = world.rng.f64_step("smw_flip_part_z_mm", 10.0, 14.0, 2.0);
    let flip_axis = *world
        .rng
        .pick("smw_flip_axis", &[FlipAxis::XAxis, FlipAxis::YAxis])
        .ok_or_else(|| StepError::Execution("pick flip axis".to_string()))?;

    let (project, cad_doc, step_text, cfg) = build_smw_plate_flip_project([lx, ly, lz], flip_axis)?;
    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.set_primary_model_bytes("part.step", step_text.into_bytes());
    world.active_setup_idx = 0;
    world.orientation_workholding.smw_req = Some(SmwAliasClampsRequest {
        part_size_xyz_mm: [lx, ly, lz],
        flip_axis,
    });
    world.orientation_workholding.smw_flip_cfg = Some(cfg);
    Ok(())
}

pub(crate) fn when_add_default_metric_fixture_plate(world: &mut BddWorld) -> Result<(), StepError> {
    let mut plate_proj = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let plate_summary = world.driver.add_fixture_plate_with_hardware(
        &mut plate_proj,
        0,
        cad_doc,
        model_ref,
        &DriverFixturePlateRequest {
            preset: FixturePlatePreset::SmwMetric20mm,
            pins: Vec::new(),
            clamps: Vec::new(),
            snap_to_nearest_valid: true,
            invalid_pin_grid: None,
            invalid_clamp_grid: None,
        },
    )?;
    world.mark_driver_exercised();

    let smw_default_pattern = match &plate_proj.setups[0].fixtures[plate_summary.fixture_idx].kind {
        FixtureKind::FixturePlate { hole_pattern, .. } => *hole_pattern,
        _ => {
            return Err(StepError::Assertion(
                "expected FixtureKind::FixturePlate after add_fixture_plate_with_hardware"
                    .to_string(),
            ));
        }
    };
    world.orientation_workholding.smw_default_pattern = Some(smw_default_pattern);
    Ok(())
}

fn when_resolve_makera_z1_machine_alias(world: &mut BddWorld) -> Result<(), StepError> {
    let resolved = world.driver.resolve_machine_profile("makera-z1")?;
    world.mark_driver_exercised();
    world.orientation_workholding.smw_alias_resolved_id = Some(resolved.id);
    world.orientation_workholding.smw_alias_resolved_name = Some(resolved.name);
    Ok(())
}

pub(crate) fn when_run_modular_plate_flip_wizard_two_clamps(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let cfg = world
        .orientation_workholding
        .smw_flip_cfg
        .clone()
        .ok_or_else(|| StepError::MissingState("smw_flip_cfg".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let flip_out =
        world
            .driver
            .run_fixture_plate_flip_wizard(&mut project, 0, cad_doc, model_ref, &cfg)?;
    world.mark_driver_exercised();

    let (clamp_count, clamp_inward_dot) =
        inspect_plate_opposing_clamps(&project.setups[flip_out.setup1_idx])?;
    world.project = Some(project);
    world.orientation_workholding.smw_clamp_count = Some(clamp_count);
    world.orientation_workholding.smw_clamp_inward_dot = Some(clamp_inward_dot);
    Ok(())
}

pub(crate) fn verify_smw_default_and_alias(out: &SmwAliasClampsOutcome) -> Result<(), StepError> {
    if out.smw_default_pattern != FixtureGridPattern::StaggeredCombined {
        return Err(StepError::Assertion(format!(
            "SMW 20mm default hole pattern must be StaggeredCombined, got {:?}",
            out.smw_default_pattern
        )));
    }
    if out.alias_resolved_id != "carvera-z1" {
        return Err(StepError::Assertion(format!(
            "alias 'makera-z1' must resolve to canonical ID 'carvera-z1', got '{}'",
            out.alias_resolved_id
        )));
    }
    if out.alias_resolved_name != "Makera Z1" {
        return Err(StepError::Assertion(format!(
            "canonical 'carvera-z1' display name must be 'Makera Z1', got '{}'",
            out.alias_resolved_name
        )));
    }
    Ok(())
}

pub(crate) fn verify_opposing_clamps_and_clean_sim(
    out: &SmwAliasClampsOutcome,
) -> Result<(), StepError> {
    if out.clamp_count != 2 {
        return Err(StepError::Assertion(format!(
            "expected exactly 2 balanced clamps, got {}",
            out.clamp_count
        )));
    }
    if out.clamp_inward_dot >= -0.5 {
        return Err(StepError::Assertion(format!(
            "2 clamps must oppose each other (inward unit dot < -0.5), got {:.3}",
            out.clamp_inward_dot
        )));
    }
    if out.sim_fixture_collisions != 0 || out.sim_rapid_crashes != 0 {
        return Err(StepError::Assertion(format!(
            "expected 0 fixture collisions and 0 rapid crashes, got fixtures={} rapids={}",
            out.sim_fixture_collisions, out.sim_rapid_crashes
        )));
    }
    Ok(())
}

fn smw_outcome_from_world(world: &BddWorld) -> Result<SmwAliasClampsOutcome, StepError> {
    let st = &world.orientation_workholding;
    let sim_counts: SimDiagnosticCounts = world
        .driver_sim_results
        .iter()
        .map(DriverSimResult::diagnostic_counts)
        .sum();
    Ok(SmwAliasClampsOutcome {
        smw_default_pattern: st
            .smw_default_pattern
            .ok_or_else(|| StepError::MissingState("smw_default_pattern".to_string()))?,
        alias_resolved_id: st
            .smw_alias_resolved_id
            .clone()
            .ok_or_else(|| StepError::MissingState("smw_alias_resolved_id".to_string()))?,
        alias_resolved_name: st
            .smw_alias_resolved_name
            .clone()
            .ok_or_else(|| StepError::MissingState("smw_alias_resolved_name".to_string()))?,
        clamp_count: st
            .smw_clamp_count
            .ok_or_else(|| StepError::MissingState("smw_clamp_count".to_string()))?,
        clamp_inward_dot: st
            .smw_clamp_inward_dot
            .ok_or_else(|| StepError::MissingState("smw_clamp_inward_dot".to_string()))?,
        sim_fixture_collisions: sim_counts.fixture_collision,
        sim_rapid_crashes: sim_counts.rapid_into_stock,
    })
}

fn then_smw_defaults_to_staggered_combined(world: &mut BddWorld) -> Result<(), StepError> {
    let pattern = world
        .orientation_workholding
        .smw_default_pattern
        .ok_or_else(|| StepError::MissingState("smw_default_pattern".to_string()))?;
    if pattern != FixtureGridPattern::StaggeredCombined {
        return Err(StepError::Assertion(format!(
            "SMW 20mm default hole pattern must be StaggeredCombined, got {pattern:?}"
        )));
    }
    Ok(())
}

fn then_makera_z1_alias_resolves_cleanly(world: &mut BddWorld) -> Result<(), StepError> {
    let out = smw_outcome_from_world(world)?;
    verify_smw_default_and_alias(&out)
}

fn then_two_clamps_positioned_on_opposing_sides(world: &mut BddWorld) -> Result<(), StepError> {
    let clamp_count = world
        .orientation_workholding
        .smw_clamp_count
        .ok_or_else(|| StepError::MissingState("smw_clamp_count".to_string()))?;
    let clamp_inward_dot = world
        .orientation_workholding
        .smw_clamp_inward_dot
        .ok_or_else(|| StepError::MissingState("smw_clamp_inward_dot".to_string()))?;
    if clamp_count != 2 {
        return Err(StepError::Assertion(format!(
            "expected exactly 2 balanced clamps, got {clamp_count}"
        )));
    }
    if clamp_inward_dot >= -0.5 {
        return Err(StepError::Assertion(format!(
            "2 clamps must oppose each other (inward unit dot < -0.5), got {clamp_inward_dot:.3}"
        )));
    }
    Ok(())
}

fn then_all_setups_sim_zero_fixture_and_rapid_crashes(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    if world.driver_sim_results.is_empty() {
        return Err(StepError::MissingState("driver_sim_results".to_string()));
    }
    let out = smw_outcome_from_world(world)?;
    verify_opposing_clamps_and_clean_sim(&out)
}

// ── Per-Setup Model Pose + Carryover + Undo ──────────────────────────────────────────────────────

fn given_two_setup_shared_model_carryover(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("setup_pose_part_x_mm", 44.0, 56.0, 4.0);
    let ly = world.rng.f64_step("setup_pose_part_y_mm", 26.0, 34.0, 4.0);
    let lz = world.rng.f64_step("setup_pose_part_z_mm", 10.0, 14.0, 2.0);
    let setup1_angle_deg = *world
        .rng
        .pick("setup_pose_s1_angle_deg", &[90.0_f64, -90.0])
        .ok_or_else(|| StepError::Execution("pick setup 1 angle".to_string()))?;
    let s1_tx = world.rng.f64_step("setup_pose_s1_tx_mm", -10.0, 10.0, 5.0);
    let s1_ty = world.rng.f64_step("setup_pose_s1_ty_mm", -8.0, 8.0, 4.0);
    let s2_tx = world.rng.f64_step("setup_pose_s2_tx_mm", -6.0, 6.0, 3.0);

    let req = PerSetupModelPoseRequest {
        part_size_xyz_mm: [lx, ly, lz],
        setup1_axis: [0.0, 0.0, 1.0],
        setup1_angle_deg,
        setup1_translate_mm: [s1_tx, s1_ty, 0.0],
        setup2_euler_deg: [180.0, 0.0, 0.0],
        setup2_translate_mm: [s2_tx, 0.0, 0.0],
    };
    let (project, cad_doc, step_text) = build_two_setup_model_pose_project(&req)?;

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.set_primary_model_bytes("part.step", step_text.into_bytes());
    world.active_setup_idx = 0;
    world.orientation_workholding.model_pose_req = Some(req);
    world.cam_2d.expected_undo_check = Some(then_undo_restores_setup2_pose);
    Ok(())
}

fn when_orient_part_in_setup_pose(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let setup = args.usize("setup")?;
    let rotation: PoseRotationMode = args.param("rotation")?;
    match (setup, rotation) {
        (1, PoseRotationMode::AxisAngle) => when_orient_part_in_setup1_axis_angle(world),
        (2, PoseRotationMode::EulerAngles) => when_orient_part_in_setup2_euler(world),
        other => Err(StepError::InvalidParameter(format!(
            "unsupported (setup, rotation) combination: {other:?}"
        ))),
    }
}

fn when_orient_part_in_setup1_axis_angle(world: &mut BddWorld) -> Result<(), StepError> {
    let req = world
        .orientation_workholding
        .model_pose_req
        .clone()
        .ok_or_else(|| StepError::MissingState("model_pose_req".to_string()))?;
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    world.driver.set_setup_model_pose(
        &mut project,
        0,
        cad_doc,
        model_ref,
        &DriverModelPoseSpec::AxisAngle {
            axis: req.setup1_axis,
            angle_deg: req.setup1_angle_deg,
            translate_mm: req.setup1_translate_mm,
        },
    )?;
    world.mark_driver_exercised();

    let s1_pose = project.setups[0].model_transform;
    world.project = Some(project);
    world.orientation_workholding.setup1_pose_before_s2 = Some(s1_pose);
    Ok(())
}

fn when_orient_part_in_setup2_euler(world: &mut BddWorld) -> Result<(), StepError> {
    let req = world
        .orientation_workholding
        .model_pose_req
        .clone()
        .ok_or_else(|| StepError::MissingState("model_pose_req".to_string()))?;
    let s1_pose_before = world
        .orientation_workholding
        .setup1_pose_before_s2
        .ok_or_else(|| StepError::MissingState("setup1_pose_before_s2".to_string()))?;
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    world.driver.set_setup_model_pose(
        &mut project,
        1,
        cad_doc,
        model_ref,
        &DriverModelPoseSpec::Euler {
            euler_deg: req.setup2_euler_deg,
            translate_mm: req.setup2_translate_mm,
        },
    )?;
    let s1_pose_applied = project.setups[0].model_transform;
    let s2_pose_applied = project.setups[1].model_transform;

    // Resolve independent model bounds on both setups right after applying both poses.
    let rs1 = world
        .driver
        .resolve_setup(&project, 0, cad_doc, model_ref)?;
    let rs2 = world
        .driver
        .resolve_setup(&project, 1, cad_doc, model_ref)?;
    world.mark_driver_exercised();

    let s1_sz = rs1.model_aabb_wcs.size();
    let s2_sz = rs2.model_aabb_wcs.size();

    world.project = Some(project);
    world.orientation_workholding.setup1_pose_applied = Some(s1_pose_applied);
    world.orientation_workholding.setup2_pose_applied = Some(s2_pose_applied);
    world
        .orientation_workholding
        .setup1_pose_unchanged_after_s2_edit = s1_pose_applied == s1_pose_before;
    world.orientation_workholding.setup1_model_aabb_size = Some([s1_sz.x, s1_sz.y, s1_sz.z]);
    world.orientation_workholding.setup2_model_aabb_size = Some([s2_sz.x, s2_sz.y, s2_sz.z]);
    Ok(())
}

pub(crate) fn try_undo_setup2_pose(world: &mut BddWorld) -> Option<Result<(), StepError>> {
    if world.orientation_workholding.model_pose_req.is_some() {
        return Some(when_invoke_undo_setup2_model_pose(world));
    }
    None
}

fn when_invoke_undo_setup2_model_pose(world: &mut BddWorld) -> Result<(), StepError> {
    let s1_pose_applied = world
        .orientation_workholding
        .setup1_pose_applied
        .ok_or_else(|| StepError::MissingState("setup1_pose_applied".to_string()))?;
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let undone = world
        .driver
        .revert_setup_model_pose(&mut project, 1, cad_doc, model_ref)?;
    world.mark_driver_exercised();

    let restored = undone
        && project.setups[1].model_transform.is_identity()
        && project.setups[0].model_transform == s1_pose_applied;
    world.project = Some(project);
    world.orientation_workholding.pose_restored_after_undo = Some(restored);
    Ok(())
}

pub(crate) fn verify_per_setup_model_pose_outcome(
    req: &PerSetupModelPoseRequest,
    out: &PerSetupModelPoseOutcome,
) -> Result<(), StepError> {
    let [lx, ly, lz] = req.part_size_xyz_mm;
    if !out.setup1_pose_unchanged_after_setup2_edit {
        return Err(StepError::Assertion(
            "editing Setup 2 model pose must not mutate Setup 1 model pose".to_string(),
        ));
    }
    if out.setup1_pose_applied.is_identity() || out.setup2_pose_applied.is_identity() {
        return Err(StepError::Assertion(
            "expected non-identity independent model poses on Setup 1 and Setup 2".to_string(),
        ));
    }
    if (out.setup1_model_aabb_size[0] - ly).abs() > 0.2
        || (out.setup1_model_aabb_size[1] - lx).abs() > 0.2
        || (out.setup1_model_aabb_size[2] - lz).abs() > 0.2
    {
        return Err(StepError::Assertion(format!(
            "Setup 1 bounds {:?} do not match ±90 deg Z-rotated part ({ly} x {lx} x {lz})",
            out.setup1_model_aabb_size
        )));
    }
    if (out.setup2_model_aabb_size[0] - lx).abs() > 0.2
        || (out.setup2_model_aabb_size[1] - ly).abs() > 0.2
        || (out.setup2_model_aabb_size[2] - lz).abs() > 0.2
    {
        return Err(StepError::Assertion(format!(
            "Setup 2 bounds {:?} do not match 180 deg X-flipped part ({lx} x {ly} x {lz})",
            out.setup2_model_aabb_size
        )));
    }
    if out.carryover_from_setup1.is_none() {
        return Err(StepError::Assertion(
            "expected Setup 2 simulation to carry over remaining stock from Setup 1".to_string(),
        ));
    }
    if out.setup1_removed_volume_mm3 <= 1.0 {
        return Err(StepError::Assertion(format!(
            "expected Setup 1 facing to remove material, got {:.2} mm^3",
            out.setup1_removed_volume_mm3
        )));
    }
    if out.setup2_starting_volume_mm3 >= out.setup2_initial_volume_mm3 - 0.5 {
        return Err(StepError::Assertion(format!(
            "expected Setup 2 starting stock ({:.2}) < uncut initial stock ({:.2})",
            out.setup2_starting_volume_mm3, out.setup2_initial_volume_mm3
        )));
    }
    if out.total_critical_errors != 0 {
        return Err(StepError::Assertion(format!(
            "expected 0 critical simulation errors across posed Setup 1 & 2, got {}",
            out.total_critical_errors
        )));
    }
    if !out.pose_restored_after_undo {
        return Err(StepError::Assertion(
            "Undo/revert must restore Setup 2 prior pose without disturbing Setup 1".to_string(),
        ));
    }
    Ok(())
}

fn per_setup_model_pose_outcome_from_world(
    world: &BddWorld,
) -> Result<PerSetupModelPoseOutcome, StepError> {
    let st = &world.orientation_workholding;
    if world.driver_sim_results.len() < 2 {
        return Err(StepError::Assertion(
            "expected 2 setup simulation results".to_string(),
        ));
    }
    let sim1 = &world.driver_sim_results[0];
    let sim2 = &world.driver_sim_results[1];
    Ok(PerSetupModelPoseOutcome {
        setup1_model_aabb_size: st
            .setup1_model_aabb_size
            .ok_or_else(|| StepError::MissingState("setup1_model_aabb_size".to_string()))?,
        setup2_model_aabb_size: st
            .setup2_model_aabb_size
            .ok_or_else(|| StepError::MissingState("setup2_model_aabb_size".to_string()))?,
        setup1_pose_unchanged_after_setup2_edit: st.setup1_pose_unchanged_after_s2_edit,
        setup1_pose_applied: st
            .setup1_pose_applied
            .ok_or_else(|| StepError::MissingState("setup1_pose_applied".to_string()))?,
        setup2_pose_applied: st
            .setup2_pose_applied
            .ok_or_else(|| StepError::MissingState("setup2_pose_applied".to_string()))?,
        carryover_from_setup1: sim2.carried_over_from_setup.clone(),
        setup1_removed_volume_mm3: sim1.removed_volume_mm3,
        setup2_starting_volume_mm3: sim2.starting_stock_volume_mm3,
        setup2_initial_volume_mm3: sim2.initial_stock_volume_mm3,
        total_critical_errors: sim1.critical_error_count + sim2.critical_error_count,
        pose_restored_after_undo: st
            .pose_restored_after_undo
            .ok_or_else(|| StepError::MissingState("pose_restored_after_undo".to_string()))?,
    })
}

fn then_two_setups_resolve_independent_bounds(world: &mut BddWorld) -> Result<(), StepError> {
    let req = world
        .orientation_workholding
        .model_pose_req
        .as_ref()
        .ok_or_else(|| StepError::MissingState("model_pose_req".to_string()))?;
    let st = &world.orientation_workholding;
    let [lx, ly, lz] = req.part_size_xyz_mm;
    let s1_pose = st
        .setup1_pose_applied
        .ok_or_else(|| StepError::MissingState("setup1_pose_applied".to_string()))?;
    let s2_pose = st
        .setup2_pose_applied
        .ok_or_else(|| StepError::MissingState("setup2_pose_applied".to_string()))?;
    let s1_bounds = st
        .setup1_model_aabb_size
        .ok_or_else(|| StepError::MissingState("setup1_model_aabb_size".to_string()))?;
    let s2_bounds = st
        .setup2_model_aabb_size
        .ok_or_else(|| StepError::MissingState("setup2_model_aabb_size".to_string()))?;

    if !st.setup1_pose_unchanged_after_s2_edit {
        return Err(StepError::Assertion(
            "editing Setup 2 model pose must not mutate Setup 1 model pose".to_string(),
        ));
    }
    if s1_pose.is_identity() || s2_pose.is_identity() {
        return Err(StepError::Assertion(
            "expected non-identity independent model poses on Setup 1 and Setup 2".to_string(),
        ));
    }
    if (s1_bounds[0] - ly).abs() > 0.2
        || (s1_bounds[1] - lx).abs() > 0.2
        || (s1_bounds[2] - lz).abs() > 0.2
    {
        return Err(StepError::Assertion(format!(
            "Setup 1 bounds {s1_bounds:?} do not match ±90 deg Z-rotated part ({ly} x {lx} x {lz})"
        )));
    }
    if (s2_bounds[0] - lx).abs() > 0.2
        || (s2_bounds[1] - ly).abs() > 0.2
        || (s2_bounds[2] - lz).abs() > 0.2
    {
        return Err(StepError::Assertion(format!(
            "Setup 2 bounds {s2_bounds:?} do not match 180 deg X-flipped part ({lx} x {ly} x {lz})"
        )));
    }
    Ok(())
}

fn then_two_setup_carryover_reduces_stock_cleanly(world: &mut BddWorld) -> Result<(), StepError> {
    let req = world
        .orientation_workholding
        .model_pose_req
        .as_ref()
        .ok_or_else(|| StepError::MissingState("model_pose_req".to_string()))?;
    let out = per_setup_model_pose_outcome_from_world(world)?;
    verify_per_setup_model_pose_outcome(req, &out)
}

fn then_undo_restores_setup2_pose(world: &mut BddWorld) -> Result<(), StepError> {
    let restored = world
        .orientation_workholding
        .pose_restored_after_undo
        .ok_or_else(|| StepError::MissingState("pose_restored_after_undo".to_string()))?;
    if !restored {
        return Err(StepError::Assertion(
            "Undo/revert must restore Setup 2 prior pose without disturbing Setup 1".to_string(),
        ));
    }
    Ok(())
}

// ── Arbitrary Oriented/Tilted Stock + Volumetric Promotion + Round-Trip ──────────────────────────

fn given_setup_ready_for_oriented_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world
        .rng
        .f64_step("oriented_stock_part_x_mm", 34.0, 42.0, 4.0);
    let ly = world
        .rng
        .f64_step("oriented_stock_part_y_mm", 24.0, 32.0, 4.0);
    let lz = world
        .rng
        .f64_step("oriented_stock_part_z_mm", 10.0, 14.0, 2.0);
    let tilt_rx_deg = world.rng.f64_step("oriented_stock_rx_deg", 5.0, 11.0, 2.0);
    let tilt_ry_deg = world.rng.f64_step("oriented_stock_ry_deg", -4.0, 4.0, 2.0);
    let yaw_rz_deg = world.rng.f64_step("oriented_stock_rz_deg", 10.0, 25.0, 5.0);
    let tx = world.rng.f64_step("oriented_stock_tx_mm", -2.0, 2.0, 1.0);
    let ty = world.rng.f64_step("oriented_stock_ty_mm", -2.0, 2.0, 1.0);
    let tz = world.rng.f64_step("oriented_stock_tz_mm", 0.5, 2.0, 0.5);

    let req = OrientedStockRequest {
        part_size_xyz_mm: [lx, ly, lz],
        tilt_rx_deg,
        tilt_ry_deg,
        yaw_rz_deg,
        translate_mm: [tx, ty, tz],
        stock_margin_xy_mm: 12.0,
        stock_margin_top_mm: 6.0,
        stock_margin_bottom_mm: 6.0,
    };
    let (project, cad_doc, step_text, stock_xf) = build_oriented_stock_project(&req)?;

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.set_primary_model_bytes("part.step", step_text.into_bytes());
    world.active_setup_idx = 0;
    world.orientation_workholding.oriented_stock_req = Some(req);
    world.orientation_workholding.oriented_stock_target_xf = Some(stock_xf);
    world.cam_2d.expected_reload_check = Some(then_reloaded_project_preserves_raw_stock_pose);
    Ok(())
}

fn when_rotate_and_translate_raw_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let stock_xf = world
        .orientation_workholding
        .oriented_stock_target_xf
        .ok_or_else(|| StepError::MissingState("oriented_stock_target_xf".to_string()))?;
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    world
        .driver
        .set_setup_stock_transform(&mut project, 0, cad_doc, model_ref, stock_xf)?;
    world.mark_driver_exercised();

    let requires_volumetric_sim = project.setups[0].requires_volumetric_sim(&project.tools);
    world.project = Some(project);
    world
        .orientation_workholding
        .oriented_requires_volumetric_sim = Some(requires_volumetric_sim);
    Ok(())
}

pub(crate) fn verify_oriented_stock_outcome(
    req: &OrientedStockRequest,
    out: &OrientedStockOutcome,
) -> Result<(), StepError> {
    if !out.requires_volumetric_sim {
        return Err(StepError::Assertion(
            "tilted stock must mark Setup::requires_volumetric_sim() == true".to_string(),
        ));
    }
    if out.sim_stock_kind != "tri_dexel" {
        return Err(StepError::Assertion(format!(
            "tilted stock must auto-promote simulation to volumetric 'tri_dexel', got '{}'",
            out.sim_stock_kind
        )));
    }
    if !out.facing_and_roughing_generated {
        return Err(StepError::Assertion(
            "expected Facing and 3D Adaptive roughing operations to generate cleanly".to_string(),
        ));
    }
    if out.removed_volume_mm3 <= 1.0 {
        return Err(StepError::Assertion(format!(
            "expected positive stock removal on oriented blank, got {:.2} mm^3",
            out.removed_volume_mm3
        )));
    }
    if out.critical_error_count != 0 {
        return Err(StepError::Assertion(format!(
            "expected 0 rapid crashes / gouges on oriented blank, got {} critical errors",
            out.critical_error_count
        )));
    }
    let expected_rot = [req.tilt_rx_deg, req.tilt_ry_deg, req.yaw_rz_deg];
    for i in 0..3 {
        if (out.reloaded_stock_transform.rotate_deg[i] - expected_rot[i]).abs() > 1e-4 {
            return Err(StepError::Assertion(format!(
                "reloaded stock_transform.rotate_deg[{i}] = {} != {}",
                out.reloaded_stock_transform.rotate_deg[i], expected_rot[i]
            )));
        }
        if (out.reloaded_stock_transform.translate_mm[i] - req.translate_mm[i]).abs() > 1e-4 {
            return Err(StepError::Assertion(format!(
                "reloaded stock_transform.translate_mm[{i}] = {} != {}",
                out.reloaded_stock_transform.translate_mm[i], req.translate_mm[i]
            )));
        }
    }
    Ok(())
}

fn oriented_stock_outcome_from_world(world: &BddWorld) -> Result<OrientedStockOutcome, StepError> {
    let requires_volumetric_sim = world
        .orientation_workholding
        .oriented_requires_volumetric_sim
        .ok_or_else(|| StepError::MissingState("oriented_requires_volumetric_sim".to_string()))?;
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("oriented stock sim result".to_string()))?;
    let reloaded = world
        .project_state
        .reloaded_project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reloaded_project".to_string()))?;
    let face_tp = cached_toolpath(world, 0, 0, "oriented facing")?;
    let rough_tp = cached_toolpath(world, 0, 1, "oriented 3D roughing")?;
    let facing_and_roughing_generated = !face_tp.events.is_empty() && !rough_tp.events.is_empty();

    Ok(OrientedStockOutcome {
        requires_volumetric_sim,
        sim_stock_kind: sim.stock_kind.clone(),
        facing_and_roughing_generated,
        removed_volume_mm3: sim.removed_volume_mm3,
        critical_error_count: sim.critical_error_count,
        reloaded_stock_transform: reloaded.setups[0].stock_transform,
    })
}

fn then_tilted_stock_selects_volumetric_sim(world: &mut BddWorld) -> Result<(), StepError> {
    let requires = world
        .orientation_workholding
        .oriented_requires_volumetric_sim
        .ok_or_else(|| StepError::MissingState("oriented_requires_volumetric_sim".to_string()))?;
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("oriented stock sim result".to_string()))?;
    if !requires {
        return Err(StepError::Assertion(
            "tilted stock must mark Setup::requires_volumetric_sim() == true".to_string(),
        ));
    }
    if sim.stock_kind != "tri_dexel" {
        return Err(StepError::Assertion(format!(
            "tilted stock must auto-promote simulation to volumetric 'tri_dexel', got '{}'",
            sim.stock_kind
        )));
    }
    Ok(())
}

fn then_facing_and_roughing_clear_oriented_blank(world: &mut BddWorld) -> Result<(), StepError> {
    let face_tp = cached_toolpath(world, 0, 0, "oriented facing")?;
    let rough_tp = cached_toolpath(world, 0, 1, "oriented 3D roughing")?;
    if face_tp.events.is_empty() || rough_tp.events.is_empty() {
        return Err(StepError::Assertion(
            "expected Facing and 3D Adaptive roughing operations to generate cleanly".to_string(),
        ));
    }
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("oriented stock sim result".to_string()))?;
    if sim.removed_volume_mm3 <= 1.0 {
        return Err(StepError::Assertion(format!(
            "expected positive stock removal on oriented blank, got {:.2} mm^3",
            sim.removed_volume_mm3
        )));
    }
    if sim.critical_error_count != 0 {
        return Err(StepError::Assertion(format!(
            "expected 0 rapid crashes / gouges on oriented blank, got {} critical errors",
            sim.critical_error_count
        )));
    }
    Ok(())
}

fn then_reloaded_project_preserves_raw_stock_pose(world: &mut BddWorld) -> Result<(), StepError> {
    let req = world
        .orientation_workholding
        .oriented_stock_req
        .as_ref()
        .ok_or_else(|| StepError::MissingState("oriented_stock_req".to_string()))?;
    let out = oriented_stock_outcome_from_world(world)?;
    verify_oriented_stock_outcome(req, &out)
}

#[cfg(test)]
mod tests {
    use chip_cam::{SetupModelTransform, StockTransform};

    use super::*;

    #[test]
    fn negative_assertions_reject_broken_orientation_workholding_outcomes() {
        // 1. Rotary fixture verifier rejects missed encroaching collision
        let rot_bad = RotaryFixtureOutcome {
            default_chuck_is_four_jaw: true,
            applied_chuck_kind: RotaryChuckKind::FourJaw,
            applied_jaw_orientation: RotaryJawOrientation::Reverse,
            has_tailstock: true,
            resolved_triangle_count: 100,
            resolved_span_u_mm: 180.0,
            encroaching_fixture_collisions: 0,
            safe_fixture_collisions: 0,
        };
        assert!(verify_rotary_fixture_collisions(&rot_bad).is_err());

        // 2. Opposing clamps verifier rejects same-side clamps (dot > -0.5)
        let smw_bad = SmwAliasClampsOutcome {
            smw_default_pattern: FixtureGridPattern::StaggeredCombined,
            alias_resolved_id: "carvera-z1".to_string(),
            alias_resolved_name: "Makera Z1".to_string(),
            clamp_count: 2,
            clamp_inward_dot: 0.95,
            sim_fixture_collisions: 0,
            sim_rapid_crashes: 0,
        };
        assert!(verify_opposing_clamps_and_clean_sim(&smw_bad).is_err());

        // 3. Per-setup model pose verifier rejects Setup 1 mutation
        let pose_req = PerSetupModelPoseRequest {
            part_size_xyz_mm: [50.0, 30.0, 12.0],
            setup1_axis: [0.0, 0.0, 1.0],
            setup1_angle_deg: 90.0,
            setup1_translate_mm: [0.0; 3],
            setup2_euler_deg: [180.0, 0.0, 0.0],
            setup2_translate_mm: [0.0; 3],
        };
        let pose_bad = PerSetupModelPoseOutcome {
            setup1_model_aabb_size: [30.0, 50.0, 12.0],
            setup2_model_aabb_size: [50.0, 30.0, 12.0],
            setup1_pose_unchanged_after_setup2_edit: false,
            setup1_pose_applied: SetupModelTransform::with_euler_deg([0.0, 0.0, 90.0], [0.0; 3]),
            setup2_pose_applied: SetupModelTransform::with_euler_deg([180.0, 0.0, 0.0], [0.0; 3]),
            carryover_from_setup1: Some("setup_1".to_string()),
            setup1_removed_volume_mm3: 100.0,
            setup2_starting_volume_mm3: 900.0,
            setup2_initial_volume_mm3: 1000.0,
            total_critical_errors: 0,
            pose_restored_after_undo: true,
        };
        assert!(verify_per_setup_model_pose_outcome(&pose_req, &pose_bad).is_err());

        // 4. Oriented stock verifier rejects heightfield instead of tri_dexel
        let stk_req = OrientedStockRequest {
            part_size_xyz_mm: [40.0, 30.0, 12.0],
            tilt_rx_deg: 8.0,
            tilt_ry_deg: 0.0,
            yaw_rz_deg: 15.0,
            translate_mm: [1.0, -1.0, 1.0],
            stock_margin_xy_mm: 12.0,
            stock_margin_top_mm: 6.0,
            stock_margin_bottom_mm: 6.0,
        };
        let stk_bad = OrientedStockOutcome {
            requires_volumetric_sim: true,
            sim_stock_kind: "heightfield".to_string(),
            facing_and_roughing_generated: true,
            removed_volume_mm3: 250.0,
            critical_error_count: 0,
            reloaded_stock_transform: StockTransform::with_euler_deg(
                [8.0, 0.0, 15.0],
                [1.0, -1.0, 1.0],
            ),
        };
        assert!(verify_oriented_stock_outcome(&stk_req, &stk_bad).is_err());
    }
}
