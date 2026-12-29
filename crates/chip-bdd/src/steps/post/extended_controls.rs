//! Extended Post-Processor Dialects (`carvera`, `carvera_4axis`), Formatting Controls
//! (`G41`/`G42`, `M7`/`M8`/`M9`, `G81`/`G82`/`G73` with dwell, `N#` line numbers, `G64`,
//! `G18`/`G19` vertical arcs, extended WCS rejection), Profile Export/Import Portability, and
//! Machine Limit Validation BDD steps (`behavior/post/post_dialects_and_controls.feature`, `p44-m3`).

use std::path::PathBuf;

use chip_cad::CadDocument;
use chip_cam::{
    BoxAnchor27, ContourCompensation, DrillCycleKind, GeometrySelectionItem, HeightReference,
    HeightSpec, HoleMachiningMode, Operation, OperationKind, Rotary4AxisPattern, RotaryAxisKind,
    RotaryDriveMode, RotaryTiltMode, Setup, StockAxis, StockConfig, StrategyParams, WcsOriginMode,
    WorkOffsetSlot,
};
use chip_machines::{MachineDefinition, builtin_machine_definitions};
use chip_math::{DVec2, ParamLength};
use chip_post::{
    LineNumberConfig, PostOutputFile, PostProfile, clone_post_profile, resolve_post_profile,
};
use chip_project::{
    DiagnosticSeverity, ProjectDocument, ProjectValidationReport, TempExtractGuard,
    create_private_temp_extract_dir,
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
    steps::params::{MachineLimitViolation, PostDialect, ProfileKind, RotaryUnwindChoice},
    world::BddWorld,
};

/// State for `behavior/post/post_dialects_and_controls.feature` attached to [`super::PostState`].
#[derive(Default)]
pub struct ExtendedPostState {
    // Formatting controls + extended WCS rejection
    pub controls_posted_files: Vec<PostOutputFile>,
    pub extended_wcs_reject_err: Option<String>,

    // Profile export & re-import portability
    pub reimport_temp_guards: Vec<TempExtractGuard>,
    pub exported_machine: Option<MachineDefinition>,
    pub reimported_machine: Option<MachineDefinition>,
    pub exported_post: Option<PostProfile>,
    pub reimported_post: Option<PostProfile>,
}

impl ExtendedPostState {
    #[must_use]
    pub fn clone_pure_snapshot(&self) -> Option<Self> {
        if !self.reimport_temp_guards.is_empty() {
            return None;
        }
        Some(Self {
            controls_posted_files: self.controls_posted_files.clone(),
            extended_wcs_reject_err: self.extended_wcs_reject_err.clone(),
            reimport_temp_guards: Vec::new(),
            exported_machine: self.exported_machine.clone(),
            reimported_machine: self.reimported_machine.clone(),
            exported_post: self.exported_post.clone(),
            reimported_post: self.reimported_post.clone(),
        })
    }
}

pub(super) fn register(reg: &mut StepRegistry) {
    // Carvera 3-axis & 4-axis explicit rotary unwind setup + assertions (M9)
    reg.given_param(
        "the setup uses the {dialect:PostDialect} post-processor profile",
        given_setup_uses_post_profile,
    );
    reg.given_template(
        "the setup uses the {dialect:PostDialect} post-processor profile with {mode:RotaryUnwindChoice} rotary unwind",
        |world, args| {
            let dialect: PostDialect = args.param("dialect")?;
            let mode: RotaryUnwindChoice = args.param("mode")?;
            given_setup_uses_rotary_post_profile_with_unwind(world, dialect, mode)
        },
    );
    reg.then_param(
        "posted {dialect:PostDialect} G-code emits valid 3-axis program headers and safe machine home retracts",
        then_posted_carvera_3axis_headers_and_retracts,
    );
    reg.then_template(
        "posted {dialect:PostDialect} G-code satisfies {mode:RotaryUnwindChoice} rotary unwind rules",
        |world, args| {
            let dialect: PostDialect = args.param("dialect")?;
            let mode: RotaryUnwindChoice = args.param("mode")?;
            then_posted_carvera_4axis_satisfies_unwind_mode(world, dialect, mode)
        },
    );

    // Formatting controls + extended WCS rejection (M1, M8)
    reg.given(
        "wear-compensated 2D contour operations with XZ and YZ vertical lead-in arcs",
        given_wear_comp_vertical_arc_contour_ops,
    );
    reg.given(
        "flood-cooled spot-dwell, simple, and mist-cooled chip-break drilling operations",
        given_coolant_and_canned_cycle_drilling_ops,
    );
    reg.when(
        "I post G-code for the setup with custom formatting controls",
        when_post_extended_controls_profile,
    );
    reg.when(
        "I attempt to post G-code for the setup with an unsupported extended work offset",
        when_attempt_post_unsupported_extended_wcs,
    );
    reg.then(
        "posted G-code emits G41 and G42 cutter compensation with G40 cancel",
        then_posted_gcode_emits_cutter_comp,
    );
    reg.then(
        "posted G-code emits G18 and G19 vertical-plane arcs",
        then_posted_gcode_emits_vertical_arcs,
    );
    reg.then(
        "posted G-code emits M8 flood, M7 mist, and M9 coolant-off",
        then_posted_gcode_emits_coolant,
    );
    reg.then(
        "posted G-code emits G81, G82 dwell, G73 chip-break, and G80 cancel",
        then_posted_gcode_emits_canned_cycles,
    );
    reg.then(
        "posted G-code emits sequential N10 and N20 line numbers",
        then_posted_gcode_emits_line_numbers,
    );
    reg.then(
        "posted G-code emits G64 path blending tolerance",
        then_posted_gcode_emits_path_blending,
    );

    // Profile export/import portability + machine limit validation (L3)
    reg.given_param(
        "a 3-axis machine project with a {violation:MachineLimitViolation} configuration",
        given_3axis_machine_limit_violation_project,
    );
    reg.when_param(
        "I export and re-import the custom {kind:ProfileKind} profile",
        when_export_and_reimport_custom_profile,
    );
    reg.then_param(
        "the re-imported custom {kind:ProfileKind} profile matches its exported settings identically",
        then_reimported_profile_matches_exported,
    );
    reg.then_param(
        "project validation reports a {violation:MachineLimitViolation} diagnostic",
        then_verify_machine_limit_violation_report,
    );
}

// ── Carvera 3-Axis & Carvera 4-Axis Explicit Rotary Unwind (`M9`) ────────────────────────────────

fn given_setup_uses_post_profile(
    world: &mut BddWorld,
    dialect: PostDialect,
) -> Result<(), StepError> {
    let mut setup = active_setup_mut(world)?;
    setup.post_profile = dialect.profile_id().to_string();
    Ok(())
}

fn given_setup_uses_rotary_post_profile_with_unwind(
    world: &mut BddWorld,
    dialect: PostDialect,
    mode: RotaryUnwindChoice,
) -> Result<(), StepError> {
    let ball = ball_endmill("ctx_carvera_ball", 1, 6.0)
        .flute_length(20.0)
        .stickout(30.0)
        .build();
    let ball_id = ball.id.clone();
    let ball_preset = ball.presets.first().map(|p| p.id.clone());

    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&ball);
    }

    {
        let mut setup = active_setup_mut(world)?;
        setup.name = "Setup 1 - Carvera 4-Axis".to_string();
        setup.post_profile = dialect.profile_id().to_string();
        setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
        setup.rotary.axis = RotaryAxisKind::XAxis;
        setup.rotary.clearance_radial_offset = ParamLength::from_mm(12.0);
        setup.rotary.unwind_mode = mode.to_unwind_mode();
    }

    {
        let mut op = active_op_mut(world)?;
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

/// Verifies built-in `carvera_4axis` G-code satisfies the safety and rotary-angle contract for the
/// explicitly configured [`RotaryUnwindChoice`] (`continuous`, `modulo-0-to-360`, or
/// `wrap-shortest-path`).
pub fn verify_carvera_4axis_unwind_mode_gcode(
    files: &[PostOutputFile],
    mode: RotaryUnwindChoice,
) -> Result<(), StepError> {
    if files.len() != 1 {
        return Err(StepError::Assertion(format!(
            "carvera_4axis expected 1 posted file for {mode:?}, got {}",
            files.len()
        )));
    }
    let f4 = &files[0];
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

    let mut a_angles = Vec::new();
    for raw in nc.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('(') {
            continue;
        }
        for tok in trimmed.split_whitespace() {
            if let Some(rest) = tok.strip_prefix('A')
                && let Ok(a_val) = rest.parse::<f64>()
            {
                a_angles.push((a_val, raw));
            }
        }
    }

    match mode {
        RotaryUnwindChoice::Continuous => {
            if a_angles.is_empty() {
                return Err(StepError::Assertion(
                    "continuous carvera_4axis emitted zero rotary A moves".to_string(),
                ));
            }
        }
        RotaryUnwindChoice::Modulo0To360 => {
            if a_angles.len() < 3 {
                return Err(StepError::Assertion(format!(
                    "modulo-0-to-360 carvera_4axis expected >= 3 rotary A moves, got {}",
                    a_angles.len()
                )));
            }
            for &(a_val, raw) in &a_angles {
                if !(-1e-6..360.0 + 1e-6).contains(&a_val) {
                    return Err(StepError::Assertion(format!(
                        "modulo-0-to-360 carvera_4axis emitted out-of-range angle A{a_val:.3} on `{raw}`"
                    )));
                }
            }
        }
        RotaryUnwindChoice::WrapShortestPath => {
            if a_angles.is_empty() {
                return Err(StepError::Assertion(
                    "wrap-shortest-path carvera_4axis emitted zero rotary A moves".to_string(),
                ));
            }
        }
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
    verify_carvera_3axis_gcode(&world.posted_files)
}

fn then_posted_carvera_4axis_satisfies_unwind_mode(
    world: &mut BddWorld,
    dialect: PostDialect,
    mode: RotaryUnwindChoice,
) -> Result<(), StepError> {
    if dialect != PostDialect::Carvera4Axis {
        return Err(StepError::InvalidParameter(format!(
            "expected PostDialect::Carvera4Axis, got {dialect:?}"
        )));
    }
    verify_carvera_4axis_unwind_mode_gcode(&world.posted_files, mode)
}

// ── Cutter Comp, Coolant, Canned Cycles + Dwell, Line Numbers, G64, G18/G19 & WCS ───────────────

fn given_wear_comp_vertical_arc_contour_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let setup_id = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;

    let flat_dry = flat_endmill("ctx_p10_flat_dry", 3, 6.0)
        .coolant(CoolantMode::Disabled)
        .flute_length(20.0)
        .stickout(28.0)
        .build();

    let sk_id = format!("sk_p10_arcs_{}", setup_idx + 1);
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

    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&flat_dry);
        project.sketches.push(sk);
    }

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

    let new_op_idx = {
        let mut setup = active_setup_mut(world)?;
        setup.operations.push(op_g41_g18);
        setup.operations.push(op_g42_g19);
        setup.operations.len().saturating_sub(1)
    };
    world.cursor.active_op_idx = Some(new_op_idx);
    Ok(())
}

fn given_coolant_and_canned_cycle_drilling_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let hole_d = features
        .through_holes
        .first()
        .map_or(6.0, |h| 2.0 * h.radius_mm);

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

    let hole_sels = {
        let project = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.setups[setup_idx].operations[op_idx]
            .selections
            .clone()
    };

    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&drill_flood);
        project.ensure_tool_embedded(&drill_mist);
    }

    // Op 0: Spot Drill with Dwell + Flood Coolant -> M8, G82 ... P0.5
    {
        let mut op = active_op_mut(world)?;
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

    let mut setup = active_setup_mut(world)?;
    setup.operations.push(op_simple);
    setup.operations.push(op_chip);
    Ok(())
}

fn when_post_extended_controls_profile(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .cloned()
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
            project: &project,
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
        .project_doc()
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

/// Verifies posted G-code contains cutter comp (`G41`, `G42`, `G40`).
pub fn verify_post_emits_cutter_comp(files: &[PostOutputFile]) -> Result<(), StepError> {
    if files.len() != 1 {
        return Err(StepError::Assertion(format!(
            "expected 1 posted controls file, got {}",
            files.len()
        )));
    }
    let nc = &files[0].content;
    for (needle, label) in [
        ("G41", "cutter comp left G41"),
        ("G42", "cutter comp right G42"),
        ("G40", "cutter comp cancel G40"),
    ] {
        if !nc.contains(needle) {
            return Err(StepError::Assertion(format!(
                "posted controls G-code missing {label} ('{needle}')"
            )));
        }
    }
    Ok(())
}

/// Verifies posted G-code contains vertical-plane arcs (`G18`, `G19`).
pub fn verify_post_emits_vertical_arcs(files: &[PostOutputFile]) -> Result<(), StepError> {
    if files.len() != 1 {
        return Err(StepError::Assertion(format!(
            "expected 1 posted controls file, got {}",
            files.len()
        )));
    }
    let nc = &files[0].content;
    for (needle, label) in [
        ("G18", "XZ vertical-plane arc G18"),
        ("G19", "YZ vertical-plane arc G19"),
    ] {
        if !nc.contains(needle) {
            return Err(StepError::Assertion(format!(
                "posted controls G-code missing {label} ('{needle}')"
            )));
        }
    }
    Ok(())
}

/// Verifies posted G-code contains cutter comp (`G41`, `G42`, `G40`) and vertical-plane arcs
/// (`G18`, `G19`).
#[cfg(test)]
pub fn verify_post_emits_cutter_comp_and_vertical_arcs(
    files: &[PostOutputFile],
) -> Result<(), StepError> {
    verify_post_emits_cutter_comp(files)?;
    verify_post_emits_vertical_arcs(files)
}

/// Verifies posted G-code contains coolant (`M8`, `M7`, `M9`).
pub fn verify_post_emits_coolant(files: &[PostOutputFile]) -> Result<(), StepError> {
    if files.len() != 1 {
        return Err(StepError::Assertion(format!(
            "expected 1 posted controls file, got {}",
            files.len()
        )));
    }
    let nc = &files[0].content;
    for (needle, label) in [
        ("M8", "flood coolant M8"),
        ("M7", "mist coolant M7"),
        ("M9", "coolant off M9"),
    ] {
        if !nc.contains(needle) {
            return Err(StepError::Assertion(format!(
                "posted controls G-code missing {label} ('{needle}')"
            )));
        }
    }
    Ok(())
}

/// Verifies posted G-code contains canned drill cycles with dwell (`G81`, `G82` + `P0.5`, `G73`, `G80`).
pub fn verify_post_emits_canned_cycles(files: &[PostOutputFile]) -> Result<(), StepError> {
    if files.len() != 1 {
        return Err(StepError::Assertion(format!(
            "expected 1 posted controls file, got {}",
            files.len()
        )));
    }
    let nc = &files[0].content;
    for (needle, label) in [
        ("G81", "simple drill cycle G81"),
        ("G82", "spot drill dwell cycle G82"),
        ("G73", "chip-break cycle G73"),
        ("G80", "canned cycle cancel G80"),
    ] {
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

/// Verifies posted G-code contains coolant (`M8`, `M7`, `M9`) and canned drill cycles with dwell
/// (`G81`, `G82` + `P0.5`, `G73`, `G80`).
#[cfg(test)]
pub fn verify_post_emits_coolant_and_canned_cycles(
    files: &[PostOutputFile],
) -> Result<(), StepError> {
    verify_post_emits_coolant(files)?;
    verify_post_emits_canned_cycles(files)
}

/// Verifies posted G-code contains sequential `N10`/`N20` line numbers.
pub fn verify_post_emits_line_numbers(files: &[PostOutputFile]) -> Result<(), StepError> {
    if files.len() != 1 {
        return Err(StepError::Assertion(format!(
            "expected 1 posted controls file, got {}",
            files.len()
        )));
    }
    let nc = &files[0].content;
    for (needle, label) in [("N10 ", "line number N10"), ("N20 ", "line number N20")] {
        if !nc.contains(needle) {
            return Err(StepError::Assertion(format!(
                "posted controls G-code missing {label} ('{needle}')"
            )));
        }
    }
    Ok(())
}

/// Verifies posted G-code contains `G64 P` path blending tolerance.
pub fn verify_post_emits_path_blending(files: &[PostOutputFile]) -> Result<(), StepError> {
    if files.len() != 1 {
        return Err(StepError::Assertion(format!(
            "expected 1 posted controls file, got {}",
            files.len()
        )));
    }
    let nc = &files[0].content;
    if !nc.contains("G64 P") {
        return Err(StepError::Assertion(
            "posted controls G-code missing path blending G64 P ('G64 P')".to_string(),
        ));
    }
    Ok(())
}

/// Verifies posted G-code contains sequential `N10`/`N20` line numbers and `G64 P` path blending.
#[cfg(test)]
pub fn verify_post_emits_line_numbers_and_path_blending(
    files: &[PostOutputFile],
) -> Result<(), StepError> {
    verify_post_emits_line_numbers(files)?;
    verify_post_emits_path_blending(files)
}

/// Verifies posted G-code contains all formatting controls (kept for `p44_m3_negative_tests`).
#[cfg(test)]
pub fn verify_post_emits_all_controls(files: &[PostOutputFile]) -> Result<(), StepError> {
    verify_post_emits_cutter_comp_and_vertical_arcs(files)?;
    verify_post_emits_coolant_and_canned_cycles(files)?;
    verify_post_emits_line_numbers_and_path_blending(files)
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

fn then_posted_gcode_emits_cutter_comp(world: &mut BddWorld) -> Result<(), StepError> {
    verify_post_emits_cutter_comp(&world.post_state.extended.controls_posted_files)
}

fn then_posted_gcode_emits_vertical_arcs(world: &mut BddWorld) -> Result<(), StepError> {
    verify_post_emits_vertical_arcs(&world.post_state.extended.controls_posted_files)
}

fn then_posted_gcode_emits_coolant(world: &mut BddWorld) -> Result<(), StepError> {
    verify_post_emits_coolant(&world.post_state.extended.controls_posted_files)
}

fn then_posted_gcode_emits_canned_cycles(world: &mut BddWorld) -> Result<(), StepError> {
    verify_post_emits_canned_cycles(&world.post_state.extended.controls_posted_files)
}

fn then_posted_gcode_emits_line_numbers(world: &mut BddWorld) -> Result<(), StepError> {
    verify_post_emits_line_numbers(&world.post_state.extended.controls_posted_files)
}

fn then_posted_gcode_emits_path_blending(world: &mut BddWorld) -> Result<(), StepError> {
    verify_post_emits_path_blending(&world.post_state.extended.controls_posted_files)
}

pub(super) fn then_post_rejects_extended_wcs_unsupported(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    verify_extended_wcs_rejected(world.post_state.extended.extended_wcs_reject_err.as_deref())
}

// ── Custom Machine & Post Profile Export/Re-Import + Machine Limit Validation ───────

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

fn given_3axis_machine_limit_violation_project(
    world: &mut BddWorld,
    violation: MachineLimitViolation,
) -> Result<(), StepError> {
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
        "Setup 1 - Limit Violation",
        WorkOffsetSlot::G54,
    );
    setup.post_profile = "grbl".to_string();
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };

    let mut op = Operation::new(
        "op_exceed_limits",
        "Exceed Machine Limits",
        OperationKind::Facing,
    );
    op.tool_id = Some(flat.id.clone());
    op.preset_id = flat.presets.first().map(|p| p.id.clone());

    match violation {
        MachineLimitViolation::SpindleRpmExceedsMax => {
            setup.stock = crate::steps::common::fixed_box_stock(80.0, 60.0, 20.0);
            op.feed_overrides.spindle_rpm = Some(machine.spindle.max_rpm + 8_000.0);
        }
        MachineLimitViolation::FeedrateExceedsMax => {
            setup.stock = crate::steps::common::fixed_box_stock(80.0, 60.0, 20.0);
            op.feed_overrides.cutting_feed_mm_min =
                Some(machine.kinematics.max_cut_feed_xy_mm_min + 3_000.0);
            op.feed_overrides.plunge_feed_mm_min =
                Some(machine.kinematics.max_cut_feed_z_mm_min + 2_000.0);
        }
        MachineLimitViolation::RotaryOpOn3AxisMachine => {
            setup.stock = StockConfig::FixedCylinder {
                axis: StockAxis::X,
                diameter: ParamLength::from_mm(40.0),
                length: ParamLength::from_mm(80.0),
                axial_top_offset: ParamLength::from_mm(0.0),
            };
            setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
            setup.rotary.axis = RotaryAxisKind::XAxis;
            setup.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);
        }
        MachineLimitViolation::ZeroRotaryClearance => {
            setup.stock = StockConfig::FixedCylinder {
                axis: StockAxis::X,
                diameter: ParamLength::from_mm(40.0),
                length: ParamLength::from_mm(80.0),
                axial_top_offset: ParamLength::from_mm(0.0),
            };
            setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
            setup.rotary.axis = RotaryAxisKind::XAxis;
            setup.rotary.clearance_radial_offset = ParamLength::from_mm(0.0);
        }
    }

    setup.operations.push(op);
    project.setups = vec![setup];

    world.install_project(project);
    world.cad_doc = Some(CadDocument::empty());
    world.primary_model_bytes = None;
    Ok(())
}

/// Verifies exported and re-imported custom machine profile matches identically.
pub fn verify_reimported_machine_profile_matches(
    exported_machine: &MachineDefinition,
    reimported_machine: &MachineDefinition,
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
    Ok(())
}

/// Verifies exported and re-imported custom post-processor profile matches identically.
pub fn verify_reimported_post_profile_matches(
    exported_post: &PostProfile,
    reimported_post: &PostProfile,
) -> Result<(), StepError> {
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

/// Verifies exported and re-imported custom machine & post profiles match identically (kept for
/// `p44_m3_negative_tests`).
#[cfg(test)]
pub fn verify_reimported_profiles_match(
    exported_machine: &MachineDefinition,
    reimported_machine: &MachineDefinition,
    exported_post: &PostProfile,
    reimported_post: &PostProfile,
) -> Result<(), StepError> {
    verify_reimported_machine_profile_matches(exported_machine, reimported_machine)?;
    verify_reimported_post_profile_matches(exported_post, reimported_post)
}

/// Verifies project validation flagged a single specific [`MachineLimitViolation`].
pub fn verify_machine_limit_violation_report(
    report: &ProjectValidationReport,
    violation: MachineLimitViolation,
) -> Result<(), StepError> {
    let has_warn = |substr: &str| {
        report.diagnostics.iter().any(|d| {
            d.severity == DiagnosticSeverity::Warning
                && d.message.to_ascii_lowercase().contains(substr)
        })
    };
    match violation {
        MachineLimitViolation::SpindleRpmExceedsMax => {
            if !has_warn("spindle speed") {
                return Err(StepError::Assertion(format!(
                    "machine limit validation missing spindle speed limit warning: {:?}",
                    report.diagnostics
                )));
            }
        }
        MachineLimitViolation::FeedrateExceedsMax => {
            for (needle, label) in [
                ("cutting feedrate", "XY cutting feedrate limit"),
                ("plunge feedrate", "Z plunge feedrate limit"),
            ] {
                if !has_warn(needle) {
                    return Err(StepError::Assertion(format!(
                        "machine limit validation missing expected warning for {label}: {:?}",
                        report.diagnostics
                    )));
                }
            }
        }
        MachineLimitViolation::RotaryOpOn3AxisMachine => {
            if !has_warn("4th-axis rotary") {
                return Err(StepError::Assertion(format!(
                    "machine limit validation missing 4th-axis rotary capability warning: {:?}",
                    report.diagnostics
                )));
            }
        }
        MachineLimitViolation::ZeroRotaryClearance => {
            if report.error_count() == 0 {
                return Err(StepError::Assertion(format!(
                    "expected hard validation error for zero rotary clearance, got {:?}",
                    report.diagnostics
                )));
            }
        }
    }
    Ok(())
}

/// Verifies combined machine limit report (kept for `p44_m3_negative_tests`).
#[cfg(test)]
pub fn verify_machine_limit_validation_report(
    report: &ProjectValidationReport,
) -> Result<(), StepError> {
    verify_machine_limit_violation_report(report, MachineLimitViolation::ZeroRotaryClearance)?;
    verify_machine_limit_violation_report(report, MachineLimitViolation::SpindleRpmExceedsMax)?;
    verify_machine_limit_violation_report(report, MachineLimitViolation::FeedrateExceedsMax)?;
    verify_machine_limit_violation_report(report, MachineLimitViolation::RotaryOpOn3AxisMachine)
}

fn then_reimported_profile_matches_exported(
    world: &mut BddWorld,
    kind: ProfileKind,
) -> Result<(), StepError> {
    let ext = &world.post_state.extended;
    match kind {
        ProfileKind::Machine => {
            let exp_m = ext
                .exported_machine
                .as_ref()
                .ok_or_else(|| StepError::MissingState("exported_machine".to_string()))?;
            let re_m = ext
                .reimported_machine
                .as_ref()
                .ok_or_else(|| StepError::MissingState("reimported_machine".to_string()))?;
            verify_reimported_machine_profile_matches(exp_m, re_m)
        }
        ProfileKind::PostProcessor => {
            let exp_p = ext
                .exported_post
                .as_ref()
                .ok_or_else(|| StepError::MissingState("exported_post".to_string()))?;
            let re_p = ext
                .reimported_post
                .as_ref()
                .ok_or_else(|| StepError::MissingState("reimported_post".to_string()))?;
            verify_reimported_post_profile_matches(exp_p, re_p)
        }
    }
}

fn then_verify_machine_limit_violation_report(
    world: &mut BddWorld,
    violation: MachineLimitViolation,
) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_machine_limit_violation_report(report, violation)
}
