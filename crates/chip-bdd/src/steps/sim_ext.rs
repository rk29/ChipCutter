//! Extended Stock Simulation, 6-Rule Crash Detection, Volumetric/Rotary Simulation,
//! and Metrology / Smooth Visual Preview BDD steps (Domain 5).

use chip_cad::{CadDocument, CadKernel, MonstertruckKernel};
use chip_cam::{
    BoxAnchor27, FixtureBody, FixtureKind, FixtureZRef, GeometrySelectionItem, HeightReference,
    HeightSpec, MotionRole, Operation, OperationKind, PocketStrategyKind, Rotary2LinearParams,
    RotaryAxisKind, RotaryConfig, RotaryDirection, RotaryDriveMode, RotaryPatternMode,
    SlotUndercutMode, SlotUndercutParams, SlotUndercutPreset, StockConfig, StrategyParams,
    ToolpathBuilder, UndercutEntryMode, WcsOriginMode,
};
use chip_math::{
    ArcPolyline2D, ArcSegment2D, DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3, DisplayUnit, ParamLength,
};
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex, generate_project_blocking};
#[cfg(test)]
use chip_sim::SetupSimulationResult;
use chip_sim::{
    SimDiagnostic, SimDiagnosticCounts, SimEngineKind, SimIssueKind, SimResolution, SimSeverity,
    SimVerificationConfig,
};
use chip_sketch::{SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef};
use chip_stock::{Axis3, SimMeshOptions, SimStockColorMode, StockErrorReport, TriDexelStock};
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId, default_starter_tool_library,
};

use crate::{
    driver::{DriverSimResult, DriverSimSetupRequest},
    registry::{StepError, StepRegistry},
    steps::cad::build_parametric_plate_step,
    world::BddWorld,
};

/// Dedicated Domain 5 BDD scenario state stored on `BddWorld`.
#[derive(Debug, Default)]
pub struct SimExtState {
    pub part_size_xyz_mm: [f64; 3],
    pub allowed_overcut_mm: f64,
    pub shallow_overcut_mm: f64,
    pub clamp_strike_sim: Option<DriverSimResult>,
    pub spoilboard_overcut_sim: Option<DriverSimResult>,
    pub undercut_throat_width_mm: f64,
    pub undercut_slot_width_mm: f64,
    pub undercut_bottom_z_wcs: f64,
    pub undercut_slot_height_mm: f64,
    pub rotary_valid_sim: Option<DriverSimResult>,
    pub rotary_chuck_sim: Option<DriverSimResult>,
}

pub fn register(reg: &mut StepRegistry) {
    // ── Crash & gouge detection (6-rule verification) ──────────────────────────────────────────
    reg.given(
        "a setup with uncut raw stock and an operation whose rapid clearance height drops below the stock top",
        given_setup_with_rapid_below_stock_top,
    );
    reg.then(
        "stock simulation reports a critical rapid crash diagnostic",
        then_sim_reports_critical_rapid_crash,
    );

    reg.given(
        "a setup with a 3D part model and an operation cutting deeper into the part than the gouge tolerance",
        given_setup_cutting_deeper_than_gouge_tol,
    );
    reg.then(
        "stock simulation reports a critical target-part gouge diagnostic",
        then_sim_reports_critical_target_gouge,
    );

    reg.given(
        "a setup with raw stock, a workholding clamp overlapping the cut path, and a spoilboard with a positive allowed overcut",
        given_setup_with_clamp_and_spoilboard,
    );
    reg.when(
        "I simulate a cut striking the workholding clamp and a shallow through-cut within the spoilboard's allowed overcut",
        when_simulate_clamp_strike_and_spoilboard_overcut,
    );
    reg.then(
        "the clamp-striking simulation reports a critical fixture collision diagnostic",
        then_clamp_sim_reports_critical_fixture_collision,
    );
    reg.then(
        "the shallow spoilboard overcut simulation reports no fixture collision diagnostics",
        then_spoilboard_sim_reports_no_fixture_collision,
    );

    reg.given(
        "a setup with deep uncut stock and a cutter whose stickout is shorter than the cut depth",
        given_setup_with_short_stickout_cutter,
    );
    reg.then(
        "stock simulation reports a critical tool holder collision diagnostic",
        then_sim_reports_critical_holder_collision,
    );

    reg.given(
        "a setup with uncut stock and a single-depth cut deeper than the cutter flute length",
        given_setup_with_cut_deeper_than_flute_length,
    );
    reg.then(
        "stock simulation reports a flute-reach diagnostic",
        then_sim_reports_flute_reach_diagnostic,
    );

    // ── Volumetric 3D & 4th-axis rotary simulation ─────────────────────────────────────────────
    reg.given(
        "a setup with raw stock and a T-slot undercut operation machined beneath an overhanging roof",
        given_setup_with_tslot_undercut_op,
    );
    reg.when(
        "I run volumetric 3D stock simulation for the setup",
        when_run_volumetric_stock_simulation,
    );
    reg.then(
        "volumetric stock simulation removes material inside the undercut cavity while preserving the overhanging roof above it",
        then_volumetric_sim_preserves_overhanging_roof,
    );

    reg.given(
        "a 4th-axis rotary setup with a 3D part inside cylindrical stock and a rotary chuck keep-out zone",
        given_rotary_setup_with_cylindrical_stock_and_chuck,
    );
    reg.when(
        "I run 4th-axis rotary stock simulation for valid rotary cuts and for a rotary move entering the chuck keep-out zone",
        when_run_rotary_valid_and_chuck_collision_sims,
    );
    reg.then(
        "the valid rotary simulation removes stock material across the rotary moves with no chuck collision diagnostics",
        then_valid_rotary_sim_removes_material_cleanly,
    );
    reg.then(
        "the rotary move entering the chuck keep-out zone reports a critical collision diagnostic",
        then_rotary_chuck_sim_reports_critical_collision,
    );

    // ── Metrology & smooth visual preview independence ─────────────────────────────────────────
    reg.given(
        "a setup with a 3D part model inside larger raw stock and a facing operation",
        given_setup_with_part_in_larger_stock_and_facing,
    );
    reg.then(
        "stock simulation reports finite remaining-stock volume, removed volume, and surface deviation metrology",
        then_sim_reports_finite_metrology,
    );
    reg.then(
        "enabling smooth visual preview produces a display mesh while leaving remaining-stock metrology unchanged",
        then_smooth_visual_preview_preserves_metrology,
    );
}

// ── Shared helpers ───────────────────────────────────────────────────────────────────────────────

fn build_plate_project_and_doc(
    lx: f64,
    ly: f64,
    lz: f64,
    top_extra: f64,
    xy_margin: f64,
    project_name: &str,
    model_filename: &str,
) -> Result<(ProjectDocument, CadDocument, Vec<u8>), StepError> {
    let step = build_parametric_plate_step(model_filename, [lx, ly, lz], 0.0, &[], &[], false)?;
    let doc = MonstertruckKernel
        .load_step_bytes(model_filename, step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load sim plate STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());
    let mut project = ProjectDocument::new(project_name);
    project
        .models
        .push(ModelEntry::new("part_1", model_filename, &sha));
    let starter = default_starter_tool_library();
    for t in &starter.tools {
        project.ensure_tool_embedded(t);
    }
    project.setups[0].wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    project.setups[0].stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(xy_margin),
        side_neg_x: ParamLength::from_mm(xy_margin),
        side_pos_y: ParamLength::from_mm(xy_margin),
        side_neg_y: ParamLength::from_mm(xy_margin),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(top_extra),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(lz + top_extra),
        round_increment_mm: None,
    };
    Ok((project, doc, step.into_bytes()))
}

fn find_flat_endmill_id(project: &ProjectDocument) -> Result<ToolId, StepError> {
    project
        .tools
        .iter()
        .find(|t| {
            matches!(t.geometry, CutterGeometry::FlatEndmill { diameter_mm, .. } if diameter_mm <= 6.5)
        })
        .or_else(|| {
            project
                .tools
                .iter()
                .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        })
        .map(|t| t.id.clone())
        .ok_or_else(|| StepError::Execution("no flat endmill in project".to_string()))
}

fn find_ball_endmill_id(project: &ProjectDocument) -> Result<ToolId, StepError> {
    project
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. }))
        .map(|t| t.id.clone())
        .ok_or_else(|| StepError::Execution("no ball endmill in project".to_string()))
}

fn closed_rect_polyline(min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> ArcPolyline2D {
    let p0 = DVec2::new(min_x, min_y);
    let p1 = DVec2::new(max_x, min_y);
    let p2 = DVec2::new(max_x, max_y);
    let p3 = DVec2::new(min_x, max_y);
    ArcPolyline2D {
        segments: vec![
            ArcSegment2D::Line { start: p0, end: p1 },
            ArcSegment2D::Line { start: p1, end: p2 },
            ArcSegment2D::Line { start: p2, end: p3 },
            ArcSegment2D::Line { start: p3, end: p0 },
        ],
        closed: true,
    }
}

fn make_custom_flat_endmill(
    id: &str,
    tool_number: u32,
    diameter_mm: f64,
    flute_length_mm: f64,
    stickout_length_mm: f64,
) -> Tool {
    let overall_len = (stickout_length_mm + 24.0).max(flute_length_mm + 20.0);
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("Custom Flat Ø{diameter_mm:.1}mm"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Mist,
        stickout_length_mm,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm,
            flute_length_mm,
            overall_length_mm: overall_len,
            shank_diameter_mm: diameter_mm,
            flutes: 3,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al6061_custom",
            name: "Aluminum 6061",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 3,
            surface_speed_m_min: 180.0,
            chipload_mm_tooth: 0.03,
            default_stepdown_mm: 0.5 * diameter_mm,
            default_stepover_mm: 0.4 * diameter_mm,
            coolant_override: None,
        })],
    }
}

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

// ── Scenario 14: Rapid Crash Detection ───────────────────────────────────────────────────────────

fn given_setup_with_rapid_below_stock_top(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("rapid_part_x_mm", 56.0, 74.0, 2.0);
    let ly = world.rng.f64_step("rapid_part_y_mm", 40.0, 56.0, 2.0);
    let lz = world.rng.f64_step("rapid_part_z_mm", 14.0, 20.0, 1.0);
    let crash_depth = world.rng.f64_step("rapid_crash_depth_mm", 1.5, 3.0, 0.5);
    let top_extra = crash_depth + 3.0;

    let (mut project, doc, step_bytes) = build_plate_project_and_doc(
        lx,
        ly,
        lz,
        top_extra,
        2.0,
        "Rapid Crash Sim Project",
        "bdd_rapid_crash.step",
    )?;
    world.set_primary_model_bytes("bdd_rapid_crash.step", step_bytes);
    let tool_id = find_flat_endmill_id(&project)?;
    let preset_id = project
        .tool(&tool_id)
        .and_then(|t| t.presets.first().map(|p| p.id.clone()));

    // Two disjoint interior pockets separated by an uncut central island so the G0 linking rapid
    // at `Clearance/Retract = StockTop - crash_depth` sweeps directly through solid uncut stock!
    let mut sk = SketchLayer::new("sk_two_pockets", "Two Disjoint Pockets", "setup_1");
    sk.anchor = SketchAnchor::SetupXy {
        setup_id: "setup_1".to_string(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "e_pocket_left".to_string(),
        name: "Left Pocket".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(closed_rect_polyline(-22.0, -8.0, -10.0, 8.0)),
    });
    sk.entities.push(SketchEntityEntry {
        id: "e_pocket_right".to_string(),
        name: "Right Pocket".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(closed_rect_polyline(10.0, -8.0, 22.0, 8.0)),
    });
    sk.rebuild_regions(None);
    if sk.regions.len() < 2 {
        return Err(StepError::Execution(format!(
            "expected 2 disjoint pocket regions, got {}",
            sk.regions.len()
        )));
    }
    let selections: Vec<GeometrySelectionItem> = sk
        .regions
        .iter()
        .map(|r| GeometrySelectionItem::SketchRegion {
            sketch_id: "sk_two_pockets".to_string(),
            region_id: r.id.clone(),
        })
        .collect();
    project.sketches.push(sk);

    let mut op = Operation::new("op_low_rapid", "Low Rapid Pockets", OperationKind::Pocket2D);
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections = selections;
    // Valid monotonic height hierarchy (Clearance >= Retract >= Feed >= Top >= Bottom),
    // but Clearance/Retract intentionally lie BELOW StockTop so G0 rapids sweep through uncut stock!
    op.heights.clearance = HeightSpec::new(HeightReference::StockTop, -crash_depth);
    op.heights.retract = HeightSpec::new(HeightReference::StockTop, -crash_depth);
    op.heights.feed = HeightSpec::new(HeightReference::StockTop, -(crash_depth + 0.4));
    op.heights.top = HeightSpec::new(HeightReference::StockTop, -(crash_depth + 0.5));
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -(crash_depth + 1.5));
    op.passes.multiple_depths = false;
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.strategy = PocketStrategyKind::ContourParallel;
    }
    project.setups[0].operations.push(op);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.sim_ext.part_size_xyz_mm = [lx, ly, lz];
    Ok(())
}

fn then_sim_reports_critical_rapid_crash(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    verify_diagnostics_have(
        &sim.diagnostics,
        SimIssueKind::RapidIntoStock,
        Some(SimSeverity::CriticalError),
    )
}

// ── Scenario 15: Target-Part Gouge Detection ─────────────────────────────────────────────────────

fn given_setup_cutting_deeper_than_gouge_tol(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("gouge_part_x_mm", 44.0, 64.0, 2.0);
    let ly = world.rng.f64_step("gouge_part_y_mm", 34.0, 52.0, 2.0);
    let lz = world.rng.f64_step("gouge_part_z_mm", 12.0, 18.0, 1.0);
    let top_extra = world.rng.f64_step("gouge_top_extra_mm", 1.0, 2.5, 0.5);
    let gouge_depth = world.rng.f64_step("gouge_excess_mm", 0.6, 2.0, 0.2);

    let (mut project, doc, step_bytes) = build_plate_project_and_doc(
        lx,
        ly,
        lz,
        top_extra,
        2.0,
        "Target Gouge Sim Project",
        "bdd_target_gouge.step",
    )?;
    world.set_primary_model_bytes("bdd_target_gouge.step", step_bytes);
    let tool_id = find_flat_endmill_id(&project)?;
    let preset_id = project
        .tool(&tool_id)
        .and_then(|t| t.presets.first().map(|p| p.id.clone()));

    let mut op = Operation::new("op_gouge_face", "Over-Deep Facing", OperationKind::Facing);
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    // Intentionally plunge deeper than ModelTop by `gouge_depth` (> 0.05 mm gouge tolerance)
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -gouge_depth);
    op.passes.multiple_depths = false;
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    project.setups[0].operations.push(op);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.sim_ext.part_size_xyz_mm = [lx, ly, lz];
    Ok(())
}

fn then_sim_reports_critical_target_gouge(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    verify_diagnostics_have(
        &sim.diagnostics,
        SimIssueKind::TargetModelGouge,
        Some(SimSeverity::CriticalError),
    )
}

// ── Scenario 16: Clamp Strike vs Spoilboard Allowed Overcut ──────────────────────────────────────

fn given_setup_with_clamp_and_spoilboard(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("fixsim_part_x_mm", 48.0, 68.0, 2.0);
    let ly = world.rng.f64_step("fixsim_part_y_mm", 38.0, 54.0, 2.0);
    let lz = world.rng.f64_step("fixsim_part_z_mm", 8.0, 12.0, 1.0);
    let allowed_overcut = world
        .rng
        .f64_step("spoilboard_allowed_overcut_mm", 0.8, 1.8, 0.2);
    let shallow_frac = world.rng.f64_range("spoilboard_shallow_frac", 0.25, 0.65);
    let shallow_overcut = (allowed_overcut * shallow_frac).max(0.15);

    let (project, doc, step_bytes) = build_plate_project_and_doc(
        lx,
        ly,
        lz,
        1.0,
        3.0,
        "Fixture Collision & Spoilboard Project",
        "bdd_fix_spoilboard.step",
    )?;
    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("bdd_fix_spoilboard.step", step_bytes);
    world.sim_ext.part_size_xyz_mm = [lx, ly, lz];
    world.sim_ext.allowed_overcut_mm = allowed_overcut;
    world.sim_ext.shallow_overcut_mm = shallow_overcut;
    Ok(())
}

fn when_simulate_clamp_strike_and_spoilboard_overcut(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let base_proj = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?
        .clone();
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let allowed_overcut = world.sim_ext.allowed_overcut_mm;
    let shallow_overcut = world.sim_ext.shallow_overcut_mm;
    let [lx, ly, _lz] = world.sim_ext.part_size_xyz_mm;

    let tool_id = find_flat_endmill_id(&base_proj)?;
    let preset_id = base_proj
        .tool(&tool_id)
        .and_then(|t| t.presets.first().map(|p| p.id.clone()));

    // Sub-run A: Clamp sitting directly on top of the stock while Facing sweeps through it
    let mut proj_clamp = base_proj.clone();
    proj_clamp.setups[0].auto_avoid_fixtures_on_rapids = false;
    let mut clamp = FixtureBody::default_toe_clamp(
        "fix_clamp_hit",
        "Struck Toe Clamp",
        DVec2::new(0.0, 0.0),
        0.0,
    );
    if let FixtureKind::ToeClamp {
        z_reference,
        strap_height,
        stud_height_above_strap,
        ..
    } = &mut clamp.kind
    {
        *z_reference = FixtureZRef::StockTop;
        *strap_height = ParamLength::from_mm(8.0);
        *stud_height_above_strap = ParamLength::from_mm(10.0);
    }
    proj_clamp.setups[0].fixtures.push(clamp);

    let mut op_clamp = Operation::new("op_hit_clamp", "Unprotected Facing", OperationKind::Facing);
    op_clamp.tool_id = Some(tool_id.clone());
    op_clamp.preset_id = preset_id.clone();
    op_clamp.avoid.avoid_all_fixtures = false;
    op_clamp.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_clamp.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_clamp.passes.multiple_depths = false;
    proj_clamp.setups[0].operations.push(op_clamp);

    let mut cache_clamp = chip_project::ToolpathCache::new(16);
    if world.driver_kind == crate::driver::DriverKind::InProcess {
        let batch_clamp = generate_project_blocking(&mut proj_clamp, doc, &mut cache_clamp, 1);
        if !batch_clamp.is_ok() {
            return Err(StepError::Execution(format!(
                "clamp strike op generation failed: {:?}",
                batch_clamp.errors
            )));
        }
    }
    let sim_clamp = world.driver.simulate_setup(DriverSimSetupRequest::new(
        &proj_clamp,
        0,
        doc,
        1,
        &cache_clamp,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    ))?;

    // Sub-run B: Spoilboard beneath StockBottom with allowed_overcut, cut shallowly within allowance
    let mut proj_spoil = base_proj;
    let mut spoilboard = FixtureBody::default_spoilboard("fix_spoil", "MDF Spoilboard");
    spoilboard.allowed_overcut = ParamLength::from_mm(allowed_overcut);
    proj_spoil.setups[0].fixtures.push(spoilboard);

    let half_w = 0.25 * lx;
    let half_h = 0.25 * ly;
    let mut sk = SketchLayer::new("sk_thru_pocket", "Through Pocket", "setup_1");
    sk.anchor = SketchAnchor::SetupXy {
        setup_id: "setup_1".to_string(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "e_pocket".to_string(),
        name: "Through Cutout".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(closed_rect_polyline(-half_w, -half_h, half_w, half_h)),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .ok_or_else(|| StepError::Execution("spoilboard pocket sketch has no region".to_string()))?
        .id
        .clone();
    proj_spoil.sketches.push(sk);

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
    proj_spoil.setups[0].operations.push(op_spoil);

    let mut cache_spoil = chip_project::ToolpathCache::new(16);
    if world.driver_kind == crate::driver::DriverKind::InProcess {
        let batch_spoil = generate_project_blocking(&mut proj_spoil, doc, &mut cache_spoil, 1);
        if !batch_spoil.is_ok() {
            return Err(StepError::Execution(format!(
                "spoilboard overcut op generation failed: {:?}",
                batch_spoil.errors
            )));
        }
    }
    let sim_spoil = world.driver.simulate_setup(DriverSimSetupRequest::new(
        &proj_spoil,
        0,
        doc,
        1,
        &cache_spoil,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    ))?;
    world.mark_driver_exercised();

    world.sim_ext.clamp_strike_sim = Some(sim_clamp);
    world.sim_ext.spoilboard_overcut_sim = Some(sim_spoil);
    Ok(())
}

fn then_clamp_sim_reports_critical_fixture_collision(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let sim = world
        .sim_ext
        .clamp_strike_sim
        .as_ref()
        .ok_or_else(|| StepError::MissingState("clamp_strike_sim".to_string()))?;
    verify_diagnostics_have(
        &sim.diagnostics,
        SimIssueKind::FixtureCollision,
        Some(SimSeverity::CriticalError),
    )
}

fn then_spoilboard_sim_reports_no_fixture_collision(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = world
        .sim_ext
        .spoilboard_overcut_sim
        .as_ref()
        .ok_or_else(|| StepError::MissingState("spoilboard_overcut_sim".to_string()))?;
    verify_diagnostics_lack(&sim.diagnostics, SimIssueKind::FixtureCollision)
}

// ── Scenario 17: Tool Holder Collision ───────────────────────────────────────────────────────────

fn given_setup_with_short_stickout_cutter(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("holder_part_x_mm", 56.0, 74.0, 2.0);
    let ly = world.rng.f64_step("holder_part_y_mm", 46.0, 62.0, 2.0);
    let lz = world.rng.f64_step("holder_part_z_mm", 22.0, 28.0, 2.0);
    let stickout = world
        .rng
        .f64_step("holder_short_stickout_mm", 7.0, 10.0, 1.0);
    let cut_depth = stickout + world.rng.f64_step("holder_extra_depth_mm", 4.0, 7.0, 1.0);

    let (mut project, doc, step_bytes) = build_plate_project_and_doc(
        lx,
        ly,
        lz,
        2.0,
        2.0,
        "Holder Collision Sim Project",
        "bdd_holder_collision.step",
    )?;
    world.set_primary_model_bytes("bdd_holder_collision.step", step_bytes);

    let short_tool =
        make_custom_flat_endmill("tool_short_stickout", 91, 6.0, stickout.min(7.0), stickout);
    let preset_id = short_tool.presets.first().map(|p| p.id.clone());
    let tool_id = short_tool.id.clone();
    project.ensure_tool_embedded(&short_tool);

    // Narrow interior pocket surrounded by uncut stock walls so the wide collet/holder strikes the rim!
    let half_w = world
        .rng
        .f64_step("holder_pocket_half_w_mm", 7.0, 10.0, 1.0);
    let mut sk = SketchLayer::new("sk_deep_pocket", "Deep Narrow Pocket", "setup_1");
    sk.anchor = SketchAnchor::SetupXy {
        setup_id: "setup_1".to_string(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "e_deep_pocket".to_string(),
        name: "Deep Pocket".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(closed_rect_polyline(-half_w, -half_w, half_w, half_w)),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .ok_or_else(|| StepError::Execution("holder pocket sketch has no region".to_string()))?
        .id
        .clone();
    project.sketches.push(sk);

    let mut op = Operation::new("op_deep_pocket", "Deep Pocket", OperationKind::Pocket2D);
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_deep_pocket".to_string(),
        region_id: reg_id,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cut_depth);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(3.0);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.strategy = PocketStrategyKind::ContourParallel;
    }
    project.setups[0].operations.push(op);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.sim_ext.part_size_xyz_mm = [lx, ly, lz];
    Ok(())
}

fn then_sim_reports_critical_holder_collision(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    verify_diagnostics_have(
        &sim.diagnostics,
        SimIssueKind::HolderCollision,
        Some(SimSeverity::CriticalError),
    )
}

// ── Scenario 18: Flute-Reach Diagnostic ──────────────────────────────────────────────────────────

fn given_setup_with_cut_deeper_than_flute_length(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("flute_part_x_mm", 46.0, 66.0, 2.0);
    let ly = world.rng.f64_step("flute_part_y_mm", 36.0, 52.0, 2.0);
    let lz = world.rng.f64_step("flute_part_z_mm", 14.0, 20.0, 1.0);
    let flute_len = world.rng.f64_step("flute_short_len_mm", 4.0, 6.0, 0.5);
    let excess = world.rng.f64_step("flute_excess_depth_mm", 2.0, 4.0, 0.5);
    let cut_depth = flute_len + excess;
    let top_extra = cut_depth + 2.0;

    let (mut project, doc, step_bytes) = build_plate_project_and_doc(
        lx,
        ly,
        lz,
        top_extra,
        2.0,
        "Flute Reach Sim Project",
        "bdd_flute_reach.step",
    )?;
    world.set_primary_model_bytes("bdd_flute_reach.step", step_bytes);

    // Short flute length with generous stickout so shank rubs uncut stock without hitting the holder
    let short_flute_tool = make_custom_flat_endmill("tool_short_flute", 92, 6.0, flute_len, 30.0);
    let preset_id = short_flute_tool.presets.first().map(|p| p.id.clone());
    let tool_id = short_flute_tool.id.clone();
    project.ensure_tool_embedded(&short_flute_tool);

    let mut op = Operation::new(
        "op_deep_face",
        "Single-Depth Deep Cut",
        OperationKind::Facing,
    );
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cut_depth);
    op.passes.multiple_depths = false;
    project.setups[0].operations.push(op);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.sim_ext.part_size_xyz_mm = [lx, ly, lz];
    Ok(())
}

fn then_sim_reports_flute_reach_diagnostic(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    verify_diagnostics_have(&sim.diagnostics, SimIssueKind::FluteLengthExceeded, None)
}

// ── Scenario 19: Volumetric 3D Overhanging Roof Preservation ─────────────────────────────────────

fn given_setup_with_tslot_undercut_op(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("tslot_stock_x_mm", 64.0, 84.0, 4.0);
    let ly = world.rng.f64_step("tslot_stock_y_mm", 48.0, 64.0, 4.0);
    let lz = world.rng.f64_step("tslot_stock_z_mm", 22.0, 28.0, 2.0);
    // Keep physically valid neck clearance for Ø12 mm T-slot cutter (Ø5 mm neck):
    // `(0.5 * slot_width - 6.0) + 2.5 < 0.5 * throat_width` => `slot_width < throat_width + 7.0`.
    let throat_width = world.rng.f64_step("tslot_throat_mm", 8.5, 9.5, 0.5);
    let slot_width = world.rng.f64_step("tslot_width_mm", 13.5, 14.5, 0.5);
    let slot_height = world.rng.f64_step("tslot_height_mm", 5.0, 6.0, 0.5);
    let bottom_depth = world.rng.f64_step("tslot_bottom_depth_mm", 13.0, 15.0, 0.5);

    let (mut project, doc, step_bytes) = build_plate_project_and_doc(
        lx,
        ly,
        lz,
        0.0,
        0.0,
        "Volumetric Undercut Sim Project",
        "bdd_tslot_block.step",
    )?;
    world.set_primary_model_bytes("bdd_tslot_block.step", step_bytes);

    // Ensure a Ø12 mm T-slot cutter (`SlotMill`) is embedded in project tools
    let slot_tool = project
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::SlotMill { diameter_mm, .. } if (diameter_mm - 12.0).abs() <= 1.0))
        .cloned()
        .unwrap_or_else(|| Tool {
            id: ToolId("bdd_tslot_12mm".to_string()),
            tool_number: 93,
            length_offset_number: 93,
            diameter_offset_number: 93,
            name: "12mm T-Slot Cutter".to_string(),
            vendor: None,
            product_id: None,
            native_unit: DisplayUnit::Millimeter,
            spindle_direction: SpindleDirection::Cw,
            default_coolant: CoolantMode::Mist,
            stickout_length_mm: 28.0,
            geometry: CutterGeometry::SlotMill {
                diameter_mm: 12.0,
                cutting_thickness_mm: 4.0,
                corner_radius_mm: 0.2,
                neck_diameter_mm: 5.0,
                neck_length_mm: 18.0,
                overall_length_mm: 58.0,
                shank_diameter_mm: 6.0,
                flutes: 4,
            },
            presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
                id: "al6061_tslot",
                name: "Aluminum 6061 - T-Slot",
                material: "Aluminum 6061",
                diameter_mm: 12.0,
                flutes: 4,
                surface_speed_m_min: 180.0,
                chipload_mm_tooth: 0.025,
                default_stepdown_mm: 3.0,
                default_stepover_mm: 1.5,
                coolant_override: None,
            })],
        });
    let tool_id = slot_tool.id.clone();
    let preset_id = slot_tool.presets.first().map(|p| p.id.clone());
    project.ensure_tool_embedded(&slot_tool);

    // Through-stock centerline sketch running open-to-open along X (`y = 0`)
    let half_x = 0.5 * lx;
    let mut sk = SketchLayer::new("sk_tslot_center", "T-Slot Centerline", "setup_1");
    sk.anchor = SketchAnchor::SetupXy {
        setup_id: "setup_1".to_string(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "e_center".to_string(),
        name: "Through T-Slot Line".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(ArcPolyline2D {
            segments: vec![ArcSegment2D::Line {
                start: DVec2::new(-half_x, 0.0),
                end: DVec2::new(half_x, 0.0),
            }],
            closed: false,
        }),
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);

    let params = SlotUndercutParams {
        mode: SlotUndercutMode::TSlot,
        preset: SlotUndercutPreset::Custom,
        slot_width: ParamLength::from_mm(slot_width),
        throat_width: ParamLength::from_mm(throat_width),
        slot_height: ParamLength::from_mm(slot_height),
        radial_stepover: ParamLength::from_mm(1.5),
        axial_stepdown: ParamLength::from_mm(3.0),
        finish_allowance: ParamLength::from_mm(0.0),
        entry_mode: UndercutEntryMode::OpenEnd,
        entry_extension: ParamLength::from_mm(8.0),
        ..Default::default()
    };

    let mut op = Operation::new("op_tslot", "T-Slot Undercut", OperationKind::SlotUndercut);
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections.push(GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_tslot_center".to_string(),
        entity_id: "e_center".to_string(),
        reverse: false,
        side_flip: false,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -bottom_depth);
    op.strategy = Some(StrategyParams::SlotUndercut(params));
    project.setups[0].operations.push(op);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.sim_ext.part_size_xyz_mm = [lx, ly, lz];
    world.sim_ext.undercut_throat_width_mm = throat_width;
    world.sim_ext.undercut_slot_width_mm = slot_width;
    world.sim_ext.undercut_bottom_z_wcs = -bottom_depth;
    world.sim_ext.undercut_slot_height_mm = slot_height;
    Ok(())
}

fn when_run_volumetric_stock_simulation(world: &mut BddWorld) -> Result<(), StepError> {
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

    let probe_rays = if world.cam_bounds_mig.lollipop_wall_len_x_mm > 0.0 {
        let mid_x = 0.5 * world.cam_bounds_mig.lollipop_wall_len_x_mm;
        vec![(DVec3::new(mid_x, -100.0, 18.0), DVec3::Y)]
    } else {
        let wing_y =
            0.25 * (world.sim_ext.undercut_throat_width_mm + world.sim_ext.undercut_slot_width_mm);
        vec![
            (DVec3::new(0.0, wing_y, -100.0), DVec3::Z),
            (DVec3::new(0.0, -wing_y, -100.0), DVec3::Z),
            (DVec3::new(-8.0, wing_y, -100.0), DVec3::Z),
            (DVec3::new(8.0, -wing_y, -100.0), DVec3::Z),
        ]
    };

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
    req.probe_rays = probe_rays;

    let sim = world.driver.simulate_setup(req)?;
    world.mark_driver_exercised();
    world.driver_sim_results = vec![sim];
    Ok(())
}

/// Verifies `td` contains removed material inside the undercut wing cavity while preserving
/// an intact overhanging roof above it (`>= 2` Z-ray solid spans at the wing coordinates).
/// Exposed publicly for negative unit tests.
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

fn then_volumetric_sim_preserves_overhanging_roof(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    if sim.removed_volume_mm3 <= 10.0 {
        return Err(StepError::Assertion(format!(
            "volumetric simulation removed negligible undercut material ({:.2} mm³)",
            sim.removed_volume_mm3
        )));
    }
    let cavity_bottom = world.sim_ext.undercut_bottom_z_wcs;
    let cavity_top = cavity_bottom + world.sim_ext.undercut_slot_height_mm;

    if let Some(full) = sim.full_result.as_ref() {
        let td = full.as_tridexel().ok_or_else(|| {
            StepError::Assertion(
                "volumetric simulation did not produce a volumetric 3D stock".to_string(),
            )
        })?;
        let wing_y =
            0.25 * (world.sim_ext.undercut_throat_width_mm + world.sim_ext.undercut_slot_width_mm);
        let sample_pts = vec![
            DVec2::new(0.0, wing_y),
            DVec2::new(0.0, -wing_y),
            DVec2::new(-8.0, wing_y),
            DVec2::new(8.0, -wing_y),
        ];
        return verify_tridexel_preserves_overhanging_roof(
            td,
            &sample_pts,
            cavity_bottom,
            cavity_top,
        );
    }

    if sim.stock_kind != "tri_dexel" {
        return Err(StepError::Assertion(format!(
            "volumetric simulation did not produce a TriDexel stock (got '{}')",
            sim.stock_kind
        )));
    }
    let verified_overhang_rays =
        sim.ray_probes
            .iter()
            .filter(|probe| {
                let has_floor = probe
                    .spans
                    .iter()
                    .any(|s| s.exit_wcs[2] <= cavity_bottom + 1.0);
                let has_roof = probe.spans.iter().any(|s| {
                    s.entry_wcs[2] >= cavity_top - 1.0 && s.exit_wcs[2] > cavity_top + 0.5
                });
                probe.spans.len() >= 2 && has_floor && has_roof
            })
            .count();
    if verified_overhang_rays == 0 {
        return Err(StepError::Assertion(format!(
            "volumetric stock did not preserve an overhanging roof above the undercut cavity at any of {} wing sample rays (cavity Z in [{cavity_bottom:.2}, {cavity_top:.2}]): {:?}",
            sim.ray_probes.len(),
            sim.ray_probes
        )));
    }
    Ok(())
}

// ── Scenario 20: 4th-Axis Rotary Simulation & Chuck Collisions ───────────────────────────────────

fn given_rotary_setup_with_cylindrical_stock_and_chuck(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let lx = world.rng.f64_step("rotsim_part_x_mm", 40.0, 56.0, 4.0);
    let ly = world.rng.f64_step("rotsim_part_y_mm", 14.0, 20.0, 2.0);
    let lz = world.rng.f64_step("rotsim_part_z_mm", 14.0, 20.0, 2.0);
    let chuck_len = world.rng.f64_step("rotsim_chuck_len_mm", 18.0, 26.0, 2.0);
    let chuck_dia = world.rng.f64_step("rotsim_chuck_dia_mm", 60.0, 76.0, 4.0);

    let step =
        build_parametric_plate_step("bdd_rotary_sim.step", [lx, ly, lz], 0.0, &[], &[], false)?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_rotary_sim.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load rotary sim STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let mut project = ProjectDocument::new("4th-Axis Rotary Sim Project");
    project
        .models
        .push(ModelEntry::new("part_rot", "bdd_rotary_sim.step", &sha));
    let starter = default_starter_tool_library();
    for t in &starter.tools {
        project.ensure_tool_embedded(t);
    }

    let stock_dia = (ly.hypot(lz) + 12.0).ceil();
    let stock_len = lx + 12.0;

    let setup = &mut project.setups[0];
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: chip_cam::StockAxis::X,
        diameter: ParamLength::from_mm(stock_dia),
        length: ParamLength::from_mm(stock_len),
        axial_top_offset: ParamLength::from_mm(6.0),
    };
    setup.rotary = RotaryConfig {
        mode: RotaryDriveMode::TwoLinearPlusRotary,
        axis: RotaryAxisKind::XAxis,
        direction: RotaryDirection::RightHandCcw,
        axis_letter_override: None,
        center_offset_wcs: [ParamLength::from_mm(0.0), ParamLength::from_mm(0.0)],
        clearance_radial_offset: ParamLength::from_mm(10.0),
        chuck_end_positive: false,
        chuck_length: ParamLength::from_mm(chuck_len),
        chuck_diameter: ParamLength::from_mm(chuck_dia),
        unwind_mode: chip_cam::RotaryUnwindMode::ContinuousMultiTurn,
    };

    let ball_id = find_ball_endmill_id(&project)?;
    let preset_id = project
        .tool(&ball_id)
        .and_then(|t| t.presets.first().map(|p| p.id.clone()));

    let params = Rotary2LinearParams {
        pattern: RotaryPatternMode::ContinuousSpiral,
        stepover: ParamLength::from_mm(2.0),
        axial_sample_step: ParamLength::from_mm(0.25),
        angular_sample_deg: 1.5,
        ..Default::default()
    };

    let mut op = Operation::new(
        "op_rot_surf",
        "Rotary 2-Linear Surface",
        OperationKind::Rotary2Linear,
    );
    op.tool_id = Some(ball_id);
    op.preset_id = preset_id;
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 0.0);
    op.passes.multiple_depths = false;
    op.strategy = Some(StrategyParams::Rotary2Linear(params));
    project.setups[0].operations.push(op);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("bdd_rotary_sim.step", step.into_bytes());
    world.sim_ext.part_size_xyz_mm = [lx, ly, lz];
    Ok(())
}

fn when_run_rotary_valid_and_chuck_collision_sims(world: &mut BddWorld) -> Result<(), StepError> {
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

    // Sub-run A: Generate & simulate the valid Rotary2Linear operation
    if world.driver_kind == crate::driver::DriverKind::InProcess {
        let batch = generate_project_blocking(
            &mut project,
            doc,
            &mut world.toolpath_cache,
            world.cad_revision,
        );
        if !batch.is_ok() {
            return Err(StepError::Execution(format!(
                "valid rotary toolpath generation failed: {:?}",
                batch.errors
            )));
        }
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

    // Sub-run B: Simulate a rotary move intentionally entering the rotary chuck keep-out zone
    let resolved = project.setups[0]
        .resolve_with_sketches(doc, &project.sketches, project.display_units)
        .map_err(|e| StepError::Execution(format!("resolve rotary setup failed: {e}")))?;
    let rot = resolved.rotary.ok_or_else(|| {
        StepError::Execution("rotary config missing on resolved setup".to_string())
    })?;
    let ball_id = find_ball_endmill_id(&project)?;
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

    world.project = Some(project);
    world.sim_ext.rotary_valid_sim = Some(valid_sim);
    world.sim_ext.rotary_chuck_sim = Some(chuck_sim);
    Ok(())
}

fn then_valid_rotary_sim_removes_material_cleanly(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = world
        .sim_ext
        .rotary_valid_sim
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_valid_sim".to_string()))?;
    if !sim.is_cylindrical() {
        return Err(StepError::Assertion(
            "4th-axis rotary simulation did not use rotary cylindrical stock".to_string(),
        ));
    }
    if sim.removed_volume_mm3 <= 10.0
        || sim.remaining_stock_volume_mm3 >= sim.initial_stock_volume_mm3 - 10.0
    {
        return Err(StepError::Assertion(format!(
            "valid rotary simulation removed negligible material: initial={:.1}, remaining={:.1}, removed={:.1} mm³",
            sim.initial_stock_volume_mm3, sim.remaining_stock_volume_mm3, sim.removed_volume_mm3
        )));
    }
    verify_diagnostics_lack(&sim.diagnostics, SimIssueKind::HolderCollision)
}

fn then_rotary_chuck_sim_reports_critical_collision(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = world
        .sim_ext
        .rotary_chuck_sim
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_chuck_sim".to_string()))?;
    if !sim.is_cylindrical() {
        return Err(StepError::Assertion(
            "rotary chuck test did not use rotary cylindrical stock".to_string(),
        ));
    }
    verify_diagnostics_have(
        &sim.diagnostics,
        SimIssueKind::HolderCollision,
        Some(SimSeverity::CriticalError),
    )
}

// ── Scenario 21: Metrology & Smooth Visual Preview Independence ──────────────────────────────────

fn given_setup_with_part_in_larger_stock_and_facing(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("metro_part_x_mm", 44.0, 66.0, 2.0);
    let ly = world.rng.f64_step("metro_part_y_mm", 34.0, 52.0, 2.0);
    let lz = world.rng.f64_step("metro_part_z_mm", 10.0, 16.0, 1.0);
    let top_extra = world.rng.f64_step("metro_top_extra_mm", 1.5, 3.0, 0.5);
    let xy_margin = world.rng.f64_step("metro_xy_margin_mm", 2.0, 4.0, 0.5);

    let (mut project, doc, step_bytes) = build_plate_project_and_doc(
        lx,
        ly,
        lz,
        top_extra,
        xy_margin,
        "Simulation Metrology Project",
        "bdd_metrology_part.step",
    )?;
    world.set_primary_model_bytes("bdd_metrology_part.step", step_bytes);
    let tool_id = find_flat_endmill_id(&project)?;
    let preset_id = project
        .tool(&tool_id)
        .and_then(|t| t.presets.first().map(|p| p.id.clone()));

    let mut op = Operation::new("op_face_metro", "Face To Part Top", OperationKind::Facing);
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.passes.multiple_depths = false;
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    project.setups[0].operations.push(op);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.sim_ext.part_size_xyz_mm = [lx, ly, lz];
    Ok(())
}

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

fn verify_driver_sim_finite_metrology(sim: &DriverSimResult) -> Result<(), StepError> {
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

fn then_sim_reports_finite_metrology(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    verify_driver_sim_finite_metrology(sim)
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

        let vol_after = sim.final_stock.compute_volume_mm3();
        let rep_after = sim.compute_error_report_at_tolerance(0.05).ok_or_else(|| {
            StepError::Assertion("missing post-preview StockErrorReport".to_string())
        })?;

        return verify_metrology_invariant(vol_before, vol_after, &rep_before, &rep_after);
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
    if !preview.metrology_invariant || preview.volume_delta_mm3 > 1e-9 {
        return Err(StepError::Assertion(format!(
            "smooth visual preview violated metrology invariance: invariant={}, volume_delta={:.9}",
            preview.metrology_invariant, preview.volume_delta_mm3
        )));
    }
    Ok(())
}

// ── Unit & Negative Assertion Tests (Rule 4) ─────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use chip_cam::{FixedBoxXyAlign, FixedBoxZAlign, Setup, WorkOffsetSlot};
    use chip_math::Aabb3;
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
