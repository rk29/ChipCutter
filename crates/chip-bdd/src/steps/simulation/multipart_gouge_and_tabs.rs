//! Multi-part & rotary gouge attribution, polar rotary centerline-void advisory, rapid/shank
//! fixture collisions, two-sided volumetric-to-heightmap carryover, severed & shared-bridge
//! holding-tab verification, and non-center-cutting vertical plunge BDD steps
//! (`behavior/simulation/multipart_gouge_and_tab_verification.feature`).

use chip_cam::{
    AxisAnchor, BoxAnchor27, Contour2DParams, FixtureBody, FixtureKind, HeightReference,
    HeightSpec, MotionRole, Operation, OperationKind, OperationRotaryMode, Pocket2DParams,
    PocketStrategyKind, RotaryAxisKind, RotaryConfig, RotaryDriveMode, Setup, SetupModelTransform,
    StockAxis, StockConfig, StrategyParams, TabPlacementMode, TabProfileKind, ToolpathBuilder,
    WcsConfig, WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{DVec3, ParamLength};
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};
use chip_sim::{
    SimDiagnostic, SimEngineKind, SimIssueKind, SimResolution, SimSeverity, SimVerificationConfig,
    StockCaliperReport, TabVerificationReport,
};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId,
};

use crate::{
    builders::{
        geometry::{build_parametric_multi_body_step, build_parametric_plate_step},
        tools::flat_endmill,
        world_context::{ContextSetupKind, ContextStockPreset, add_contextual_setup},
    },
    driver::{DriverGenerateRequest, DriverSimResult, DriverSimSetupRequest},
    registry::{StepError, StepRegistry},
    steps::common::{
        fixed_box_stock, load_step_doc, make_rect_sketch, relative_box_stock_z,
        run_setup_toolpath_generation, sketch_layer_all,
    },
    world::BddWorld,
};

const SECOND_BRACKET_NAME: &str = "Right Bracket";
const ROTARY_GOUGE_PART_NAME: &str = "Indexed Shaft";

/// Scenario state for `behavior/simulation/multipart_gouge_and_tab_verification.feature`.
#[derive(Debug, Clone, Default)]
pub struct MultipartGougeAndTabsState {
    pub expected_gouge_part: Option<String>,
    pub clamp_sim: Option<DriverSimResult>,
    pub heightmap_carryover_sims: Vec<DriverSimResult>,
    pub clamp_collision_is_shank: bool,
}

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given(
        "a multi-body dual-bracket 3D model",
        given_multibody_dual_bracket_model,
    );
    reg.given(
        "a facing pass gouging the second bracket body",
        given_facing_pass_gouging_second_bracket,
    );
    reg.then(
        "stock simulation attributes the target-part gouge to the second bracket body",
        then_attributes_gouge_to_second_bracket,
    );

    reg.given(
        "a rotary-indexed-gouge 4-axis project indexed at 90 degrees",
        given_rotary_indexed_gouge_project,
    );
    reg.then(
        "stock simulation attributes the rotary target-part gouge to the indexed part body",
        then_attributes_rotary_gouge_to_part,
    );

    reg.given(
        "an eccentric off-axis rotary 3D model",
        given_eccentric_off_axis_rotary_model,
    );
    reg.then(
        "stock simulation reports a polar rotary centerline-void warning diagnostic",
        then_reports_polar_centerline_void_warning,
    );

    reg.given(
        "a rapid-path workholding clamp fixture",
        given_rapid_path_clamp_fixture,
    );
    reg.given(
        "a shank-height workholding clamp fixture",
        given_shank_height_clamp_fixture,
    );
    reg.when(
        "I run stock simulation for the clamp-collision pass",
        when_run_clamp_collision_sim,
    );
    reg.then(
        "stock simulation reports a rapid-fixture-collision diagnostic",
        then_slot!(simulation.multipart.clamp_sim => verify_rapid_fixture_collision),
    );
    reg.then(
        "stock simulation reports a shank-fixture-collision diagnostic",
        then_slot!(simulation.multipart.clamp_sim => verify_shank_fixture_collision),
    );

    reg.given(
        "a two-sided flipped plate project with volumetric setup 1 and heightmap setup 2 carryover",
        given_two_sided_volumetric_to_heightmap_project,
    );
    reg.when(
        "I run multi-setup stock simulation with heightmap carryover",
        when_run_two_sided_heightmap_carryover,
    );
    reg.then(
        "the carried-over heightmap setup reports positive material removal from the preceding volumetric setup",
        then_heightmap_carryover_verified,
    );

    reg.given(
        "a 2d-contour operation with holding tabs severed by an overlapping clearing pass",
        given_contour_with_severed_tabs,
    );
    reg.then(
        "holding-tab verification reports at least 1 failed severed tab bridge",
        then_severed_tabs_report_failure,
    );

    reg.given(
        "a nested dual-part layout with shared-bridge holding tabs",
        given_nested_dual_part_shared_bridge_tabs,
    );
    reg.then(
        "holding-tab verification confirms every shared-bridge holding tab is intact",
        then_shared_bridge_tabs_intact,
    );

    reg.given(
        "a non-center-cutting vertical-plunge fault operation",
        given_non_center_cutting_plunge_fault,
    );
    reg.then(
        "stock simulation reports a non-center-cutting vertical-plunge warning",
        then_non_center_cutting_plunge_warning,
    );
    reg.given(
        "a three-body target-subset assembly with a pass gouging the second targeted body",
        given_three_body_target_subset_gouge,
    );
    reg.given(
        "a wide-shank deep-cut collision setup",
        given_wide_shank_deep_cut_collision,
    );
    reg.then(
        "stock simulation reports a critical wide-shank collision diagnostic",
        then_wide_shank_collision_diagnostic,
    );
    reg.given(
        "a relieved-neck slot-mill vertical-plunge fault setup",
        given_relieved_neck_slot_mill_plunge_fault,
    );
}

// ── Multi-part gouge attribution ─────────────────────────────────────────────────────────────────

fn given_multibody_dual_bracket_model(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    let step_text = build_parametric_multi_body_step(
        "dual_bracket.step",
        &[
            ("Left Bracket", [0.0, 0.0, 0.0], [24.0, 24.0, 12.0]),
            (SECOND_BRACKET_NAME, [40.0, 0.0, 0.0], [24.0, 24.0, 12.0]),
        ],
    );
    let bytes = step_text.into_bytes();
    let doc = world.driver.import_step("dual_bracket.step", &bytes)?;
    world.mark_driver_exercised();
    let sha = compute_sha256_hex(&bytes);
    let mut project = world.edit_contextual_project();
    project.models.push(ModelEntry::new(
        "model_dual_bracket",
        "dual_bracket.step",
        &sha,
    ));
    drop(project);
    world.set_primary_model_bytes("dual_bracket.step", bytes);
    world.cad_doc = Some(doc);
    world.cursor.active_model_id = Some("model_dual_bracket".to_string());
    world.simulation.multipart.expected_gouge_part = Some(SECOND_BRACKET_NAME.to_string());
    Ok(())
}

fn given_facing_pass_gouging_second_bracket(world: &mut BddWorld) -> Result<(), StepError> {
    let tool = flat_endmill("t_gouge_flat", 1, 6.0).build();
    let tool_id = tool.id.clone();
    let setup_idx = world.active_setup_idx;
    let mut project = world.edit_contextual_project();
    project.tools.push(tool);
    let setup = require_state!(project.setups.get_mut(setup_idx));
    setup.stock = relative_box_stock_z(2.0, 1.0, 0.0, 14.0);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    let mut op = Operation::new(
        "op_gouge_right",
        "Gouge Right Bracket",
        OperationKind::Facing,
    );
    op.tool_id = Some(tool_id);
    setup.operations.push(op);
    drop(project);

    // Cut strictly over the Right Bracket (`X > 0` in StockBoxAnchor::TOP_CENTER, since total X is
    // `[0..64]`, centered at X=32 -> Left is `[-32..-8]`, Right is `[+8..+32]`). Stock top is Z=0,
    // part top is Z=-1.0, so Z=-4.0 gouges 3 mm into Right Bracket only!
    let mut tb = ToolpathBuilder::new("op_gouge_right");
    tb.rapid_to(DVec3::new(14.0, 0.0, 10.0));
    tb.linear_to(DVec3::new(14.0, 0.0, -4.0), 300.0, MotionRole::Plunge);
    tb.linear_to(DVec3::new(26.0, 0.0, -4.0), 600.0, MotionRole::Cut);
    tb.rapid_to(DVec3::new(26.0, 0.0, 10.0));
    world.cursor.sim_plan.cl_override = Some(vec![("op_gouge_right".to_string(), tb.finish())]);
    Ok(())
}

/// Verifies `diagnostics` contains a critical `TargetModelGouge` attributed to `expected_part`.
pub fn verify_gouge_attributed_to_part(
    diagnostics: &[SimDiagnostic],
    expected_part: &str,
) -> Result<(), StepError> {
    let prefix = format!("{expected_part} (");
    let found = diagnostics.iter().any(|d| {
        d.kind == SimIssueKind::TargetModelGouge
            && d.severity == SimSeverity::CriticalError
            && d.part_name
                .as_deref()
                .is_some_and(|p| p == expected_part || p.starts_with(&prefix))
    });
    ensure_step!(
        found,
        "expected critical TargetModelGouge attributed to part '{expected_part}', got {:?}",
        diagnostics
            .iter()
            .map(|d| (d.kind, d.severity, d.part_name.as_deref(), d.max_excess_mm))
            .collect::<Vec<_>>()
    );
    Ok(())
}

fn then_attributes_gouge_to_second_bracket(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = require_state!(world.driver_sim_results.last());
    let expected = world
        .simulation
        .multipart
        .expected_gouge_part
        .as_deref()
        .unwrap_or(SECOND_BRACKET_NAME);
    verify_gouge_attributed_to_part(&sim.diagnostics, expected)
}

// ── Rotary 4th-axis gouge attribution at A = 90° ─────────────────────────────────────────────────

fn given_rotary_indexed_gouge_project(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    let step_text = build_parametric_multi_body_step(
        "rotary_indexed_shaft.step",
        &[(
            ROTARY_GOUGE_PART_NAME,
            [-20.0, -8.0, -8.0],
            [40.0, 16.0, 16.0],
        )],
    );
    let bytes = step_text.into_bytes();
    let doc = world
        .driver
        .import_step("rotary_indexed_shaft.step", &bytes)?;
    world.mark_driver_exercised();
    let sha = compute_sha256_hex(&bytes);

    let tool = flat_endmill("t_rot_gouge", 1, 6.0).build();
    let tool_id = tool.id.clone();

    let mut project = world.edit_contextual_project();
    project.models.push(ModelEntry::new(
        "model_rot_shaft",
        "rotary_indexed_shaft.step",
        &sha,
    ));
    project.tools.push(tool);

    let mut setup = Setup::new("setup_rot_gouge", "Rotary Gouge Setup", WorkOffsetSlot::G54);
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(26.0),
        length: ParamLength::from_mm(44.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.wcs = WcsConfig::default();
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Center,
            y: AxisAnchor::Center,
            z: AxisAnchor::Center,
        },
    };
    setup.rotary = RotaryConfig {
        mode: RotaryDriveMode::Indexed3Plus1,
        axis: RotaryAxisKind::XAxis,
        axis_letter_override: Some('A'),
        clearance_radial_offset: ParamLength::from_mm(10.0),
        chuck_length: ParamLength::from_mm(0.0),
        ..Default::default()
    };
    let mut op = Operation::new(
        "op_rot_gouge",
        "Rotary Indexed Gouge",
        OperationKind::Facing,
    );
    op.tool_id = Some(tool_id);
    op.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg: 90.0 };
    setup.operations.push(op);
    project.setups.push(setup);
    drop(project);

    // Index to A = 90° and plunge straight into the 16x16x40 mm core bar at Z = 4.0 mm (< R=8 mm)!
    let mut tb = ToolpathBuilder::new("op_rot_gouge");
    tb.rotary_index_to(90.0, true, None);
    tb.rapid_to(DVec3::new(-10.0, 0.0, 22.0));
    tb.linear_to(DVec3::new(-10.0, 0.0, 3.0), 300.0, MotionRole::Plunge);
    tb.linear_to(DVec3::new(10.0, 0.0, 3.0), 600.0, MotionRole::Cut);
    tb.rapid_to(DVec3::new(10.0, 0.0, 22.0));

    world.set_primary_model_bytes("rotary_indexed_shaft.step", bytes);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cursor.sim_config.engine = Some(SimEngineKind::Heightmap);
    world.cursor.sim_plan.cl_override = Some(vec![("op_rot_gouge".to_string(), tb.finish())]);
    world.simulation.multipart.expected_gouge_part = Some(ROTARY_GOUGE_PART_NAME.to_string());
    Ok(())
}

fn then_attributes_rotary_gouge_to_part(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = require_state!(world.driver_sim_results.last());
    verify_gouge_attributed_to_part(&sim.diagnostics, ROTARY_GOUGE_PART_NAME)
}

// ── Eccentric off-axis rotary centerline-void advisory ───────────────────────────────────────────

fn given_eccentric_off_axis_rotary_model(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    // Place two small lobes far off the X centerline (`Y in [8..13]` and `Y in [-13..-8]`) so
    // `r = 0` centerline is completely open air, triggering `target_mesh_has_rotary_centerline_void`.
    let step_text = build_parametric_multi_body_step(
        "eccentric_rotary.step",
        &[
            ("Top Lobe", [-15.0, 8.0, -3.0], [30.0, 5.0, 6.0]),
            ("Bottom Lobe", [-15.0, -13.0, -3.0], [30.0, 5.0, 6.0]),
        ],
    );
    let bytes = step_text.into_bytes();
    let doc = world.driver.import_step("eccentric_rotary.step", &bytes)?;
    world.mark_driver_exercised();
    let sha = compute_sha256_hex(&bytes);
    let mut project = world.edit_contextual_project();
    project.models.push(ModelEntry::new(
        "model_eccentric",
        "eccentric_rotary.step",
        &sha,
    ));
    drop(project);
    world.set_primary_model_bytes("eccentric_rotary.step", bytes);
    world.cad_doc = Some(doc);
    world.cursor.active_model_id = Some("model_eccentric".to_string());
    Ok(())
}

define_capture_verifiers! {
    /// Verifies `diagnostics` contains a warning `PolarRotaryCenterlineVoid` advisory.
    pub fn verify_polar_centerline_void_warning(diagnostics: &[SimDiagnostic]) =>
        diagnostics.iter().any(|d| {
            d.kind == SimIssueKind::PolarRotaryCenterlineVoid
                && d.severity == SimSeverity::Warning
        }),
        "expected PolarRotaryCenterlineVoid warning diagnostic, got {:?}",
        diagnostics.iter().map(|d| (d.kind, d.severity)).collect::<Vec<_>>();
}

fn then_reports_polar_centerline_void_warning(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = require_state!(world.driver_sim_results.last());
    verify_polar_centerline_void_warning(&sim.diagnostics)
}

// ── Rapid-path & shank-height fixture collisions ─────────────────────────────────────────────────

fn add_clamp_fixture_to_active_setup(
    world: &mut BddWorld,
    is_shank: bool,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let mut project = world.edit_contextual_project();
    let setup = require_state!(project.setups.get_mut(setup_idx));
    setup.stock = relative_box_stock_z(4.0, 2.0, 0.0, 14.0);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    let (id, name, center_z, height_z) = if is_shank {
        // Clamp sits at Z in [6.0..18.0] (above the 4 mm flute length, squarely in the shank!).
        ("fix_tall_clamp", "Tall Shank Clamp", 12.0, 12.0)
    } else {
        // Clamp sits at Z in [0.0..12.0] across the G0 rapid traverse at Z = 5.0!
        ("fix_rapid_clamp", "Rapid Path Clamp", 6.0, 12.0)
    };
    setup.fixtures.push(FixtureBody {
        id: id.to_string(),
        name: name.to_string(),
        enabled: true,
        clearance_margin: ParamLength::from_mm(1.0),
        allowed_overcut: ParamLength::from_mm(0.0),
        kind: FixtureKind::BoxKeepOut {
            center_wcs: [
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(center_z),
            ],
            size_wcs: [
                ParamLength::from_mm(16.0),
                ParamLength::from_mm(16.0),
                ParamLength::from_mm(height_z),
            ],
            yaw_deg: 0.0,
        },
        color_rgba: None,
    });
    let tool = flat_endmill("t_clamp_hit", 1, 6.0)
        .flute_length(4.0)
        .stickout(28.0)
        .build();
    let tool_id = tool.id.clone();
    let mut op = Operation::new("op_clamp_pass", "Clamp Pass", OperationKind::Facing);
    op.tool_id = Some(tool_id);
    setup.operations.push(op);
    project.tools.push(tool);
    drop(project);
    world.simulation.multipart.clamp_collision_is_shank = is_shank;
    Ok(())
}

fn given_rapid_path_clamp_fixture(world: &mut BddWorld) -> Result<(), StepError> {
    add_clamp_fixture_to_active_setup(world, false)
}

fn given_shank_height_clamp_fixture(world: &mut BddWorld) -> Result<(), StepError> {
    add_clamp_fixture_to_active_setup(world, true)
}

fn when_run_clamp_collision_sim(world: &mut BddWorld) -> Result<(), StepError> {
    let is_shank = world.simulation.multipart.clamp_collision_is_shank;
    let mut tb = ToolpathBuilder::new("op_clamp_pass");
    if is_shank {
        // Cut at Z = -1.0 mm (flutes span [-1..3], shank spans [3..27]) passing through X=[-15..15]
        // so the non-cutting shank strikes the clamp sitting at Z in [6..18]!
        tb.rapid_to(DVec3::new(-20.0, 0.0, 22.0));
        tb.linear_to(DVec3::new(-20.0, 0.0, -1.0), 300.0, MotionRole::Plunge);
        tb.linear_to(DVec3::new(20.0, 0.0, -1.0), 600.0, MotionRole::Cut);
        tb.rapid_to(DVec3::new(20.0, 0.0, 22.0));
    } else {
        // G0 rapid traverse at Z = 5.0 passes directly through clamp at Z in [0..12]!
        tb.rapid_to(DVec3::new(-20.0, 0.0, 5.0));
        tb.rapid_to(DVec3::new(20.0, 0.0, 5.0));
    }
    let cl = vec![("op_clamp_pass".to_string(), tb.finish())];

    let project = require_state!(world.project_doc().cloned(), "project");
    let cad_doc = world
        .cad_doc
        .clone()
        .unwrap_or_else(chip_cad::CadDocument::empty);
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let mut req = DriverSimSetupRequest::new(
        &project,
        world.active_setup_idx,
        &cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    );
    req.cl_override = Some(&cl);
    let sim = world.driver.simulate_setup(req)?;
    world.mark_driver_exercised();
    world.simulation.multipart.clamp_sim = Some(sim);
    Ok(())
}

define_capture_verifiers! {
    /// Verifies `sim` reports a critical `FixtureCollision` caused by a `G0` rapid move.
    pub fn verify_rapid_fixture_collision(sim: &DriverSimResult) =>
        sim.diagnostics.iter().any(|d| {
            d.kind == SimIssueKind::FixtureCollision
                && d.severity == SimSeverity::CriticalError
                && d.message.to_ascii_lowercase().contains("rapid")
        }),
        "expected critical rapid FixtureCollision diagnostic, got {:?}",
        sim.diagnostics.iter().map(|d| (d.kind, &d.message)).collect::<Vec<_>>();

    /// Verifies `sim` reports a critical `FixtureCollision` caused by non-cutting shank contact.
    pub fn verify_shank_fixture_collision(sim: &DriverSimResult) =>
        sim.diagnostics.iter().any(|d| {
            d.kind == SimIssueKind::FixtureCollision
                && d.severity == SimSeverity::CriticalError
                && d.message.to_ascii_lowercase().contains("shank")
        }),
        "expected critical shank FixtureCollision diagnostic, got {:?}",
        sim.diagnostics.iter().map(|d| (d.kind, &d.message)).collect::<Vec<_>>();
}

// ── Two-sided volumetric -> 2.5D Heightmap carryover ─────────────────────────────────────────────

fn given_two_sided_volumetric_to_heightmap_project(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    let step_text = build_parametric_plate_step(
        "two_sided_plate.step",
        [50.0, 40.0, 12.0],
        0.0,
        &[],
        &[],
        false,
    )?;
    let bytes = step_text.into_bytes();
    let doc = load_step_doc("two_sided_plate.step", &bytes)?;
    let sha = compute_sha256_hex(&bytes);

    let tool = flat_endmill("t_flip_flat", 1, 8.0).build();
    let tool_id = tool.id.clone();

    let mut project = ProjectDocument::new("Two-Sided Volumetric to Heightmap");
    project.setups.clear();
    project
        .models
        .push(ModelEntry::new("model_plate", "two_sided_plate.step", &sha));
    project.tools.push(tool);

    let mut s1 = Setup::new("setup_top", "Top Side", WorkOffsetSlot::G54);
    s1.stock = relative_box_stock_z(2.0, 2.0, 2.0, 16.0);
    s1.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    let mut op1 = Operation::new("op_top_face", "Face Top", OperationKind::Facing);
    op1.tool_id = Some(tool_id.clone());
    s1.operations.push(op1);

    let mut s2 = Setup::new("setup_bottom", "Bottom Side", WorkOffsetSlot::G55);
    s2.stock = relative_box_stock_z(2.0, 2.0, 2.0, 16.0);
    s2.model_transform = SetupModelTransform {
        rotate_deg: [180.0, 0.0, 0.0],
        translate_mm: [0.0, 0.0, 0.0],
    };
    s2.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    s2.carryover_from_setup_id = Some("setup_top".to_string());
    let mut op2 = Operation::new("op_bot_face", "Face Bottom", OperationKind::Facing);
    op2.tool_id = Some(tool_id);
    s2.operations.push(op2);

    project.setups.push(s1);
    project.setups.push(s2);

    world.install_project(project);
    world.set_primary_model_bytes("two_sided_plate.step", bytes);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    Ok(())
}

fn when_run_two_sided_heightmap_carryover(world: &mut BddWorld) -> Result<(), StepError> {
    let (mut project, history) = require_state!(world.take_project_parts(), "project");
    let cad_doc = require_state!(world.cad_doc.as_ref()).clone();
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let gen_res = world.driver.generate_project(DriverGenerateRequest {
        project: &mut project,
        cad_doc: &cad_doc,
        cad_revision: world.cad_revision,
        cache: &mut world.toolpath_cache,
        model_bytes: model_ref,
        extra_model_files: None,
        setup_filter: None,
        op_filter: None,
    });
    if let Err(e) = gen_res {
        world.restore_project_parts(project, history);
        return Err(e);
    }

    // Simulate Setup 1 in Tri-Dexel, then Setup 2 explicitly in Heightmap so every driver
    // (`InProcess`, `CLI`, `GUI`, `MCP`) executes `compute_setup_carryover_stock` ->
    // `HeightfieldStock::from_tridexel_projection(carried)`!
    let mut req1 = DriverSimSetupRequest::new(
        &project,
        0,
        &cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::TriDexel,
        SimVerificationConfig::default(),
    );
    req1.backend_choice = Some(chip_sim::SimComputeBackendChoice::Cpu);
    let sim1 = world.driver.simulate_setup(req1);
    let sim1 = match sim1 {
        Ok(s) => s,
        Err(e) => {
            world.restore_project_parts(project, history);
            return Err(e);
        }
    };

    let mut req2 = DriverSimSetupRequest::new(
        &project,
        1,
        &cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    );
    req2.backend_choice = Some(chip_sim::SimComputeBackendChoice::Cpu);
    let sim2 = world.driver.simulate_setup(req2);
    world.restore_project_parts(project, history);
    let sim2 = sim2?;
    world.mark_driver_exercised();
    world.simulation.multipart.heightmap_carryover_sims = vec![sim1, sim2];
    Ok(())
}

/// Verifies two-sided volumetric-to-heightmap carryover produced 2 setups with Setup 2 carried over
/// from Setup 1 and removing additional material.
pub fn verify_heightmap_carryover_results(sims: &[DriverSimResult]) -> Result<(), StepError> {
    ensure_step!(
        sims.len() >= 2,
        "expected >= 2 simulated setups for carryover, got {}",
        sims.len()
    );
    let s1 = &sims[0];
    let s2 = &sims[1];
    ensure_step!(
        s2.carried_over_from_setup.is_some(),
        "expected Setup 2 carried_over_from_setup to be populated, got None"
    );
    ensure_step!(
        s2.stock_kind == "heightfield",
        "expected Setup 2 to run on heightfield projection, got '{}'",
        s2.stock_kind
    );
    ensure_step!(
        s1.removed_volume_mm3 > 100.0
            && s2.removed_volume_mm3 > s1.removed_volume_mm3 + 50.0
            && s2.remaining_stock_volume_mm3 < s1.remaining_stock_volume_mm3,
        "expected Setup 2 heightmap carryover to remove additional material beyond Setup 1 (s1_rem={:.1}, s2_rem={:.1}, s1_rmv={:.1}, s2_rmv={:.1})",
        s1.remaining_stock_volume_mm3,
        s2.remaining_stock_volume_mm3,
        s1.removed_volume_mm3,
        s2.removed_volume_mm3
    );
    Ok(())
}

fn then_heightmap_carryover_verified(world: &mut BddWorld) -> Result<(), StepError> {
    verify_heightmap_carryover_results(&world.simulation.multipart.heightmap_carryover_sims)
}

// ── Severed holding tabs & shared-bridge holding tabs ────────────────────────────────────────────

fn given_contour_with_severed_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    let tool = flat_endmill("t_sev_tab", 1, 6.0).build();
    let tool_id = tool.id.clone();

    let setup_idx = world.active_setup_idx;
    let mut project = world.edit_contextual_project();
    project.tools.push(tool);
    let setup_id = require_state!(project.setups.get(setup_idx)).id.clone();
    let sketch = make_rect_sketch(
        "sk_part_tab",
        "Part Tab",
        &setup_id,
        -20.0,
        -15.0,
        40.0,
        30.0,
    );
    let sever_sketch = make_rect_sketch(
        "sk_sever_pocket",
        "Sever Pocket",
        &setup_id,
        -30.0,
        -25.0,
        60.0,
        50.0,
    );
    project.sketches.push(sketch);
    project.sketches.push(sever_sketch);

    let setup = require_state!(project.setups.get_mut(setup_idx));
    setup.stock = relative_box_stock_z(16.0, 0.0, 0.0, 12.0);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };

    let mut op1 = Operation::new(
        "op_contour_tabs",
        "Contour With Tabs",
        OperationKind::Contour2D,
    );
    op1.tool_id = Some(tool_id.clone());
    op1.selections = vec![sketch_layer_all("sk_part_tab")];
    op1.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op1.heights.bottom = HeightSpec::new(HeightReference::StockBottom, 0.0);
    op1.passes.max_stepdown = ParamLength::from_mm(4.0);
    let mut cp = Contour2DParams::default();
    cp.tabs.enabled = true;
    cp.tabs.placement = TabPlacementMode::Automatic {
        count: 4,
        by_spacing: false,
        target_spacing: ParamLength::from_mm(26.0),
    };
    cp.tabs.width = ParamLength::from_mm(6.0);
    cp.tabs.height = ParamLength::from_mm(2.5);
    cp.tabs.profile = TabProfileKind::Rectangular;
    op1.strategy = Some(StrategyParams::Contour2D(cp));

    // Second overlapping pocket clears the entire perimeter down to stock bottom, severing the tabs!
    let mut op2 = Operation::new(
        "op_sever_tabs",
        "Sever Tabs Pocket",
        OperationKind::Pocket2D,
    );
    op2.tool_id = Some(tool_id);
    op2.selections = vec![sketch_layer_all("sk_sever_pocket")];
    op2.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op2.heights.bottom = HeightSpec::new(HeightReference::StockBottom, 0.0);
    op2.passes.max_stepdown = ParamLength::from_mm(4.0);
    op2.strategy = Some(StrategyParams::Pocket2D(Pocket2DParams {
        strategy: PocketStrategyKind::ContourParallel,
        ..Default::default()
    }));

    setup.operations.push(op1);
    setup.operations.push(op2);
    Ok(())
}

define_capture_verifiers! {
    /// Verifies `VerifyTabs` report detected at least 1 severed/failed tab bridge.
    pub fn verify_severed_tabs_failed(report: &TabVerificationReport) =>
        report.total_tabs > 0
            && report.failed_tabs >= 1
            && !report.passed
            && report.checks.iter().any(|c| !c.intact && c.detail.is_some()),
        "expected >= 1 failed severed tab with detail, got total={} intact={} failed={} passed={}",
        report.total_tabs,
        report.intact_tabs,
        report.failed_tabs,
        report.passed;

    /// Verifies `VerifyTabs` report confirmed all shared-bridge holding tabs are intact.
    pub fn verify_shared_bridge_tabs_intact(report: &TabVerificationReport) =>
        report.total_tabs > 0
            && report.failed_tabs == 0
            && report.passed
            && report.min_bridge_height_mm > 0.35,
        "expected all shared-bridge tabs intact with bridge height > 0.35 mm, got total={} intact={} failed={} min_h={:.3}",
        report.total_tabs,
        report.intact_tabs,
        report.failed_tabs,
        report.min_bridge_height_mm;
}

fn then_severed_tabs_report_failure(world: &mut BddWorld) -> Result<(), StepError> {
    match world.measurement_queries.last_stock_caliper.as_ref() {
        Some(StockCaliperReport::VerifyTabs(tv)) => verify_severed_tabs_failed(tv),
        other => Err(StepError::Assertion(format!(
            "expected VerifyTabs report, got {other:?}"
        ))),
    }
}

fn given_nested_dual_part_shared_bridge_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    let tool = flat_endmill("t_shared_tab", 1, 4.0).build();
    let tool_id = tool.id.clone();

    let mut sk = SketchLayer::new("sk_nested_pair", "Nested Pair", "setup_nested");
    // Two adjacent 22x26 mm parts separated by a 6 mm gap (shared-bridge distance <= 2 * tool_d).
    sk.entities.push(SketchEntityEntry {
        id: "part_left".to_string(),
        name: "Left Part".to_string(),
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(-14.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(22.0),
            height: ParamLength::from_mm(26.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
        is_construction: false,
        sub_layer: None,
    });
    sk.entities.push(SketchEntityEntry {
        id: "part_right".to_string(),
        name: "Right Part".to_string(),
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(14.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(22.0),
            height: ParamLength::from_mm(26.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
        is_construction: false,
        sub_layer: None,
    });
    sk.rebuild_regions(None);

    let mut project = ProjectDocument::new("Nested Shared Bridge Tabs");
    project.setups.clear();
    project.tools.push(tool);
    project.sketches.push(sk);

    let mut setup = Setup::new("setup_nested", "Nested Sheet", WorkOffsetSlot::G54);
    setup.stock = fixed_box_stock(70.0, 48.0, 8.0);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };

    let mut op = Operation::new(
        "op_nested_contour",
        "Nested Contour",
        OperationKind::Contour2D,
    );
    op.tool_id = Some(tool_id);
    op.selections = vec![sketch_layer_all("sk_nested_pair")];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockBottom, 0.0);
    op.passes.max_stepdown = ParamLength::from_mm(4.0);
    let mut cp = Contour2DParams::default();
    cp.tabs.enabled = true;
    cp.tabs.shared_tabs = true;
    cp.tabs.placement = TabPlacementMode::Automatic {
        count: 4,
        by_spacing: false,
        target_spacing: ParamLength::from_mm(30.0),
    };
    cp.tabs.width = ParamLength::from_mm(6.0);
    cp.tabs.height = ParamLength::from_mm(2.5);
    cp.tabs.profile = TabProfileKind::Rectangular;
    op.strategy = Some(StrategyParams::Contour2D(cp));
    setup.operations.push(op);
    project.setups.push(setup);

    world.install_project(project);
    world.cad_doc = Some(chip_cad::CadDocument::empty());
    world.active_setup_idx = 0;
    Ok(())
}

fn then_shared_bridge_tabs_intact(world: &mut BddWorld) -> Result<(), StepError> {
    match world.measurement_queries.last_stock_caliper.as_ref() {
        Some(StockCaliperReport::VerifyTabs(tv)) => verify_shared_bridge_tabs_intact(tv),
        other => Err(StepError::Assertion(format!(
            "expected VerifyTabs report, got {other:?}"
        ))),
    }
}

// ── Non-center-cutting vertical plunge fault ─────────────────────────────────────────────────────

fn given_non_center_cutting_plunge_fault(world: &mut BddWorld) -> Result<(), StepError> {
    if world.project_doc().is_none() {
        add_contextual_setup(
            world,
            ContextSetupKind::ThreeAxis,
            ContextStockPreset::RectangularBox,
            None,
        )?;
    }
    let tool = Tool {
        id: ToolId("t_non_cc".to_string()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: "10mm Non-Center-Cutting Face Mill".to_string(),
        vendor: None,
        product_id: None,
        native_unit: chip_math::DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm: 30.0,
        geometry: CutterGeometry::FaceMill {
            cutting_diameter_mm: 10.0,
            outside_diameter_mm: 12.0,
            corner_radius_mm: 0.4,
            flute_length_mm: 8.0,
            shank_diameter_mm: 10.0,
            overall_length_mm: 55.0,
            flutes: 4,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "al_face",
            name: "Al Face",
            material: "Aluminum 6061",
            diameter_mm: 10.0,
            flutes: 4,
            surface_speed_m_min: 180.0,
            chipload_mm_tooth: 0.05,
            default_stepdown_mm: 1.5,
            default_stepover_mm: 6.0,
            coolant_override: None,
        })],
    };
    let tool_id = tool.id.clone();
    let setup_idx = world.active_setup_idx;
    let mut project = world.edit_contextual_project();
    project.tools.push(tool);
    let setup = require_state!(project.setups.get_mut(setup_idx));
    setup.stock = relative_box_stock_z(4.0, 2.0, 0.0, 14.0);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    let mut op = Operation::new("op_ncc_plunge", "Non-CC Plunge", OperationKind::Facing);
    op.tool_id = Some(tool_id);
    setup.operations.push(op);
    drop(project);

    let mut tb = ToolpathBuilder::new("op_ncc_plunge");
    tb.rapid_to(DVec3::new(0.0, 0.0, 10.0));
    tb.linear_to(DVec3::new(0.0, 0.0, -3.0), 200.0, MotionRole::Plunge);
    tb.linear_to(DVec3::new(12.0, 0.0, -3.0), 500.0, MotionRole::Cut);
    tb.rapid_to(DVec3::new(12.0, 0.0, 10.0));
    world.cursor.sim_plan.cl_override = Some(vec![("op_ncc_plunge".to_string(), tb.finish())]);
    if world.cad_doc.is_none() {
        world.cad_doc = Some(chip_cad::CadDocument::empty());
    }
    let _ = run_setup_toolpath_generation(world, None, None);
    Ok(())
}

define_capture_verifiers! {
    /// Verifies `diagnostics` contains an `UnsafeVerticalPlunge` diagnostic (`Warning` or
    /// `CriticalError`) with plunge excess > 0.5 mm for a non-center-cutting cutter.
    pub fn verify_non_center_cutting_plunge_warning(diagnostics: &[SimDiagnostic]) =>
        diagnostics.iter().any(|d| {
            d.kind == SimIssueKind::UnsafeVerticalPlunge
                && matches!(d.severity, SimSeverity::Warning | SimSeverity::CriticalError)
                && d.max_excess_mm > 0.5
        }),
        "expected UnsafeVerticalPlunge diagnostic with excess > 0.5 mm, got {:?}",
        diagnostics
            .iter()
            .map(|d| (d.kind, d.severity, d.op_id.as_str(), d.max_excess_mm))
            .collect::<Vec<_>>();
}

fn then_non_center_cutting_plunge_warning(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = require_state!(world.driver_sim_results.last());
    verify_non_center_cutting_plunge_warning(&sim.diagnostics)
}

// ── Target-body subset filtering, wide-shank collision, & relieved-neck slot-mill plunge ─────────

fn given_three_body_target_subset_gouge(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    let step_text = build_parametric_multi_body_step(
        "three_body_subset.step",
        &[
            ("Left Bracket", [0.0, 0.0, 0.0], [18.0, 18.0, 10.0]),
            (SECOND_BRACKET_NAME, [32.0, 12.0, 2.0], [18.0, 18.0, 10.0]),
            ("Excluded Auxiliary", [64.0, -14.0, 0.0], [18.0, 18.0, 10.0]),
        ],
    );
    let bytes = step_text.into_bytes();
    let doc = world.driver.import_step("three_body_subset.step", &bytes)?;
    world.mark_driver_exercised();
    let sha = compute_sha256_hex(&bytes);
    let target_ids: Vec<chip_cad::BodyId> = doc.bodies.iter().take(2).map(|b| b.id).collect();

    let tool = flat_endmill("t_subset_flat", 1, 6.0).build();
    let tool_id = tool.id.clone();

    let mut project = ProjectDocument::new("Target Subset Gouge");
    project.setups.clear();
    project.models.push(ModelEntry::new(
        "model_three_body",
        "three_body_subset.step",
        &sha,
    ));
    project.tools.push(tool);

    let mut setup = Setup::new("setup_subset", "Subset Setup", WorkOffsetSlot::G54);
    setup.target_bodies = target_ids;
    setup.stock = relative_box_stock_z(3.0, 1.0, 0.0, 14.0);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    let mut op = Operation::new(
        "op_subset_gouge",
        "Gouge Second Target",
        OperationKind::Facing,
    );
    op.tool_id = Some(tool_id);
    setup.operations.push(op);
    project.setups.push(setup);

    // Targeted bodies span X in `[0..50]` (center X=25), Y in `[0..30]` (center Y=15).
    // Right Bracket sits at X in `[32..50]` -> WCS `[+7..+25]`, Y in `[12..30]` -> WCS `[-3..+15]`.
    let mut tb = ToolpathBuilder::new("op_subset_gouge");
    tb.rapid_to(DVec3::new(10.0, 6.0, 10.0));
    tb.linear_to(DVec3::new(10.0, 6.0, -4.5), 300.0, MotionRole::Plunge);
    tb.linear_to(DVec3::new(22.0, 6.0, -4.5), 600.0, MotionRole::Cut);
    tb.rapid_to(DVec3::new(22.0, 6.0, 10.0));

    world.install_project(project);
    world.set_primary_model_bytes("three_body_subset.step", bytes);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cursor.sim_config.engine = Some(SimEngineKind::Heightmap);
    world.cursor.sim_plan.cl_override = Some(vec![("op_subset_gouge".to_string(), tb.finish())]);
    world.simulation.multipart.expected_gouge_part = Some(SECOND_BRACKET_NAME.to_string());
    Ok(())
}

fn given_wide_shank_deep_cut_collision(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    let tool = flat_endmill("t_wide_shank", 1, 3.175)
        .flute_length(4.0)
        .shank_diameter(6.0)
        .stickout(24.0)
        .build();
    let tool_id = tool.id.clone();

    let mut project = ProjectDocument::new("Wide Shank Collision");
    project.setups.clear();
    project.tools.push(tool);

    let mut setup = Setup::new("setup_wide_shank", "Wide Shank Setup", WorkOffsetSlot::G54);
    setup.stock = fixed_box_stock(40.0, 40.0, 16.0);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    let mut op = Operation::new(
        "op_wide_shank",
        "Deep Wide Shank Cut",
        OperationKind::Facing,
    );
    op.tool_id = Some(tool_id);
    setup.operations.push(op);
    project.setups.push(setup);

    // Cut 9 mm deep into solid stock with only 4 mm flute length and 6 mm oversized shank!
    let mut tb = ToolpathBuilder::new("op_wide_shank");
    tb.rapid_to(DVec3::new(-10.0, 0.0, 10.0));
    tb.linear_to(DVec3::new(-10.0, 0.0, -9.0), 250.0, MotionRole::Plunge);
    tb.linear_to(DVec3::new(10.0, 0.0, -9.0), 500.0, MotionRole::Cut);
    tb.rapid_to(DVec3::new(10.0, 0.0, 10.0));

    world.install_project(project);
    world.cad_doc = Some(chip_cad::CadDocument::empty());
    world.active_setup_idx = 0;
    world.cursor.sim_config.engine = Some(SimEngineKind::Heightmap);
    world.cursor.sim_plan.cl_override = Some(vec![("op_wide_shank".to_string(), tb.finish())]);
    Ok(())
}

define_capture_verifiers! {
    /// Verifies `diagnostics` contains a critical `FluteLengthExceeded` collision from an oversized shank.
    pub fn verify_wide_shank_collision(diagnostics: &[SimDiagnostic]) =>
        diagnostics.iter().any(|d| {
            d.kind == SimIssueKind::FluteLengthExceeded
                && d.severity == SimSeverity::CriticalError
                && d.message.to_ascii_lowercase().contains("shank")
        }),
        "expected critical wide-shank FluteLengthExceeded diagnostic, got {:?}",
        diagnostics
            .iter()
            .map(|d| (d.kind, d.severity, d.message.as_str()))
            .collect::<Vec<_>>();
}

fn then_wide_shank_collision_diagnostic(world: &mut BddWorld) -> Result<(), StepError> {
    let sim = require_state!(world.driver_sim_results.last());
    verify_wide_shank_collision(&sim.diagnostics)
}

fn given_relieved_neck_slot_mill_plunge_fault(world: &mut BddWorld) -> Result<(), StepError> {
    world.reset_contextual_project();
    let tool = crate::builders::tools::slot_mill("t_slot_plunge", 1, 12.0, 3.0, 4.0, 20.0);
    let tool_id = tool.id.clone();

    let mut project = ProjectDocument::new("Slot Mill Plunge Fault");
    project.setups.clear();
    project.tools.push(tool);

    let mut setup = Setup::new(
        "setup_slot_plunge",
        "Slot Plunge Setup",
        WorkOffsetSlot::G54,
    );
    setup.stock = fixed_box_stock(40.0, 40.0, 14.0);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    let mut op = Operation::new(
        "op_slot_plunge",
        "Slot Vertical Plunge",
        OperationKind::Facing,
    );
    op.tool_id = Some(tool_id);
    setup.operations.push(op);
    project.setups.push(setup);

    let mut tb = ToolpathBuilder::new("op_slot_plunge");
    tb.rapid_to(DVec3::new(0.0, 0.0, 10.0));
    tb.linear_to(DVec3::new(0.0, 0.0, -3.5), 200.0, MotionRole::Plunge);
    tb.linear_to(DVec3::new(10.0, 0.0, -3.5), 500.0, MotionRole::Cut);
    tb.rapid_to(DVec3::new(10.0, 0.0, 10.0));

    world.install_project(project);
    world.cad_doc = Some(chip_cad::CadDocument::empty());
    world.active_setup_idx = 0;
    world.cursor.sim_config.engine = Some(SimEngineKind::Heightmap);
    world.cursor.sim_plan.cl_override = Some(vec![("op_slot_plunge".to_string(), tb.finish())]);
    Ok(())
}
