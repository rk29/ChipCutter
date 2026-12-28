//! Volumetric & rotary stock simulation, 6-rule crash/collision detection, and metrology /
//! smooth visual preview BDD steps.

use chip_cam::{
    FixtureKind, GeometrySelectionItem, HeightReference, HeightSpec, MotionRole, Operation,
    OperationKind, PocketStrategyKind, StrategyParams, ToolpathBuilder,
};
#[cfg(test)]
use chip_math::DVec2;
use chip_math::{DVec3, ParamLength};
#[cfg(test)]
use chip_sim::SetupSimulationResult;
use chip_sim::{
    SimDiagnostic, SimDiagnosticCounts, SimEngineKind, SimIssueKind, SimResolution, SimSeverity,
    SimVerificationConfig,
};
use chip_sketch::{SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef};
#[cfg(test)]
use chip_stock::{Axis3, TriDexelStock};
use chip_stock::{SimMeshOptions, SimStockColorMode, StockErrorReport};

use crate::{
    builders::{
        geometry::rect_ccw_polyline,
        tools::find_ball_endmill_id,
        world_context::{ContextCutterClass, resolve_or_embed_cutter},
    },
    driver::{DriverSimResult, DriverSimSetupRequest},
    registry::{StepError, StepRegistry},
    steps::params::RotarySimMoveCase,
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // ── Crash & gouge detection (6-rule verification — contextual Given builders in steps/contextual) ──
    reg.when(
        "I configure a shallow through-cut within the spoilboard's allowed overcut",
        when_configure_spoilboard_overcut,
    );

    // ── Volumetric 3D & 4th-axis rotary simulation ─────────────────────────────────────────────
    reg.then(
        "volumetric stock simulation carves the undercut cavity",
        then_volumetric_sim_carves_undercut_cavity,
    );
    reg.then(
        "volumetric stock simulation preserves the overhanging roof",
        then_volumetric_sim_preserves_overhanging_roof,
    );
    reg.when_param(
        "I configure {moves:RotarySimMoveCase} for the setup",
        when_configure_rotary_sim_moves,
    );
    reg.then(
        "the valid rotary simulation removes stock material across the rotary moves with no chuck collision diagnostics",
        then_valid_rotary_sim_removes_material_cleanly,
    );

    // ── Metrology & smooth visual preview independence ─────────────────────────────────────────
    reg.then(
        "stock simulation reports finite remaining-stock volume, removed volume, and surface deviation metrology",
        then_sim_reports_finite_metrology,
    );
    reg.then(
        "smooth visual preview produces a display mesh",
        then_smooth_visual_preview_produces_mesh,
    );
    reg.then(
        "remaining-stock metrology remains unchanged",
        then_smooth_visual_preview_preserves_metrology,
    );
}

fn when_configure_rotary_sim_moves(
    world: &mut BddWorld,
    moves: RotarySimMoveCase,
) -> Result<(), StepError> {
    match moves {
        RotarySimMoveCase::ValidCuttingMoves => when_configure_valid_rotary_cuts(world),
        RotarySimMoveCase::ChuckIntrudingMove => when_configure_chuck_intruding_rotary_move(world),
    }
}

// ── Shared helpers ───────────────────────────────────────────────────────────────────────────────

/// Canonical shared BDD assertion verifying `diagnostics` contains at least one entry matching
/// `expected_kind`, optional `required_severity`, optional `op_id`, and optional positive
/// `max_excess_mm` check (set `require_positive_excess = false` for zero-excess advisories such as
/// `PolarRotaryCenterlineVoid`).
pub fn verify_diagnostics_contain(
    diagnostics: &[SimDiagnostic],
    expected_kind: SimIssueKind,
    required_severity: Option<SimSeverity>,
    op_id: Option<&str>,
    require_positive_excess: bool,
    label: &str,
) -> Result<(), StepError> {
    let found = diagnostics.iter().any(|d| {
        d.kind == expected_kind
            && required_severity.is_none_or(|sev| d.severity == sev)
            && op_id.is_none_or(|id| d.op_id == id)
            && (!require_positive_excess || (d.max_excess_mm.is_finite() && d.max_excess_mm > 0.0))
    });
    if !found {
        let summary: Vec<(SimIssueKind, SimSeverity, &str, f64)> = diagnostics
            .iter()
            .map(|d| (d.kind, d.severity, d.op_id.as_str(), d.max_excess_mm))
            .collect();
        return Err(StepError::Assertion(format!(
            "{label}: expected diagnostic {expected_kind:?} (severity={required_severity:?}, op_id={op_id:?}), but got: {summary:?}"
        )));
    }
    Ok(())
}

/// Canonical shared BDD assertion verifying `diagnostics` contains ZERO entries of any kind in
/// `forbidden_kinds`.
pub fn verify_diagnostics_lack_kinds(
    diagnostics: &[SimDiagnostic],
    forbidden_kinds: &[SimIssueKind],
    label: &str,
) -> Result<(), StepError> {
    let counts = SimDiagnosticCounts::from_diagnostics(diagnostics);
    if counts.has_any_kind(forbidden_kinds) {
        let offending: Vec<_> = diagnostics
            .iter()
            .filter(|d| forbidden_kinds.contains(&d.kind))
            .collect();
        return Err(StepError::Assertion(format!(
            "{label}: expected zero {forbidden_kinds:?} diagnostics, but found {}: {offending:#?}",
            offending.len()
        )));
    }
    Ok(())
}

/// Verifies `diagnostics` contains at least one diagnostic with `expected_kind`, optional
/// `required_severity`, and finite positive `max_excess_mm`.
pub fn verify_diagnostics_have(
    diagnostics: &[SimDiagnostic],
    expected_kind: SimIssueKind,
    required_severity: Option<SimSeverity>,
) -> Result<(), StepError> {
    verify_diagnostics_contain(
        diagnostics,
        expected_kind,
        required_severity,
        None,
        true,
        "simulation",
    )
}

/// Verifies `sim` contains at least one diagnostic with `expected_kind` and optional `required_severity`.
/// Exposed publicly for negative unit tests.
#[cfg(test)]
pub fn verify_sim_has_diagnostic(
    sim: &SetupSimulationResult,
    expected_kind: SimIssueKind,
    required_severity: Option<SimSeverity>,
) -> Result<(), StepError> {
    verify_diagnostics_have(&sim.diagnostics, expected_kind, required_severity)
}

/// Verifies `diagnostics` contains ZERO diagnostics of `forbidden_kind`.
pub fn verify_diagnostics_lack(
    diagnostics: &[SimDiagnostic],
    forbidden_kind: SimIssueKind,
) -> Result<(), StepError> {
    verify_diagnostics_lack_kinds(diagnostics, &[forbidden_kind], "simulation")
}

/// Verifies `sim` contains ZERO diagnostics of `forbidden_kind`.
/// Exposed publicly for negative unit tests.
#[cfg(test)]
pub fn verify_sim_has_no_diagnostic(
    sim: &SetupSimulationResult,
    forbidden_kind: SimIssueKind,
) -> Result<(), StepError> {
    verify_diagnostics_lack(&sim.diagnostics, forbidden_kind)
}

// ── Rapid Crash & Target-Part Gouge Diagnostics ──────────────────────────────────────────────────

pub(super) fn then_sim_reports_critical_rapid_crash(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let metrics = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| StepError::Assertion(format!("query simulation metrics failed: {e}")))?;
    verify_diagnostics_have(
        &metrics.diagnostics,
        SimIssueKind::RapidIntoStock,
        Some(SimSeverity::CriticalError),
    )
}

pub(super) fn then_sim_reports_critical_target_gouge(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let metrics = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| StepError::Assertion(format!("query simulation metrics failed: {e}")))?;
    verify_diagnostics_have(
        &metrics.diagnostics,
        SimIssueKind::TargetModelGouge,
        Some(SimSeverity::CriticalError),
    )
}

// ── Clamp Strike vs Spoilboard Allowed Overcut ───────────────────────────────────────────────────

fn when_configure_valid_rotary_cuts(world: &mut BddWorld) -> Result<(), StepError> {
    world.simulation.pending_rotary_case = Some(super::RotarySimCase::ValidCuts);
    Ok(())
}

fn when_configure_chuck_intruding_rotary_move(world: &mut BddWorld) -> Result<(), StepError> {
    world.simulation.pending_rotary_case = Some(super::RotarySimCase::ChuckIntrusion);
    Ok(())
}

pub(super) fn try_sim_rotary_case(world: &mut BddWorld) -> Option<Result<(), StepError>> {
    match world.simulation.pending_rotary_case.take()? {
        super::RotarySimCase::ValidCuts => Some(when_run_valid_rotary_stock_sim(world)),
        super::RotarySimCase::ChuckIntrusion => Some(when_run_chuck_intruding_rotary_sim(world)),
    }
}

pub(super) fn when_configure_clamp_strike_pass(world: &mut BddWorld) -> Result<(), StepError> {
    let tool_id = resolve_or_embed_cutter(world, ContextCutterClass::FlatEndmill)?;
    let setup_idx = world.cursor.active_setup_idx.unwrap_or(0);
    world.active_setup_idx = setup_idx;

    let mut proj = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let preset_id = proj
        .tool(&tool_id)
        .and_then(|t| t.presets.first().map(|p| p.id.clone()));

    let setup = proj
        .setups
        .get_mut(setup_idx)
        .ok_or_else(|| StepError::MissingState(format!("setup {setup_idx}")))?;
    setup
        .fixtures
        .retain(|f| !matches!(f.kind, FixtureKind::Spoilboard { .. }));
    setup.auto_avoid_fixtures_on_rapids = false;

    let mut op_clamp = Operation::new("op_hit_clamp", "Unprotected Facing", OperationKind::Facing);
    op_clamp.tool_id = Some(tool_id);
    op_clamp.preset_id = preset_id;
    op_clamp.avoid.avoid_all_fixtures = false;
    op_clamp.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_clamp.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_clamp.passes.multiple_depths = false;
    setup.operations.push(op_clamp);

    let batch = world.driver.generate_project_all_setups(
        &mut proj,
        doc,
        &mut world.toolpath_cache,
        world.cad_revision,
        model_ref,
        None,
    )?;
    world.install_project(proj);
    world.mark_driver_exercised();
    if !batch.errors.is_empty() {
        return Err(StepError::Execution(format!(
            "clamp strike op generation failed: {:?}",
            batch.errors
        )));
    }
    Ok(())
}

fn when_configure_spoilboard_overcut(world: &mut BddWorld) -> Result<(), StepError> {
    let tool_id = resolve_or_embed_cutter(world, ContextCutterClass::FlatEndmill)?;
    let setup_idx = world.cursor.active_setup_idx.unwrap_or(0);
    world.active_setup_idx = setup_idx;
    let shallow_overcut = world
        .cursor
        .sim_plan
        .spoilboard_shallow_overcut_mm
        .ok_or_else(|| {
            StepError::MissingState("ContextSimPlan.spoilboard_shallow_overcut_mm".to_string())
        })?;
    let features = world.cursor.require_model_features()?;
    let (lx, ly) = (features.size_mm.x, features.size_mm.y);

    let mut proj = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let preset_id = proj
        .tool(&tool_id)
        .and_then(|t| t.presets.first().map(|p| p.id.clone()));

    let setup_id = {
        let setup = proj
            .setups
            .get_mut(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup {setup_idx}")))?;
        setup
            .fixtures
            .retain(|f| matches!(f.kind, FixtureKind::Spoilboard { .. }));
        setup.id.clone()
    };

    let half_w = 0.25 * lx;
    let half_h = 0.25 * ly;
    let mut sk = SketchLayer::new("sk_thru_pocket", "Through Pocket", &setup_id);
    sk.anchor = SketchAnchor::SetupXy {
        setup_id,
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "e_pocket".to_string(),
        name: "Through Cutout".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_polyline(-half_w, -half_h, half_w, half_h)),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .ok_or_else(|| StepError::Execution("spoilboard pocket sketch has no region".to_string()))?
        .id
        .clone();
    proj.sketches.push(sk);

    let mut op_spoil = Operation::new("op_thru_cut", "Shallow Overcut", OperationKind::Pocket2D);
    op_spoil.tool_id = Some(tool_id);
    op_spoil.preset_id = preset_id;
    op_spoil
        .selections
        .push(GeometrySelectionItem::SketchRegion {
            sketch_id: "sk_thru_pocket".to_string(),
            region_id: reg_id,
        });
    op_spoil.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_spoil.heights.bottom = HeightSpec::new(HeightReference::StockBottom, -shallow_overcut);
    op_spoil.passes.multiple_depths = true;
    op_spoil.passes.max_stepdown = ParamLength::from_mm(4.0);
    if let StrategyParams::Pocket2D(p) = op_spoil.strategy_mut() {
        p.strategy = PocketStrategyKind::ContourParallel;
    }
    if let Some(setup) = proj.setups.get_mut(setup_idx) {
        setup.operations.push(op_spoil);
    }

    let batch = world.driver.generate_project_all_setups(
        &mut proj,
        doc,
        &mut world.toolpath_cache,
        world.cad_revision,
        model_ref,
        None,
    )?;
    world.install_project(proj);
    world.mark_driver_exercised();
    if !batch.errors.is_empty() {
        return Err(StepError::Execution(format!(
            "spoilboard overcut op generation failed: {:?}",
            batch.errors
        )));
    }
    Ok(())
}

pub(super) fn then_clamp_sim_reports_critical_fixture_collision(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let metrics = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| StepError::Assertion(format!("query simulation metrics failed: {e}")))?;
    verify_diagnostics_have(
        &metrics.diagnostics,
        SimIssueKind::FixtureCollision,
        Some(SimSeverity::CriticalError),
    )
}

// ── Tool Holder Collision & Flute-Reach Diagnostics ──────────────────────────────────────────────

pub(super) fn then_sim_reports_critical_holder_collision(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let metrics = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| StepError::Assertion(format!("query simulation metrics failed: {e}")))?;
    verify_diagnostics_have(
        &metrics.diagnostics,
        SimIssueKind::HolderCollision,
        Some(SimSeverity::CriticalError),
    )
}

pub(super) fn then_sim_reports_flute_reach_diagnostic(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    if let Some(res) =
        crate::steps::cam_boundaries::try_verify_thread_mill_too_deep_flute_reach(world)
    {
        return res;
    }
    let setup_idx = world.active_setup_idx;
    let metrics = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| StepError::Assertion(format!("query simulation metrics failed: {e}")))?;
    verify_diagnostics_have(
        &metrics.diagnostics,
        SimIssueKind::FluteLengthExceeded,
        None,
    )
}

// ── Volumetric 3D Overhanging Roof Preservation ──────────────────────────────────────────────────

pub(super) fn when_run_volumetric_stock_simulation(world: &mut BddWorld) -> Result<(), StepError> {
    if let Some(res) = crate::steps::cam_rotary::try_run_volumetric_rotary_sim(world) {
        return res;
    }
    if let Some(res) = crate::steps::cam_boundaries::try_run_thread_fault_volumetric_sim(world) {
        return res;
    }

    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let mut req = DriverSimSetupRequest::new(
        project,
        world.active_setup_idx,
        cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::TriDexel,
        SimVerificationConfig::default(),
    );
    crate::builders::world_context::apply_sim_plan_to_request(&world.cursor.sim_plan, &mut req);

    let sim = world.driver.simulate_setup(req)?;
    world.mark_driver_exercised();
    world.simulation.p44_m4.cpu_volumetric_sim = Some(sim.clone_summary());
    world.driver_sim_results = vec![sim];
    if world.p49.groove_cutter.is_some() {
        world.p49.groove_cpu_sim = world
            .driver_sim_results
            .first()
            .map(DriverSimResult::clone_summary);
        let width = crate::steps::p49_tapered_cutters::probe_groove_top_width_via_driver(world)?;
        world.p49.groove_cpu_measured_width_mm = Some(width);
    }
    Ok(())
}

/// Verifies `td` contains removed material inside the undercut wing cavity while preserving
/// an intact overhanging roof above it (`>= 2` Z-ray solid spans at the wing coordinates).
/// Exposed publicly for negative unit tests.
#[cfg(test)]
pub fn verify_tridexel_preserves_overhanging_roof(
    td: &TriDexelStock,
    wing_sample_xy: &[DVec2],
    undercut_bottom_z_wcs: f64,
    undercut_top_z_wcs: f64,
) -> Result<(), StepError> {
    let z_plane = td.plane(Axis3::Z);
    let mut verified_overhang_rays = 0usize;

    for &pt in wing_sample_xy {
        let Some((u_lo, _)) = z_plane.index_span_u(pt.x, pt.x) else {
            continue;
        };
        let Some((v_lo, _)) = z_plane.index_span_v(pt.y, pt.y) else {
            continue;
        };
        let spans = z_plane.ray_spans(u_lo, v_lo);
        // An overhanging roof above an undercut cavity produces >= 2 disjoint solid Z spans:
        // a lower floor span below `undercut_bottom_z_wcs` and an upper roof span above `undercut_top_z_wcs`!
        let has_floor = spans
            .iter()
            .any(|s| s.max_mm <= undercut_bottom_z_wcs + 1.0);
        let has_roof = spans
            .iter()
            .any(|s| s.min_mm >= undercut_top_z_wcs - 1.0 && s.max_mm > undercut_top_z_wcs + 0.5);
        if spans.len() >= 2 && has_floor && has_roof {
            verified_overhang_rays += 1;
        }
    }

    if verified_overhang_rays == 0 {
        return Err(StepError::Assertion(format!(
            "volumetric stock did not preserve an overhanging roof above the undercut cavity at any of {} wing sample points (cavity Z in [{undercut_bottom_z_wcs:.2}, {undercut_top_z_wcs:.2}])",
            wing_sample_xy.len()
        )));
    }
    Ok(())
}

fn then_volumetric_sim_carves_undercut_cavity(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let metrics = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| StepError::Assertion(format!("query simulation metrics failed: {e}")))?;
    let min_vol = if world.cam_boundaries.lollipop_wall_len_x_mm > 0.0 {
        15.0
    } else {
        10.0
    };
    if metrics.removed_volume_mm3 <= min_vol {
        return Err(StepError::Assertion(format!(
            "volumetric simulation removed negligible undercut material ({:.2} mm³ <= {min_vol:.1} mm³)",
            metrics.removed_volume_mm3
        )));
    }
    Ok(())
}

fn then_volumetric_sim_preserves_overhanging_roof(world: &mut BddWorld) -> Result<(), StepError> {
    if let Some(res) = crate::steps::cam_boundaries::try_verify_lollipop_undercut_roof(world) {
        return res;
    }
    let setup_idx = world.active_setup_idx;
    let metrics = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| {
            StepError::Assertion(format!("volumetric query_simulation_metrics failed: {e}"))
        })?;
    if metrics.stock_kind != "tri_dexel" {
        return Err(StepError::Assertion(format!(
            "volumetric simulation did not produce a TriDexel stock (got '{}')",
            metrics.stock_kind
        )));
    }
    let cavity_bottom = world.simulation.undercut_bottom_z_wcs;
    let cavity_top = cavity_bottom + world.simulation.undercut_slot_height_mm;
    let wing_y = 0.25
        * (world.simulation.undercut_throat_width_mm + world.simulation.undercut_slot_width_mm);
    let ray_origins = [
        [0.0, wing_y, -100.0],
        [0.0, -wing_y, -100.0],
        [-8.0, wing_y, -100.0],
        [8.0, -wing_y, -100.0],
    ];
    let mut verified_overhang_rays = 0usize;
    let mut probed = Vec::with_capacity(ray_origins.len());
    for origin_wcs in ray_origins {
        let rep = world
            .query_with_driver(|drv, env| {
                drv.probe_simulated_stock(
                    env,
                    setup_idx,
                    crate::driver::p54_types::StockCaliperProbe::Ray {
                        origin_wcs,
                        dir_wcs: [0.0, 0.0, 1.0],
                    },
                )
            })?
            .map_err(|e| StepError::Assertion(format!("undercut wing caliper ray failed: {e}")))?;
        let crate::driver::p54_types::StockCaliperReport::Ray(probe) = rep else {
            return Err(StepError::Assertion(
                "expected StockCaliperReport::Ray".into(),
            ));
        };
        let has_floor = probe
            .spans
            .iter()
            .any(|s| s.exit_wcs[2] <= cavity_bottom + 1.0);
        let has_roof = probe
            .spans
            .iter()
            .any(|s| s.entry_wcs[2] >= cavity_top - 1.0 && s.exit_wcs[2] > cavity_top + 0.5);
        if probe.spans.len() >= 2 && has_floor && has_roof {
            verified_overhang_rays += 1;
        }
        probed.push(probe);
    }
    if verified_overhang_rays == 0 {
        return Err(StepError::Assertion(format!(
            "volumetric stock did not preserve an overhanging roof above the undercut cavity at any of {} wing sample rays (cavity Z in [{cavity_bottom:.2}, {cavity_top:.2}]): {:?}",
            probed.len(),
            probed
        )));
    }
    Ok(())
}

// ── 4th-Axis Rotary Simulation & Chuck Collisions ────────────────────────────────────────────────

fn when_run_valid_rotary_stock_sim(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let batch = world.driver.generate_project_all_setups(
        &mut project,
        doc,
        &mut world.toolpath_cache,
        world.cad_revision,
        model_ref,
        None,
    );
    let batch = match batch {
        Ok(b) => b,
        Err(e) => {
            world.install_project(project);
            return Err(e);
        }
    };
    if !batch.errors.is_empty() {
        world.install_project(project);
        return Err(StepError::Execution(format!(
            "valid rotary toolpath generation failed: {:?}",
            batch.errors
        )));
    }
    let valid_sim = world.driver.simulate_setup(DriverSimSetupRequest::new(
        &project,
        0,
        doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    ))?;
    world.mark_driver_exercised();

    world.install_project(project);
    world.driver_sim_results = vec![valid_sim.clone_summary()];
    world.simulation.rotary_valid_sim = Some(valid_sim);
    Ok(())
}

fn when_run_chuck_intruding_rotary_sim(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let resolved = project.setups[0]
        .resolve_with_sketches(doc, &project.sketches, project.display_units)
        .map_err(|e| StepError::Execution(format!("resolve rotary setup failed: {e}")))?;
    let rot = resolved.rotary.ok_or_else(|| {
        StepError::Execution("rotary config missing on resolved setup".to_string())
    })?;
    let ball_id = find_ball_endmill_id(project)?;
    let preset_id = project
        .tool(&ball_id)
        .and_then(|t| t.presets.first().map(|p| p.id.clone()));

    let chuck_u_mid = 0.5 * (rot.chuck_u_min + rot.chuck_u_max);
    let safe_z = rot.clearance_radius_mm + 5.0;
    let crash_z = (rot.chuck_radius_mm * 0.6).max(5.0);

    let mut b = ToolpathBuilder::new("op_chuck_hit");
    b.rapid_to(DVec3::new(chuck_u_mid, 0.0, safe_z));
    b.rotary_linear_to(
        DVec3::new(chuck_u_mid, 0.0, crash_z),
        45.0,
        400.0,
        crash_z,
        MotionRole::Cut,
    );
    b.rotary_linear_to(
        DVec3::new(chuck_u_mid, 0.0, crash_z),
        135.0,
        400.0,
        crash_z,
        MotionRole::Cut,
    );
    let bad_tp = b.finish();

    let mut proj_chuck = project.clone();
    let mut chuck_op = Operation::new(
        "op_chuck_hit",
        "Rotary Chuck Strike",
        OperationKind::Rotary2Linear,
    );
    chuck_op.tool_id = Some(ball_id);
    chuck_op.preset_id = preset_id;
    proj_chuck.setups[0].operations = vec![chuck_op];

    let cl_override = vec![("op_chuck_hit".to_string(), bad_tp)];
    let mut chuck_req = DriverSimSetupRequest::new(
        &proj_chuck,
        0,
        doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    );
    chuck_req.cl_override = Some(&cl_override);
    let chuck_sim = world.driver.simulate_setup(chuck_req)?;
    world.mark_driver_exercised();

    world.driver_sim_results = vec![chuck_sim.clone_summary()];
    world.simulation.rotary_chuck_sim = Some(chuck_sim);
    Ok(())
}

fn then_valid_rotary_sim_removes_material_cleanly(world: &mut BddWorld) -> Result<(), StepError> {
    if world.simulation.rotary_valid_sim.is_none() {
        return Err(StepError::MissingState("rotary_valid_sim".to_string()));
    }
    let metrics = world
        .query_with_driver(|drv, env| drv.query_simulation_metrics(env, Some(0), false, false))?
        .map_err(|e| {
            StepError::Assertion(format!("query rotary simulation metrics failed: {e}"))
        })?;
    if metrics.stock_kind != "cylindrical" {
        return Err(StepError::Assertion(
            "4th-axis rotary simulation did not use rotary cylindrical stock".to_string(),
        ));
    }
    if metrics.removed_volume_mm3 <= 10.0
        || metrics.remaining_stock_volume_mm3 >= metrics.initial_stock_volume_mm3 - 10.0
    {
        return Err(StepError::Assertion(format!(
            "valid rotary simulation removed negligible material: initial={:.1}, remaining={:.1}, removed={:.1} mm³",
            metrics.initial_stock_volume_mm3,
            metrics.remaining_stock_volume_mm3,
            metrics.removed_volume_mm3
        )));
    }
    verify_diagnostics_lack(&metrics.diagnostics, SimIssueKind::HolderCollision)
}

pub(super) fn then_rotary_chuck_sim_reports_critical_collision(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    if world.simulation.rotary_chuck_sim.is_none() {
        return Err(StepError::MissingState("rotary_chuck_sim".to_string()));
    }
    let metrics = world
        .query_with_driver(|drv, env| drv.query_simulation_metrics(env, Some(0), false, false))?
        .map_err(|e| StepError::Assertion(format!("query rotary chuck metrics failed: {e}")))?;
    if metrics.stock_kind != "cylindrical" {
        return Err(StepError::Assertion(
            "rotary chuck test did not use rotary cylindrical stock".to_string(),
        ));
    }
    verify_diagnostics_have(
        &metrics.diagnostics,
        SimIssueKind::HolderCollision,
        Some(SimSeverity::CriticalError),
    )
}

// ── Metrology & Smooth Visual Preview Independence ───────────────────────────────────────────────

/// Verifies that `sim` reports valid finite volume and surface deviation metrology.
/// Exposed publicly for negative unit tests.
#[cfg(test)]
pub fn verify_finite_simulation_metrology(sim: &SetupSimulationResult) -> Result<(), StepError> {
    if !sim.initial_stock_volume_mm3.is_finite()
        || !sim.remaining_stock_volume_mm3.is_finite()
        || !sim.removed_volume_mm3.is_finite()
    {
        return Err(StepError::Assertion(
            "simulation stock volume metrics contain non-finite values".to_string(),
        ));
    }
    if sim.removed_volume_mm3 <= 10.0
        || sim.remaining_stock_volume_mm3 <= 10.0
        || sim.remaining_stock_volume_mm3 >= sim.initial_stock_volume_mm3
    {
        return Err(StepError::Assertion(format!(
            "inconsistent stock volume metrology: initial={:.2}, remaining={:.2}, removed={:.2}",
            sim.initial_stock_volume_mm3, sim.remaining_stock_volume_mm3, sim.removed_volume_mm3
        )));
    }
    let rep = sim.error_report.as_ref().ok_or_else(|| {
        StepError::Assertion("simulation result is missing StockErrorReport".to_string())
    })?;
    if rep.sample_count == 0 {
        return Err(StepError::Assertion(
            "StockErrorReport has zero surface samples".to_string(),
        ));
    }
    if !rep.rms_error_mm.is_finite()
        || !rep.mean_abs_error_mm.is_finite()
        || !rep.max_excess_mm.is_finite()
        || !rep.max_gouge_mm.is_finite()
        || !(0.0..=100.0).contains(&rep.in_tolerance_surface_pct)
    {
        return Err(StepError::Assertion(format!(
            "StockErrorReport contains invalid/non-finite deviation metrics: {rep:?}"
        )));
    }
    Ok(())
}

/// Verifies that two `StockErrorReport` snapshots and stock volumes remain identical.
/// Exposed publicly for negative unit tests.
pub fn verify_metrology_invariant(
    vol_before: f64,
    vol_after: f64,
    rep_before: &StockErrorReport,
    rep_after: &StockErrorReport,
) -> Result<(), StepError> {
    if (vol_before - vol_after).abs() > 1e-9 {
        return Err(StepError::Assertion(format!(
            "remaining stock volume drifted after smooth visual preview: before={vol_before}, after={vol_after}"
        )));
    }
    if rep_before != rep_after {
        return Err(StepError::Assertion(format!(
            "StockErrorReport changed after enabling smooth visual preview:\n  before={rep_before:?}\n  after={rep_after:?}"
        )));
    }
    Ok(())
}

fn then_sim_reports_finite_metrology(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let m = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| StepError::Assertion(format!("query simulation metrics failed: {e}")))?;
    if !m.initial_stock_volume_mm3.is_finite()
        || !m.remaining_stock_volume_mm3.is_finite()
        || !m.removed_volume_mm3.is_finite()
    {
        return Err(StepError::Assertion(
            "simulation stock volume metrics contain non-finite values".to_string(),
        ));
    }
    if m.removed_volume_mm3 <= 10.0
        || m.remaining_stock_volume_mm3 <= 10.0
        || m.remaining_stock_volume_mm3 >= m.initial_stock_volume_mm3
    {
        return Err(StepError::Assertion(format!(
            "inconsistent stock volume metrology: initial={:.2}, remaining={:.2}, removed={:.2}",
            m.initial_stock_volume_mm3, m.remaining_stock_volume_mm3, m.removed_volume_mm3
        )));
    }
    let rep = m.error_report.as_ref().ok_or_else(|| {
        StepError::Assertion("simulation did not produce a StockErrorReport".to_string())
    })?;
    if rep.sample_count == 0
        || !rep.rms_error_mm.is_finite()
        || !rep.mean_abs_error_mm.is_finite()
        || !rep.max_excess_mm.is_finite()
        || !rep.max_gouge_mm.is_finite()
        || !(0.0..=100.0).contains(&rep.in_tolerance_surface_pct)
    {
        return Err(StepError::Assertion(format!(
            "StockErrorReport contains invalid/non-finite deviation metrics: {rep:?}"
        )));
    }
    Ok(())
}

fn then_smooth_visual_preview_produces_mesh(world: &mut BddWorld) -> Result<(), StepError> {
    let driver_sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;

    if let Some(sim) = driver_sim.full_result.as_ref() {
        let raw_mesh = sim.extract_stock_mesh_with_options(
            &sim.final_stock,
            SimMeshOptions::new(SimStockColorMode::ByOperation, false),
        );
        let smooth_mesh = sim.extract_stock_mesh_with_options(
            &sim.final_stock,
            SimMeshOptions::new(SimStockColorMode::ByOperation, true),
        );
        if raw_mesh.vertices.is_empty() || raw_mesh.indices.is_empty() {
            return Err(StepError::Assertion(
                "raw visual preview produced an empty mesh".to_string(),
            ));
        }
        if smooth_mesh.vertices.is_empty() || smooth_mesh.indices.is_empty() {
            return Err(StepError::Assertion(
                "smooth visual preview produced an empty mesh".to_string(),
            ));
        }
        let max_idx = smooth_mesh.indices.iter().copied().max().unwrap_or(0) as usize;
        if max_idx >= smooth_mesh.vertices.len() {
            return Err(StepError::Assertion(format!(
                "smooth visual preview mesh index {max_idx} out of bounds for {} vertices",
                smooth_mesh.vertices.len()
            )));
        }
        return Ok(());
    }

    let preview = driver_sim.smooth_preview.as_ref().ok_or_else(|| {
        StepError::Assertion("simulation result missing smooth_preview summary".to_string())
    })?;
    if preview.raw_vertex_count == 0 || preview.raw_triangle_count == 0 {
        return Err(StepError::Assertion(
            "raw visual preview produced an empty mesh".to_string(),
        ));
    }
    if preview.smoothed_vertex_count == 0 || preview.smoothed_triangle_count == 0 {
        return Err(StepError::Assertion(
            "smooth visual preview produced an empty mesh".to_string(),
        ));
    }
    Ok(())
}

fn then_smooth_visual_preview_preserves_metrology(world: &mut BddWorld) -> Result<(), StepError> {
    let driver_sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;

    if let Some(sim) = driver_sim.full_result.as_ref() {
        let vol_before = sim.final_stock.compute_volume_mm3();
        let rep_before = sim
            .compute_error_report_at_tolerance(0.05)
            .ok_or_else(|| StepError::Assertion("missing baseline StockErrorReport".to_string()))?;

        let _smooth_mesh = sim.extract_stock_mesh_with_options(
            &sim.final_stock,
            SimMeshOptions::new(SimStockColorMode::ByOperation, true),
        );

        let vol_after = sim.final_stock.compute_volume_mm3();
        let rep_after = sim.compute_error_report_at_tolerance(0.05).ok_or_else(|| {
            StepError::Assertion("missing post-preview StockErrorReport".to_string())
        })?;

        return verify_metrology_invariant(vol_before, vol_after, &rep_before, &rep_after);
    }

    let preview = driver_sim.smooth_preview.as_ref().ok_or_else(|| {
        StepError::Assertion("simulation result missing smooth_preview summary".to_string())
    })?;
    if !preview.metrology_invariant || preview.volume_delta_mm3 > 1e-9 {
        return Err(StepError::Assertion(format!(
            "smooth visual preview violated metrology invariance: invariant={}, volume_delta={:.9}",
            preview.metrology_invariant, preview.volume_delta_mm3
        )));
    }
    Ok(())
}

// ── Unit & Negative Assertion Tests (reusable step library) ─────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use chip_cad::CadDocument;
    use chip_cam::{FixedBoxXyAlign, FixedBoxZAlign, Setup, StockConfig, WorkOffsetSlot};
    use chip_math::{Aabb3, DisplayUnit};
    use chip_sim::{SetupSimulationInput, SimComputeBackendChoice, run_setup_simulation};
    use chip_stock::StockShapeSpec;

    use super::*;

    fn make_empty_sim_result() -> SetupSimulationResult {
        let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(40.0),
            depth_y: ParamLength::from_mm(30.0),
            height_z: ParamLength::from_mm(10.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        let empty_doc = CadDocument::empty();
        let resolved = match setup.resolve(&empty_doc, DisplayUnit::Millimeter) {
            Ok(r) => r,
            Err(e) => panic!("resolve setup failed: {e}"),
        };
        let input = SetupSimulationInput::new(&empty_doc, &resolved, &[])
            .with_resolution(SimResolution::Standard)
            .with_engine(SimEngineKind::Heightmap)
            .with_backend_choice(SimComputeBackendChoice::Cpu);
        match run_setup_simulation(&input) {
            Ok(r) => r,
            Err(e) => panic!("empty sim failed: {e}"),
        }
    }

    #[test]
    fn negative_diagnostic_assertions_reject_missing_and_unexpected_issues() {
        let mut sim = make_empty_sim_result();
        // Clean simulation MUST fail when asserting a critical rapid crash is present
        assert!(matches!(
            verify_sim_has_diagnostic(
                &sim,
                SimIssueKind::RapidIntoStock,
                Some(SimSeverity::CriticalError)
            ),
            Err(StepError::Assertion(_))
        ));

        // Injecting a FixtureCollision MUST fail `verify_sim_has_no_diagnostic`
        sim.diagnostics.push(chip_sim::SimDiagnostic {
            severity: SimSeverity::CriticalError,
            kind: SimIssueKind::FixtureCollision,
            op_idx: 0,
            op_id: "op1".to_string(),
            op_name: "Op 1".to_string(),
            tool_number: 1,
            global_seg_idx: 0,
            timeline_time_sec: 0.1,
            location_wcs: DVec3::ZERO,
            max_excess_mm: 1.5,
            message: "synthetic clamp collision".to_string(),
            fixture_id: Some("f1".to_string()),
            fixture_name: Some("Clamp".to_string()),
            part_name: None,
            source_line: None,
            source_gcode: None,
        });
        assert!(matches!(
            verify_sim_has_no_diagnostic(&sim, SimIssueKind::FixtureCollision),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_overhanging_roof_assertion_rejects_uncut_solid_block() {
        let spec = StockShapeSpec::Box {
            aabb_wcs: Aabb3::new(DVec3::new(-25.0, -20.0, -20.0), DVec3::new(25.0, 20.0, 0.0)),
        };
        let td = match TriDexelStock::from_stock_spec(&spec, SimResolution::Standard) {
            Ok(s) => s,
            Err(e) => panic!("TriDexelStock init failed: {e}"),
        };
        // Uncut block has only 1 single solid Z span (no undercut cavity) -> MUST fail!
        let err = verify_tridexel_preserves_overhanging_roof(
            &td,
            &[DVec2::new(0.0, 5.0), DVec2::new(0.0, -5.0)],
            -14.0,
            -9.0,
        );
        assert!(matches!(err, Err(StepError::Assertion(_))));
    }

    #[test]
    fn negative_metrology_assertions_reject_zero_removal_and_drift() {
        let sim = make_empty_sim_result();
        // Zero removed volume / missing error_report -> MUST fail!
        assert!(matches!(
            verify_finite_simulation_metrology(&sim),
            Err(StepError::Assertion(_))
        ));

        let rep_a = StockErrorReport {
            tolerance_mm: 0.05,
            target_volume_mm3: 1000.0,
            excess_volume_mm3: 50.0,
            gouge_volume_mm3: 0.0,
            total_error_volume_mm3: 50.0,
            error_volume_pct_of_target: 5.0,
            material_removal_efficiency_pct: 90.0,
            sample_count: 100,
            rms_error_mm: 0.02,
            excess_rms_mm: 0.02,
            gouge_rms_mm: 0.0,
            mean_abs_error_mm: 0.015,
            mean_signed_error_mm: 0.015,
            p95_abs_error_mm: 0.04,
            p99_abs_error_mm: 0.05,
            max_excess_mm: 0.06,
            max_excess_location_wcs: None,
            max_gouge_mm: 0.0,
            max_gouge_location_wcs: None,
            in_tolerance_surface_pct: 95.0,
            per_operation: Vec::new(),
            holding_stub_volume_mm3: None,
            part_excess_volume_mm3: None,
        };
        let mut rep_b = rep_a.clone();
        rep_b.rms_error_mm = 0.03;

        // Volume drift -> MUST fail!
        assert!(matches!(
            verify_metrology_invariant(1000.0, 999.5, &rep_a, &rep_a),
            Err(StepError::Assertion(_))
        ));
        // Report drift -> MUST fail!
        assert!(matches!(
            verify_metrology_invariant(1000.0, 1000.0, &rep_a, &rep_b),
            Err(StepError::Assertion(_))
        ));
    }
}
