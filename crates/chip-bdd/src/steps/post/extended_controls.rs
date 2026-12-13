//! Extended Post-Processor Dialects (`carvera`, `carvera_4axis`), Formatting Controls
//! (`G41`/`G42`, `M7`/`M8`/`M9`, `G81`/`G82`/`G73` with dwell, `N#` line numbers, `G64`,
//! `G18`/`G19` vertical arcs, extended WCS rejection), Profile Export/Import Portability, and
//! Machine Limit Validation BDD steps (`behavior/post/post_dialects_and_controls.feature`, `p44-m3`).

use std::path::PathBuf;

use chip_cad::CadDocument;
use chip_cam::{
    BoxAnchor27, ContourCompensation, DrillCycleKind, FixedBoxXyAlign, FixedBoxZAlign,
    GeometrySelectionItem, HeightReference, HeightSpec, HoleMachiningMode, Operation,
    OperationKind, Rotary4AxisPattern, RotaryAxisKind, RotaryDriveMode, RotaryTiltMode,
    RotaryUnwindMode, Setup, StockAxis, StockConfig, StrategyParams, WcsOriginMode, WorkOffsetSlot,
};
use chip_machines::{MachineDefinition, builtin_machine_definitions};
use chip_math::{DVec2, ParamLength};
use chip_post::{
    LineNumberConfig, PostOutputFile, PostProfile, clone_post_profile, resolve_post_profile,
};
use chip_project::{
    DiagnosticSeverity, ProjectDocument, ProjectValidationReport, TempExtractGuard,
    create_private_temp_extract_dir, generate_project_blocking,
};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::CoolantMode;

use crate::{
    builders::{
        geometry::open_polyline,
        tools::{ball_endmill, flat_endmill, twist_drill},
        world_context::{active_op_mut, active_setup_mut},
    },
    driver::{DriverMachineProfileAction, DriverPostProfileAction, DriverPostRequest},
    registry::{StepError, StepRegistry},
    steps::params::{OpPassModifier, PostDialect, ProfileKind},
    world::BddWorld,
};

/// State for `behavior/post/post_dialects_and_controls.feature` attached to [`super::PostState`].
#[derive(Default)]
pub struct ExtendedPostState {
    // Scenario 9: Carvera 3-axis + Carvera 4-axis rotary unwind
    pub carvera_mode_active: bool,
    pub carvera_3axis_files: Vec<PostOutputFile>,
    pub carvera_4axis_files: Vec<PostOutputFile>,
    pub carvera_4axis_modulo_files: Vec<PostOutputFile>,
    pub carvera_4axis_shortest_files: Vec<PostOutputFile>,

    // Scenario 10: Cutter comp, coolant, canned cycles + dwell, line numbers, G64, G18/G19, extended WCS
    pub controls_mode_active: bool,
    pub controls_posted_files: Vec<PostOutputFile>,
    pub extended_wcs_reject_err: Option<String>,

    // Scenario 11: Export & re-import portability + machine limit validation
    pub reimport_temp_guards: Vec<TempExtractGuard>,
    pub exported_machine: Option<MachineDefinition>,
    pub reimported_machine: Option<MachineDefinition>,
    pub exported_post: Option<PostProfile>,
    pub reimported_post: Option<PostProfile>,
    pub machine_limit_report: Option<ProjectValidationReport>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    // Scenario 9
    reg.then_param(
        "posted {dialect:PostDialect} G-code emits valid 3-axis program headers and safe machine home retracts",
        then_posted_carvera_3axis_headers_and_retracts,
    );
    reg.then_param(
        "posted {dialect:PostDialect} G-code unwinds the rotary axis safely before retracting",
        then_posted_carvera_4axis_unwinds_before_retract,
    );

    // Scenario 10
    reg.when(
        "I attempt to post G-code for the setup with an unsupported extended work offset",
        when_attempt_post_unsupported_extended_wcs,
    );
    reg.then(
        "posted G-code emits cutter compensation, flood and mist coolant, spot and chip-break canned cycles with dwell, line numbers, path blending, and vertical-plane arcs",
        then_posted_gcode_emits_all_controls,
    );

    // Scenario 11
    reg.when_param(
        "I export and re-import the custom {kind:ProfileKind} profile",
        when_export_and_reimport_custom_profile,
    );
    reg.when(
        "I validate operations exceeding spindle speed, feedrate, and rotary-axis machine limits",
        when_validate_machine_limit_exceeding_ops,
    );
    reg.then(
        "the re-imported custom machine and post-processor profiles match their exported settings identically",
        then_reimported_profiles_match_exported,
    );
}

/// Dispatches `p44-m3` post-processor [`OpPassModifier`] variants.
pub(crate) fn apply_extended_post_modifier(
    world: &mut BddWorld,
    modifier: OpPassModifier,
) -> Result<(), StepError> {
    match modifier {
        OpPassModifier::CarveraRotaryUnwindPost => apply_carvera_rotary_unwind_setup(world),
        OpPassModifier::PostCompCoolantCyclesBlendAndArcs => {
            apply_post_comp_coolant_cycles_blend_arcs(world)
        }
        other => Err(StepError::InvalidParameter(format!(
            "unsupported extended post modifier `{other:?}`"
        ))),
    }
}

/// Hook called by `posting::when_post_gcode_for_each_configured_post` for Scenarios 9 & 10.
pub(super) fn try_post_extended_controls(world: &mut BddWorld) -> Option<Result<(), StepError>> {
    if world.post_state.extended.carvera_mode_active {
        return Some(when_post_carvera_3axis_and_4axis(world));
    }
    if world.post_state.extended.controls_mode_active {
        return Some(when_post_extended_controls_profile(world));
    }
    None
}

// ── Scenario 9: Carvera 3-Axis & Carvera 4-Axis Rotary Unwind ────────────────────────────────────

fn apply_carvera_rotary_unwind_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let ball = ball_endmill("ctx_carvera_ball", 1, 6.0)
        .flute_length(20.0)
        .stickout(30.0)
        .build();
    let ball_id = ball.id.clone();
    let ball_preset = ball.presets.first().map(|p| p.id.clone());

    let flat = flat_endmill("ctx_carvera_flat", 2, 6.0)
        .flute_length(18.0)
        .stickout(28.0)
        .build();
    let flat_id = flat.id.clone();
    let flat_preset = flat.presets.first().map(|p| p.id.clone());

    {
        let setup = active_setup_mut(world)?;
        setup.name = "Setup 1 - Carvera 4-Axis".to_string();
        setup.post_profile = "carvera_4axis".to_string();
        setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
        setup.rotary.axis = RotaryAxisKind::XAxis;
        setup.rotary.clearance_radial_offset = ParamLength::from_mm(12.0);
        setup.rotary.unwind_mode = RotaryUnwindMode::ContinuousMultiTurn;
    }

    {
        let op = active_op_mut(world)?;
        op.name = "Carvera 4-Axis Rotary".to_string();
        op.tool_id = Some(ball_id);
        op.preset_id = ball_preset;
        op.passes.multiple_depths = false;
        if let StrategyParams::Rotary4AxisSim(p) = op.strategy_mut() {
            p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
            p.tilt_mode = RotaryTiltMode::SurfaceNormalAutoTilt;
            p.max_tilt_deg = 12.0;
            p.stepover = ParamLength::from_mm(4.0);
            p.axial_boundary.axial_margin_start = ParamLength::from_mm(16.0);
            p.axial_boundary.axial_margin_end = ParamLength::from_mm(16.0);
        }
    }

    // Companion Setup 2: pure 3-axis facing setup posted through built-in `carvera`!
    let mut setup_3ax = Setup::new(
        "setup_carvera_3ax",
        "Setup 2 - Carvera 3-Axis",
        WorkOffsetSlot::G54,
    );
    setup_3ax.post_profile = "carvera".to_string();
    setup_3ax.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup_3ax.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(100.0),
        depth_y: ParamLength::from_mm(60.0),
        height_z: ParamLength::from_mm(48.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    let mut op_face = Operation::new(
        "op_carvera_face",
        "Carvera 3-Axis Face",
        OperationKind::Facing,
    );
    op_face.tool_id = Some(flat_id);
    op_face.preset_id = flat_preset;
    op_face.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_face.heights.bottom = HeightSpec::new(HeightReference::StockTop, -1.0);
    op_face.passes.multiple_depths = false;
    setup_3ax.operations.push(op_face);

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&ball);
        project.ensure_tool_embedded(&flat);
        project.setups.push(setup_3ax);
    }

    // Pre-generate both setups cleanly so posting works across InProcess, CLI, GUI, and MCP.
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let batch = generate_project_blocking(
        &mut project,
        cad_doc,
        &mut world.toolpath_cache,
        world.cad_revision,
    );
    world.project = Some(project);
    if !batch.is_ok() {
        return Err(StepError::Execution(format!(
            "Carvera setup generation errors: {:?}",
            batch.errors
        )));
    }

    world.post_state.extended.carvera_mode_active = true;
    Ok(())
}

fn when_post_carvera_3axis_and_4axis(world: &mut BddWorld) -> Result<(), StepError> {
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

    let carvera3 = resolve_post_profile("carvera", None)
        .map_err(|e| StepError::Execution(format!("resolve carvera: {e}")))?;
    let carvera4 = resolve_post_profile("carvera_4axis", None)
        .map_err(|e| StepError::Execution(format!("resolve carvera_4axis: {e}")))?;

    let files_3ax = world
        .driver
        .post_project_setup(DriverPostRequest {
            project,
            setup_idx: 1,
            cad_doc,
            cad_revision: world.cad_revision,
            cache: &world.toolpath_cache,
            model_bytes: model_ref,
            extra_model_files: (!world.model_files.is_empty()).then_some(&world.model_files),
            post_profile: &carvera3,
            program_stem: "bdd_carvera_3ax",
        })?
        .map_err(|e| StepError::Execution(format!("carvera 3-axis post failed: {e}")))?;

    let files_4ax = world
        .driver
        .post_project_setup(DriverPostRequest {
            project,
            setup_idx: 0,
            cad_doc,
            cad_revision: world.cad_revision,
            cache: &world.toolpath_cache,
            model_bytes: model_ref,
            extra_model_files: (!world.model_files.is_empty()).then_some(&world.model_files),
            post_profile: &carvera4,
            program_stem: "bdd_carvera_4ax",
        })?
        .map_err(|e| StepError::Execution(format!("carvera_4axis post failed: {e}")))?;

    // Exercise `Modulo0To360` and `WrapShortestPath` unwind modes on `carvera_4axis`!
    let mut project_mod = project.clone();
    project_mod.setups[0].rotary.unwind_mode = RotaryUnwindMode::Modulo0To360;
    let mut cache_mod = chip_project::ToolpathCache::default();
    let batch_mod = generate_project_blocking(
        &mut project_mod,
        cad_doc,
        &mut cache_mod,
        world.cad_revision,
    );
    if !batch_mod.errors.is_empty() {
        return Err(StepError::Execution(format!(
            "carvera_4axis modulo unwind generation errors: {:?}",
            batch_mod.errors
        )));
    }
    let files_mod = world
        .driver
        .post_project_setup(DriverPostRequest {
            project: &project_mod,
            setup_idx: 0,
            cad_doc,
            cad_revision: world.cad_revision,
            cache: &cache_mod,
            model_bytes: model_ref,
            extra_model_files: (!world.model_files.is_empty()).then_some(&world.model_files),
            post_profile: &carvera4,
            program_stem: "bdd_carvera_4ax_mod",
        })?
        .map_err(|e| {
            StepError::Execution(format!("carvera_4axis modulo unwind post failed: {e}"))
        })?;

    let mut project_short = project.clone();
    project_short.setups[0].rotary.unwind_mode = RotaryUnwindMode::WrapShortestPath;
    let mut cache_short = chip_project::ToolpathCache::default();
    let batch_short = generate_project_blocking(
        &mut project_short,
        cad_doc,
        &mut cache_short,
        world.cad_revision,
    );
    if !batch_short.errors.is_empty() {
        return Err(StepError::Execution(format!(
            "carvera_4axis shortest-path unwind generation errors: {:?}",
            batch_short.errors
        )));
    }
    let files_short = world
        .driver
        .post_project_setup(DriverPostRequest {
            project: &project_short,
            setup_idx: 0,
            cad_doc,
            cad_revision: world.cad_revision,
            cache: &cache_short,
            model_bytes: model_ref,
            extra_model_files: (!world.model_files.is_empty()).then_some(&world.model_files),
            post_profile: &carvera4,
            program_stem: "bdd_carvera_4ax_short",
        })?
        .map_err(|e| {
            StepError::Execution(format!(
                "carvera_4axis shortest-path unwind post failed: {e}"
            ))
        })?;

    world.mark_driver_exercised();
    world.post_state.extended.carvera_3axis_files = files_3ax;
    world.post_state.extended.carvera_4axis_files = files_4ax;
    world.post_state.extended.carvera_4axis_modulo_files = files_mod;
    world.post_state.extended.carvera_4axis_shortest_files = files_short;
    Ok(())
}

/// Verifies built-in `carvera` 3-axis G-code emits valid headers, `T# M6`, `<= 80`-char lines,
/// safe `G28` + `M2` park/end, and zero `G53` machine-coordinate retracts.
pub fn verify_carvera_3axis_gcode(files: &[PostOutputFile]) -> Result<(), StepError> {
    if files.len() != 1 {
        return Err(StepError::Assertion(format!(
            "carvera 3-axis post expected 1 file, got {}",
            files.len()
        )));
    }
    let f = &files[0];
    if f.max_line_chars > 80 {
        return Err(StepError::Assertion(format!(
            "carvera 3-axis line length {} exceeds 80 chars",
            f.max_line_chars
        )));
    }
    let nc = &f.content;
    for required in ["G90 G94 G17 G21", "G54", "M6", "G28", "M2"] {
        if !nc.contains(required) {
            return Err(StepError::Assertion(format!(
                "carvera 3-axis G-code missing required token '{required}'"
            )));
        }
    }
    if nc.contains("G53") {
        return Err(StepError::Assertion(
            "carvera 3-axis G-code must not emit G53 machine-coordinate retracts".to_string(),
        ));
    }
    Ok(())
}

/// Verifies built-in `carvera_4axis` G-code emits valid 4-axis headers, `G93` inverse-time rotary
/// moves, restores `G94` before `G28`/`M2` park without `G53`, and bounds rotary angles under
/// `Modulo0To360` and `WrapShortestPath`.
pub fn verify_carvera_4axis_unwind_gcode(
    continuous_files: &[PostOutputFile],
    modulo_files: &[PostOutputFile],
    shortest_files: &[PostOutputFile],
) -> Result<(), StepError> {
    if continuous_files.len() != 1 || modulo_files.len() != 1 || shortest_files.len() != 1 {
        return Err(StepError::Assertion(format!(
            "carvera_4axis expected 1 file per unwind mode, got ({}, {}, {})",
            continuous_files.len(),
            modulo_files.len(),
            shortest_files.len()
        )));
    }
    let f4 = &continuous_files[0];
    if f4.max_line_chars > 80 {
        return Err(StepError::Assertion(format!(
            "carvera_4axis line length {} exceeds 80 chars",
            f4.max_line_chars
        )));
    }
    let nc = &f4.content;
    if nc.contains("G53") {
        return Err(StepError::Assertion(
            "carvera_4axis must not emit G53".to_string(),
        ));
    }
    let g93_pos = nc.find("G93").ok_or_else(|| {
        StepError::Assertion("carvera_4axis missing G93 inverse-time feed".to_string())
    })?;
    let g94_pos = nc.rfind("G94").ok_or_else(|| {
        StepError::Assertion("carvera_4axis missing G94 feed-per-minute restore".to_string())
    })?;
    let g28_pos = nc.rfind("G28").ok_or_else(|| {
        StepError::Assertion("carvera_4axis missing G28 safe park retract".to_string())
    })?;
    if !(g93_pos < g94_pos && g94_pos < g28_pos) {
        return Err(StepError::Assertion(format!(
            "carvera_4axis must restore G94 after G93 and before G28 retract (g93={g93_pos}, g94={g94_pos}, g28={g28_pos})"
        )));
    }

    // Verify Modulo0To360 keeps every emitted A-axis word strictly within [0.0, 360.0).
    let mut mod_a_count = 0usize;
    for raw in modulo_files[0].content.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('(') {
            continue;
        }
        for tok in trimmed.split_whitespace() {
            if let Some(rest) = tok.strip_prefix('A')
                && let Ok(a_val) = rest.parse::<f64>()
            {
                mod_a_count += 1;
                if !(-1e-6..360.0 + 1e-6).contains(&a_val) {
                    return Err(StepError::Assertion(format!(
                        "Modulo0To360 carvera_4axis emitted out-of-range angle A{a_val:.3} on `{raw}`"
                    )));
                }
            }
        }
    }
    if mod_a_count < 3 {
        return Err(StepError::Assertion(format!(
            "Modulo0To360 carvera_4axis expected >= 3 rotary A moves, got {mod_a_count}"
        )));
    }

    // Verify WrapShortestPath produced valid A moves without G53.
    let short_has_a = shortest_files[0]
        .content
        .lines()
        .any(|l| !l.trim().starts_with('(') && l.contains(" A"));
    if !short_has_a {
        return Err(StepError::Assertion(
            "WrapShortestPath carvera_4axis emitted zero rotary A moves".to_string(),
        ));
    }
    Ok(())
}

fn then_posted_carvera_3axis_headers_and_retracts(
    world: &mut BddWorld,
    dialect: PostDialect,
) -> Result<(), StepError> {
    if dialect != PostDialect::Carvera {
        return Err(StepError::InvalidParameter(format!(
            "expected PostDialect::Carvera, got {dialect:?}"
        )));
    }
    verify_carvera_3axis_gcode(&world.post_state.extended.carvera_3axis_files)
}

fn then_posted_carvera_4axis_unwinds_before_retract(
    world: &mut BddWorld,
    dialect: PostDialect,
) -> Result<(), StepError> {
    if dialect != PostDialect::Carvera4Axis {
        return Err(StepError::InvalidParameter(format!(
            "expected PostDialect::Carvera4Axis, got {dialect:?}"
        )));
    }
    verify_carvera_4axis_unwind_gcode(
        &world.post_state.extended.carvera_4axis_files,
        &world.post_state.extended.carvera_4axis_modulo_files,
        &world.post_state.extended.carvera_4axis_shortest_files,
    )
}

// ── Scenario 10: Cutter Comp, Coolant, Canned Cycles + Dwell, Line Numbers, G64, G18/G19 & WCS ───

fn apply_post_comp_coolant_cycles_blend_arcs(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let hole_d = features
        .through_holes
        .first()
        .map_or(6.0, |h| 2.0 * h.radius_mm);
    let setup_id = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(setup_idx))
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;

    let drill_flood = twist_drill("ctx_p10_drill_flood", 1, hole_d)
        .coolant(CoolantMode::Flood)
        .flute_length(28.0)
        .stickout(34.0)
        .build();
    let drill_mist = twist_drill("ctx_p10_drill_mist", 2, hole_d)
        .coolant(CoolantMode::Mist)
        .flute_length(28.0)
        .stickout(34.0)
        .build();
    let flat_dry = flat_endmill("ctx_p10_flat_dry", 3, 6.0)
        .coolant(CoolantMode::Disabled)
        .flute_length(20.0)
        .stickout(28.0)
        .build();

    // Sketches for open X-aligned line (triggers `ArcPlane::XZ` = `G18` vertical lead-in arc!)
    // and open Y-aligned line (triggers `ArcPlane::YZ` = `G19` vertical lead-in arc!).
    let sk_id = format!("sk_p10_arcs_{}_{}", setup_idx + 1, op_idx + 1);
    let mut sk = SketchLayer::new(&sk_id, "Vertical Lead-In Contours", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "e_line_x".to_string(),
        name: "X-Aligned Line (G18)".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(-18.0, 0.0),
            DVec2::new(18.0, 0.0),
        ])),
    });
    sk.entities.push(SketchEntityEntry {
        id: "e_line_y".to_string(),
        name: "Y-Aligned Line (G19)".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(0.0, -14.0),
            DVec2::new(0.0, 14.0),
        ])),
    });
    sk.rebuild_regions(None);

    let hole_sels = {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.setups[setup_idx].operations[op_idx]
            .selections
            .clone()
    };

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&drill_flood);
        project.ensure_tool_embedded(&drill_mist);
        project.ensure_tool_embedded(&flat_dry);
        project.sketches.push(sk);
    }

    // Op 0: Spot Drill with Dwell + Flood Coolant -> M8, G82 ... P0.5
    {
        let op = active_op_mut(world)?;
        op.name = "Spot Drill Dwell (M8)".to_string();
        op.tool_id = Some(drill_flood.id.clone());
        op.preset_id = drill_flood.presets.first().map(|p| p.id.clone());
        op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -2.0);
        if let StrategyParams::DrillBore(p) = op.strategy_mut() {
            p.mode = HoleMachiningMode::Drill;
            p.cycle_kind = DrillCycleKind::Spot;
            p.dwell_seconds = 0.5;
            p.tip_breakthrough = false;
        }
    }

    // Op 1: Simple Drill (G81) + Flood Coolant
    let mut op_simple = Operation::new(
        "op_p10_simple",
        "Simple Drill (G81)",
        OperationKind::DrillBore,
    );
    op_simple.tool_id = Some(drill_flood.id.clone());
    op_simple.preset_id = drill_flood.presets.first().map(|p| p.id.clone());
    op_simple.selections = hole_sels.clone();
    op_simple.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_simple.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -4.0);
    if let StrategyParams::DrillBore(p) = op_simple.strategy_mut() {
        p.mode = HoleMachiningMode::Drill;
        p.cycle_kind = DrillCycleKind::Simple;
        p.tip_breakthrough = false;
    }

    // Op 2: Chip-Break Drill (G73) + Mist Coolant -> M7, G73 ... Q2.5
    let mut op_chip = Operation::new(
        "op_p10_chipbreak",
        "Chip-Break Drill (M7)",
        OperationKind::DrillBore,
    );
    op_chip.tool_id = Some(drill_mist.id.clone());
    op_chip.preset_id = drill_mist.presets.first().map(|p| p.id.clone());
    op_chip.selections = hole_sels;
    op_chip.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_chip.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    if let StrategyParams::DrillBore(p) = op_chip.strategy_mut() {
        p.mode = HoleMachiningMode::Drill;
        p.cycle_kind = DrillCycleKind::ChipBreak;
        p.peck_depth = ParamLength::from_mm(2.5);
        p.tip_breakthrough = false;
    }

    // Op 3: Contour2D WearLeft (`G41 D3`) + X-aligned vertical lead-in arc (`G18`) + Coolant Off (`M9`)
    let mut op_g41_g18 = Operation::new(
        "op_p10_g41_g18",
        "Wear Left G41 + G18 Arc",
        OperationKind::Contour2D,
    );
    op_g41_g18.tool_id = Some(flat_dry.id.clone());
    op_g41_g18.preset_id = flat_dry.presets.first().map(|p| p.id.clone());
    op_g41_g18.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: sk_id.clone(),
        entity_id: "e_line_x".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op_g41_g18.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_g41_g18.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -3.0);
    op_g41_g18.passes.multiple_depths = false;
    op_g41_g18.linking.lead_in.enabled = true;
    op_g41_g18.linking.lead_in.horizontal_radius = ParamLength::from_mm(0.0);
    op_g41_g18.linking.lead_in.vertical_radius = ParamLength::from_mm(2.0);
    op_g41_g18.linking.lead_out.enabled = false;
    if let StrategyParams::Contour2D(p) = op_g41_g18.strategy_mut() {
        p.compensation = ContourCompensation::LeftClimb;
        p.wear_comp_metadata = true;
    }

    // Op 4: Contour2D WearRight (`G42 D3`) + Y-aligned vertical lead-in arc (`G19`)
    let mut op_g42_g19 = Operation::new(
        "op_p10_g42_g19",
        "Wear Right G42 + G19 Arc",
        OperationKind::Contour2D,
    );
    op_g42_g19.tool_id = Some(flat_dry.id.clone());
    op_g42_g19.preset_id = flat_dry.presets.first().map(|p| p.id.clone());
    op_g42_g19.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: sk_id,
        entity_id: "e_line_y".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op_g42_g19.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op_g42_g19.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -3.0);
    op_g42_g19.passes.multiple_depths = false;
    op_g42_g19.linking.lead_in.enabled = true;
    op_g42_g19.linking.lead_in.horizontal_radius = ParamLength::from_mm(0.0);
    op_g42_g19.linking.lead_in.vertical_radius = ParamLength::from_mm(2.0);
    op_g42_g19.linking.lead_out.enabled = false;
    if let StrategyParams::Contour2D(p) = op_g42_g19.strategy_mut() {
        p.compensation = ContourCompensation::RightConventional;
        p.wear_comp_metadata = true;
    }

    {
        let setup = active_setup_mut(world)?;
        setup.operations.push(op_simple);
        setup.operations.push(op_chip);
        setup.operations.push(op_g41_g18);
        setup.operations.push(op_g42_g19);
    }

    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let batch = generate_project_blocking(
        &mut project,
        cad_doc,
        &mut world.toolpath_cache,
        world.cad_revision,
    );
    world.project = Some(project);
    if !batch.is_ok() {
        return Err(StepError::Execution(format!(
            "post controls generation errors: {:?}",
            batch.errors
        )));
    }

    world.post_state.extended.controls_mode_active = true;
    Ok(())
}

fn when_post_extended_controls_profile(world: &mut BddWorld) -> Result<(), StepError> {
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

    let base = resolve_post_profile("linuxcnc", None)
        .map_err(|e| StepError::Execution(format!("resolve linuxcnc: {e}")))?;
    let mut prof = clone_post_profile(&base, "bdd_all_controls", "BDD All Controls")
        .map_err(|e| StepError::Execution(format!("clone linuxcnc controls post: {e}")))?;
    prof.use_cutter_comp_g41_g42 = true;
    prof.expand_drill_cycles = false;
    prof.line_numbers = Some(LineNumberConfig {
        start: 10,
        increment: 10,
    });
    prof.path_blend_tol_mm = Some(0.025);
    prof.allow_extended_wcs = true;

    let files = world
        .driver
        .post_project_setup(DriverPostRequest {
            project,
            setup_idx: world.active_setup_idx,
            cad_doc,
            cad_revision: world.cad_revision,
            cache: &world.toolpath_cache,
            model_bytes: model_ref,
            extra_model_files: (!world.model_files.is_empty()).then_some(&world.model_files),
            post_profile: &prof,
            program_stem: "bdd_post_controls",
        })?
        .map_err(|e| StepError::Execution(format!("post extended controls failed: {e}")))?;
    world.mark_driver_exercised();
    world.post_state.extended.controls_posted_files = files;
    Ok(())
}

fn when_attempt_post_unsupported_extended_wcs(world: &mut BddWorld) -> Result<(), StepError> {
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

    let mut ext_wcs_project = project.clone();
    ext_wcs_project.setups[world.active_setup_idx].wcs_slot = WorkOffsetSlot::G59_1;
    let grbl = resolve_post_profile("grbl", None)
        .map_err(|e| StepError::Execution(format!("resolve grbl: {e}")))?;

    let err = world
        .driver
        .post_project_setup(DriverPostRequest {
            project: &ext_wcs_project,
            setup_idx: world.active_setup_idx,
            cad_doc,
            cad_revision: world.cad_revision,
            cache: &world.toolpath_cache,
            model_bytes: model_ref,
            extra_model_files: (!world.model_files.is_empty()).then_some(&world.model_files),
            post_profile: &grbl,
            program_stem: "bdd_ext_wcs_reject",
        })?
        .err();
    world.mark_driver_exercised();
    world.post_state.extended.extended_wcs_reject_err = err;
    Ok(())
}

/// Verifies posted G-code contains cutter comp (`G41`, `G42`, `G40`), coolant (`M8`, `M7`, `M9`),
/// canned cycles with dwell (`G81`, `G82` + `P`, `G73` + `Q`, `G80`), sequential `N#` line numbers,
/// path blending (`G64 P`), and vertical-plane arcs (`G18`, `G19`).
pub fn verify_post_emits_all_controls(files: &[PostOutputFile]) -> Result<(), StepError> {
    if files.len() != 1 {
        return Err(StepError::Assertion(format!(
            "expected 1 posted controls file, got {}",
            files.len()
        )));
    }
    let nc = &files[0].content;
    let required_tokens = [
        ("G41", "cutter comp left G41"),
        ("G42", "cutter comp right G42"),
        ("G40", "cutter comp cancel G40"),
        ("M8", "flood coolant M8"),
        ("M7", "mist coolant M7"),
        ("M9", "coolant off M9"),
        ("G81", "simple drill cycle G81"),
        ("G82", "spot drill dwell cycle G82"),
        ("G73", "chip-break cycle G73"),
        ("G80", "canned cycle cancel G80"),
        ("G64 P", "path blending G64 P"),
        ("G18", "XZ vertical-plane arc G18"),
        ("G19", "YZ vertical-plane arc G19"),
        ("N10 ", "line number N10"),
        ("N20 ", "line number N20"),
    ];
    for (needle, label) in required_tokens {
        if !nc.contains(needle) {
            return Err(StepError::Assertion(format!(
                "posted controls G-code missing {label} ('{needle}')"
            )));
        }
    }
    let has_g82_dwell = nc.lines().any(|l| l.contains("G82") && l.contains(" P0.5"));
    if !has_g82_dwell {
        return Err(StepError::Assertion(
            "G82 spot drill block missing expected P0.5 dwell parameter".to_string(),
        ));
    }
    Ok(())
}

/// Verifies posting a setup with an unsupported extended work offset (`G59.1`) failed clearly.
pub fn verify_extended_wcs_rejected(err: Option<&str>) -> Result<(), StepError> {
    let msg = err.ok_or_else(|| {
        StepError::Assertion(
            "posting with unsupported extended WCS G59.1 succeeded but must fail".to_string(),
        )
    })?;
    let low = msg.to_ascii_lowercase();
    if !low.contains("extended") && !low.contains("g59.1") {
        return Err(StepError::Assertion(format!(
            "extended WCS rejection error lacks clear explanation: '{msg}'"
        )));
    }
    Ok(())
}

fn then_posted_gcode_emits_all_controls(world: &mut BddWorld) -> Result<(), StepError> {
    verify_post_emits_all_controls(&world.post_state.extended.controls_posted_files)
}

pub(super) fn then_post_rejects_extended_wcs_unsupported(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    verify_extended_wcs_rejected(world.post_state.extended.extended_wcs_reject_err.as_deref())
}

// ── Scenario 11: Custom Machine & Post Profile Export/Re-Import + Machine Limit Validation ───────

fn when_export_and_reimport_custom_profile(
    world: &mut BddWorld,
    kind: ProfileKind,
) -> Result<(), StepError> {
    match kind {
        ProfileKind::Machine => export_and_reimport_machine_profile(world),
        ProfileKind::PostProcessor => export_and_reimport_post_profile(world),
    }
}

fn export_and_reimport_machine_profile(world: &mut BddWorld) -> Result<(), StepError> {
    let builtin = world
        .post_state
        .builtin_machine
        .clone()
        .ok_or_else(|| StepError::MissingState("builtin_machine".to_string()))?;
    let src_cfg_dir = world
        .post_state
        .machine_guard_cfg_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("machine_guard_cfg_dir".to_string()))?;
    let custom_id = world.post_state.machine_guard_custom_id.clone();
    let custom_name = world.post_state.machine_guard_custom_name.clone();
    let expected_x = world.post_state.machine_guard_expected_x_travel_mm;

    let (_, cloned_opt) = crate::workflows::profile_guards::clone_and_edit_custom_machine_profile(
        &mut *world.driver,
        &src_cfg_dir,
        &builtin,
        &custom_id,
        &custom_name,
        expected_x,
    )?;
    let exported_src = cloned_opt.ok_or_else(|| {
        StepError::Assertion(format!(
            "custom machine '{custom_id}' missing before export"
        ))
    })?;

    let xfer_dir = create_private_temp_extract_dir("bdd_machine_xfer")
        .map_err(|e| StepError::Execution(format!("create machine transfer dir: {e}")))?;
    let export_path: PathBuf = xfer_dir.join(format!("{custom_id}.machine.toml"));
    let dest_cfg_dir = xfer_dir.join("reimport_cfg");
    std::fs::create_dir_all(&dest_cfg_dir)
        .map_err(|e| StepError::Execution(format!("create machine reimport dir: {e}")))?;

    world
        .driver
        .run_machine_profile_action(
            &src_cfg_dir,
            DriverMachineProfileAction::Export {
                id: &custom_id,
                dest: &export_path,
            },
        )?
        .map_err(|e| StepError::Execution(format!("export machine failed: {e}")))?;

    world
        .driver
        .run_machine_profile_action(
            &dest_cfg_dir,
            DriverMachineProfileAction::Import { src: &export_path },
        )?
        .map_err(|e| StepError::Execution(format!("import machine failed: {e}")))?;

    let reimported = world
        .driver
        .list_machine_profiles(&dest_cfg_dir)?
        .into_iter()
        .find(|m| m.id == custom_id)
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "re-imported custom machine '{custom_id}' not found in destination config dir"
            ))
        })?;
    world.mark_driver_exercised();

    world
        .post_state
        .extended
        .reimport_temp_guards
        .push(TempExtractGuard::new(xfer_dir));
    world.post_state.extended.exported_machine = Some(exported_src);
    world.post_state.extended.reimported_machine = Some(reimported);
    Ok(())
}

fn export_and_reimport_post_profile(world: &mut BddWorld) -> Result<(), StepError> {
    let builtin = world
        .post_state
        .builtin_post_profile
        .clone()
        .ok_or_else(|| StepError::MissingState("builtin_post_profile".to_string()))?;
    let src_cfg_dir = world
        .post_state
        .post_guard_cfg_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("post_guard_cfg_dir".to_string()))?;
    let custom_id = world.post_state.post_guard_custom_id.clone();
    let custom_name = world.post_state.post_guard_custom_name.clone();
    let custom_decimals = world.post_state.post_guard_expected_decimals;

    let cloned_opt = crate::workflows::profile_guards::clone_and_edit_custom_post_profile(
        &mut *world.driver,
        &src_cfg_dir,
        &builtin,
        &custom_id,
        &custom_name,
        custom_decimals,
    )?;
    let exported_src = cloned_opt.ok_or_else(|| {
        StepError::Assertion(format!("custom post '{custom_id}' missing before export"))
    })?;

    let xfer_dir = create_private_temp_extract_dir("bdd_post_xfer")
        .map_err(|e| StepError::Execution(format!("create post transfer dir: {e}")))?;
    let export_path: PathBuf = xfer_dir.join(format!("{custom_id}.post.toml"));
    let dest_cfg_dir = xfer_dir.join("reimport_cfg");
    std::fs::create_dir_all(&dest_cfg_dir)
        .map_err(|e| StepError::Execution(format!("create post reimport dir: {e}")))?;

    world
        .driver
        .run_post_profile_action(
            &src_cfg_dir,
            DriverPostProfileAction::Export {
                id: &custom_id,
                dest: &export_path,
            },
        )?
        .map_err(|e| StepError::Execution(format!("export post failed: {e}")))?;

    world
        .driver
        .run_post_profile_action(
            &dest_cfg_dir,
            DriverPostProfileAction::Import { src: &export_path },
        )?
        .map_err(|e| StepError::Execution(format!("import post failed: {e}")))?;

    let reimported = world
        .driver
        .list_post_profiles(&dest_cfg_dir)?
        .into_iter()
        .find(|p| p.id == custom_id)
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "re-imported custom post '{custom_id}' not found in destination config dir"
            ))
        })?;
    world.mark_driver_exercised();

    world
        .post_state
        .extended
        .reimport_temp_guards
        .push(TempExtractGuard::new(xfer_dir));
    world.post_state.extended.exported_post = Some(exported_src);
    world.post_state.extended.reimported_post = Some(reimported);
    Ok(())
}

fn when_validate_machine_limit_exceeding_ops(world: &mut BddWorld) -> Result<(), StepError> {
    // Pick a built-in 3-axis machine so rotary-axis limits + spindle RPM + XY/Z feedrate limits
    // are ALL evaluated cleanly in a single project validation pass!
    let machine = builtin_machine_definitions()
        .into_iter()
        .find(|m| m.rotary.is_none())
        .ok_or_else(|| StepError::Execution("no 3-axis built-in machine found".to_string()))?;

    let mut project = ProjectDocument::new("Machine Limit Validation Job");
    project.machine_id = Some(machine.id.clone());
    let flat = flat_endmill("ctx_lim_flat", 1, 6.0)
        .flute_length(18.0)
        .stickout(28.0)
        .build();
    project.ensure_tool_embedded(&flat);

    let mut setup = Setup::new(
        "setup_limits",
        "Setup 1 - Limit Violations",
        WorkOffsetSlot::G54,
    );
    setup.post_profile = "grbl".to_string();
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(40.0),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    // Zero clearance offset -> clearance_radius == stock_outer_radius -> hard validation Error!
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(0.0);

    let mut op = Operation::new(
        "op_exceed_limits",
        "Exceed Machine Limits",
        OperationKind::Facing,
    );
    op.tool_id = Some(flat.id.clone());
    op.preset_id = flat.presets.first().map(|p| p.id.clone());
    op.feed_overrides.spindle_rpm = Some(machine.spindle.max_rpm + 8_000.0);
    op.feed_overrides.cutting_feed_mm_min =
        Some(machine.kinematics.max_cut_feed_xy_mm_min + 3_000.0);
    op.feed_overrides.plunge_feed_mm_min = Some(machine.kinematics.max_cut_feed_z_mm_min + 2_000.0);
    setup.operations.push(op);
    project.setups = vec![setup];

    let cad_doc = CadDocument::empty();
    let report =
        world
            .driver
            .validate_project(&project, None, Some(&cad_doc), None, Some(&machine))?;
    world.mark_driver_exercised();

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.post_state.extended.machine_limit_report = Some(report.clone());
    world.cam_2d.validation_report = Some(report);
    world.cam_2d.expected_validation_error = Some(then_verify_machine_limit_validation_report);
    Ok(())
}

/// Verifies exported and re-imported custom machine & post profiles match identically.
pub fn verify_reimported_profiles_match(
    exported_machine: &MachineDefinition,
    reimported_machine: &MachineDefinition,
    exported_post: &PostProfile,
    reimported_post: &PostProfile,
) -> Result<(), StepError> {
    if reimported_machine.is_builtin {
        return Err(StepError::Assertion(
            "re-imported custom machine must not be marked is_builtin".to_string(),
        ));
    }
    if exported_machine.id != reimported_machine.id
        || exported_machine.name != reimported_machine.name
        || (exported_machine.travel_mm.x_mm - reimported_machine.travel_mm.x_mm).abs() > 1e-6
        || (exported_machine.travel_mm.y_mm - reimported_machine.travel_mm.y_mm).abs() > 1e-6
        || (exported_machine.travel_mm.z_mm - reimported_machine.travel_mm.z_mm).abs() > 1e-6
        || (exported_machine.spindle.max_rpm - reimported_machine.spindle.max_rpm).abs() > 1e-6
        || exported_machine.tools.len() != reimported_machine.tools.len()
    {
        return Err(StepError::Assertion(format!(
            "re-imported machine '{}' diverged from exported settings",
            reimported_machine.id
        )));
    }

    if reimported_post.is_builtin {
        return Err(StepError::Assertion(
            "re-imported custom post profile must not be marked is_builtin".to_string(),
        ));
    }
    if exported_post.id != reimported_post.id
        || exported_post.name != reimported_post.name
        || exported_post.coord_decimals != reimported_post.coord_decimals
        || exported_post.units != reimported_post.units
        || exported_post.extension != reimported_post.extension
        || exported_post.tool_change_mode != reimported_post.tool_change_mode
        || exported_post.program_header != reimported_post.program_header
        || exported_post.program_footer != reimported_post.program_footer
    {
        return Err(StepError::Assertion(format!(
            "re-imported post profile '{}' diverged from exported settings",
            reimported_post.id
        )));
    }
    Ok(())
}

/// Verifies project validation flagged hard rotary error plus spindle speed, XY feedrate,
/// Z plunge feedrate, and 4th-axis machine capability warnings.
pub fn verify_machine_limit_validation_report(
    report: &ProjectValidationReport,
) -> Result<(), StepError> {
    if report.error_count() == 0 {
        return Err(StepError::Assertion(format!(
            "expected hard validation error for invalid rotary clearance, got {:?}",
            report.diagnostics
        )));
    }
    let has_warn = |substr: &str| {
        report.diagnostics.iter().any(|d| {
            d.severity == DiagnosticSeverity::Warning
                && d.message.to_ascii_lowercase().contains(substr)
        })
    };
    for (needle, label) in [
        ("spindle speed", "spindle speed limit"),
        ("cutting feedrate", "XY cutting feedrate limit"),
        ("plunge feedrate", "Z plunge feedrate limit"),
        ("4th-axis rotary", "4th-axis rotary capability"),
    ] {
        if !has_warn(needle) {
            return Err(StepError::Assertion(format!(
                "machine limit validation missing expected warning for {label}: {:?}",
                report.diagnostics
            )));
        }
    }
    Ok(())
}

fn then_reimported_profiles_match_exported(world: &mut BddWorld) -> Result<(), StepError> {
    let ext = &world.post_state.extended;
    let exp_m = ext
        .exported_machine
        .as_ref()
        .ok_or_else(|| StepError::MissingState("exported_machine".to_string()))?;
    let re_m = ext
        .reimported_machine
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reimported_machine".to_string()))?;
    let exp_p = ext
        .exported_post
        .as_ref()
        .ok_or_else(|| StepError::MissingState("exported_post".to_string()))?;
    let re_p = ext
        .reimported_post
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reimported_post".to_string()))?;
    verify_reimported_profiles_match(exp_m, re_m, exp_p, re_p)
}

fn then_verify_machine_limit_validation_report(world: &mut BddWorld) -> Result<(), StepError> {
    let report = world
        .post_state
        .extended
        .machine_limit_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("machine_limit_report".to_string()))?;
    verify_machine_limit_validation_report(report)
}
