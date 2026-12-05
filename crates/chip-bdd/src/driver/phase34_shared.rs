//! Shared Phase 34 (`M128–M131`) BDD geometry/project builders and verification helpers reused
//! across `InProcessDriver`, `CliDriver`, and `GuiDriver`.

use chip_cad::{CadDocument, CadKernel, MonstertruckKernel};
use chip_cam::{
    AxisAnchor, BoxAnchor27, FacingParams, FixtureKind, HeightReference, HeightSpec,
    MachiningBoundaryMode, Operation, OperationKind, OperationRotaryMode, RotaryAxisKind,
    RotaryDriveMode, RotaryFixturePreset, Setup, SetupModelTransform, StockAxis, StockConfig,
    StockTransform, StrategyParams, WcsOriginMode, WorkOffsetSlot,
    resolve_setup_fixtures_parametric,
};
use chip_fixtures::sample_rotary_shaft_stl_bytes;
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3, DisplayUnit, ParamLength};
use chip_project::{
    FixturePlateWorkflowConfig, FlipAxis, FlipJigPinCount, ModelEntry, ProjectDocument,
    compute_sha256_hex,
};
use chip_sim::{SimDiagnostic, SimIssueKind};
use chip_tools::{CutterGeometry, ToolId, default_starter_tool_library};

use crate::{
    driver::{
        DriverOrientedStockRequest, DriverPerSetupModelPoseRequest, DriverRotaryFixtureRequest,
    },
    registry::StepError,
    steps::cad::build_parametric_plate_step,
};

/// Builds a parametric STEP rectangular block (`lx × ly × lz`, `Z ∈ [0, lz]`) plus parsed `CadDocument`.
pub(crate) fn build_block_step_and_doc(
    lx: f64,
    ly: f64,
    lz: f64,
) -> Result<(String, CadDocument), StepError> {
    let step_text = build_parametric_plate_step("part.step", [lx, ly, lz], 0.0, &[], &[], false)?;
    let doc = MonstertruckKernel
        .load_step_bytes("part.step", step_text.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load parametric block STEP: {e}")))?;
    Ok((step_text, doc))
}

/// Finds the first flat endmill ID around 4–8 mm (or any flat endmill) from `project.tools`.
pub(crate) fn pick_flat_endmill_id(project: &ProjectDocument) -> Result<ToolId, StepError> {
    project
        .tools
        .iter()
        .find(|t| {
            matches!(t.geometry, CutterGeometry::FlatEndmill { diameter_mm, .. } if (4.0..=8.0).contains(&diameter_mm))
        })
        .or_else(|| {
            project
                .tools
                .iter()
                .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        })
        .map(|t| t.id.clone())
        .ok_or_else(|| StepError::Execution("no flat endmill in starter tool library".to_string()))
}

/// Builds a 4th-axis rotary project + shaft STL bytes for `exercise_rotary_module_fixture`.
///
/// When `encroach_chuck` is `true`, the facing operation's `-X` boundary extends past the stock's
/// chuck-side end directly into the rotary chuck & stepped jaws; when `false`, negative X insets
/// keep all passes safely over the center of the cylindrical blank.
pub(crate) fn build_rotary_fixture_project(
    req: &DriverRotaryFixtureRequest,
    encroach_chuck: bool,
) -> Result<(ProjectDocument, CadDocument, Vec<u8>), StepError> {
    let stl_bytes = sample_rotary_shaft_stl_bytes();
    let cad_doc = chip_cad::load_mesh_cad_document(
        "shaft.stl",
        &stl_bytes,
        &chip_cad::MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load sample rotary shaft STL: {e}")))?;

    let mut project = ProjectDocument::new("Phase 34 Rotary Module Fixture");
    project.machine_id = Some(match req.preset {
        RotaryFixturePreset::MakeraZ14thAxis => "carvera-z1".to_string(),
        RotaryFixturePreset::CarveraAir4thAxis | RotaryFixturePreset::Custom => {
            "carvera-air".to_string()
        }
    });
    project.tools = default_starter_tool_library().tools;
    project.models.push(ModelEntry::new(
        "model_shaft",
        "shaft.stl",
        compute_sha256_hex(&stl_bytes),
    ));

    let tool_id = pick_flat_endmill_id(&project)?;
    let stock_r = 0.5 * req.stock_diameter_mm;
    let setup = &mut project.setups[0];
    setup.name = "Rotary 4th-Axis Setup".to_string();
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Center,
            y: AxisAnchor::Center,
            z: AxisAnchor::Center,
        },
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(req.stock_diameter_mm),
        length: ParamLength::from_mm(req.stock_length_mm),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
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
        // Drive cutting passes past +L/2 directly into the +X rotary tailstock assembly.
        fp.boundary.model_bounds_offset_x_neg = ParamLength::from_mm(-22.0);
        fp.boundary.model_bounds_offset_x_pos = ParamLength::from_mm(40.0);
    } else {
        // Stay cleanly over the middle of the bar stock, well clear of chuck jaws and tailstock.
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

/// Counts `SimIssueKind::FixtureCollision` diagnostics.
pub(crate) fn count_fixture_collisions(diags: &[SimDiagnostic]) -> usize {
    diags
        .iter()
        .filter(|d| matches!(d.kind, SimIssueKind::FixtureCollision))
        .count()
}

/// Counts `SimIssueKind::RapidIntoStock` diagnostics.
pub(crate) fn count_rapid_crashes(diags: &[SimDiagnostic]) -> usize {
    diags
        .iter()
        .filter(|d| matches!(d.kind, SimIssueKind::RapidIntoStock))
        .count()
}

/// Computes the resolved triangle count and axial U span of the first `RotaryModule` fixture in `setup`.
pub(crate) fn inspect_rotary_fixture_geometry(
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

/// Computes `(clamp_count, clamp_inward_dot)` for the first `FixturePlate` on `setup`.
pub(crate) fn inspect_plate_opposing_clamps(setup: &Setup) -> Result<(usize, f64), StepError> {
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

/// Builds a fresh project & `FixturePlateWorkflowConfig` for Scenario 2 (`SMW 20mm` + 2 clamps).
pub(crate) fn build_smw_plate_flip_project(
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
    let (step_text, cad_doc) = build_block_step_and_doc(lx, ly, lz)?;
    let mut project = ProjectDocument::new("Phase 34 SMW Staggered Clamps");
    project.tools = default_starter_tool_library().tools;
    project.models.push(ModelEntry::new(
        "model_part",
        "part.step",
        compute_sha256_hex(step_text.as_bytes()),
    ));
    project.setups[0].stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(4.0),
        side_neg_x: ParamLength::from_mm(4.0),
        side_pos_y: ParamLength::from_mm(4.0),
        side_neg_y: ParamLength::from_mm(4.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(1.5),
        bottom_offset_z: ParamLength::from_mm(3.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };

    let cfg = FixturePlateWorkflowConfig {
        plate_preset: chip_cam::FixturePlatePreset::SmwMetric20mm,
        flip_axis,
        pin_count: FlipJigPinCount::default(),
        clamp_count: 2,
        ..FixturePlateWorkflowConfig::default()
    };
    Ok((project, cad_doc, step_text, cfg))
}

/// Builds a two-setup carryover project sharing one 3D STEP block for Scenario 3.
pub(crate) fn build_two_setup_model_pose_project(
    req: &DriverPerSetupModelPoseRequest,
) -> Result<(ProjectDocument, CadDocument, String), StepError> {
    let [lx, ly, lz] = req.part_size_xyz_mm;
    let (step_text, cad_doc) = build_block_step_and_doc(lx, ly, lz)?;

    let mut project = ProjectDocument::new("Phase 34 Per-Setup Model Pose");
    project.tools = default_starter_tool_library().tools;
    project.models.push(ModelEntry::new(
        "model_part",
        "part.step",
        compute_sha256_hex(step_text.as_bytes()),
    ));
    let tool_id = pick_flat_endmill_id(&project)?;

    let stock_cfg = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(4.0),
        side_neg_x: ParamLength::from_mm(4.0),
        side_pos_y: ParamLength::from_mm(4.0),
        side_neg_y: ParamLength::from_mm(4.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(2.0),
        bottom_offset_z: ParamLength::from_mm(2.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };

    // Setup 1 (Op 1, G54): Face top stock down to model top.
    let s1 = &mut project.setups[0];
    s1.id = "setup_1".to_string();
    s1.name = "Setup 1 (Op 1)".to_string();
    s1.wcs_slot = WorkOffsetSlot::G54;
    s1.stock = stock_cfg.clone();
    let mut op1 = Operation::new("op1_face", "Op 1 Facing", OperationKind::Facing);
    op1.tool_id = Some(tool_id.clone());
    op1.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op1.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op1.passes.max_stepdown = ParamLength::from_mm(1.5);
    op1.strategy = Some(StrategyParams::Facing(FacingParams {
        stepover: ParamLength::from_mm(3.0),
        ..FacingParams::default()
    }));
    s1.operations.push(op1);

    // Setup 2 (Op 2, G55): Carries over stock from Setup 1 and faces the flipped side.
    let mut s2 = Setup::new("setup_2", "Setup 2 (Op 2)", WorkOffsetSlot::G55);
    s2.stock = stock_cfg;
    s2.carryover_from_setup_id = Some("setup_1".to_string());
    let mut op2 = Operation::new("op2_face", "Op 2 Facing", OperationKind::Facing);
    op2.tool_id = Some(tool_id);
    op2.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op2.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op2.passes.max_stepdown = ParamLength::from_mm(1.5);
    op2.strategy = Some(StrategyParams::Facing(FacingParams {
        stepover: ParamLength::from_mm(3.0),
        ..FacingParams::default()
    }));
    s2.operations.push(op2);
    project.setups.push(s2);

    Ok((project, cad_doc, step_text))
}

/// Computes the desired Setup 1 and Setup 2 `SetupModelTransform` poses from `req`.
pub(crate) fn compute_per_setup_poses(
    req: &DriverPerSetupModelPoseRequest,
    cad_doc: &CadDocument,
) -> Result<(SetupModelTransform, SetupModelTransform), StepError> {
    let pivot = cad_doc.aabb_mm.center();
    let pose1 = SetupModelTransform::IDENTITY
        .rotated_axis_angle_deg(
            DVec3::from_array(req.setup1_axis),
            req.setup1_angle_deg,
            pivot,
        )
        .map_err(|e| StepError::Execution(format!("compute setup1 axis-angle pose: {e}")))?
        .translated_by(DVec3::from_array(req.setup1_translate_mm));
    let pose2 = SetupModelTransform::with_euler_deg(req.setup2_euler_deg, req.setup2_translate_mm);
    pose2
        .validate()
        .map_err(|e| StepError::Execution(format!("validate setup2 pose: {e}")))?;
    Ok((pose1, pose2))
}

/// Builds a project with generous stock, Facing, and 3D Adaptive roughing for Scenario 4
/// (oriented/tilted stock with automatic Tri-Dexel promotion).
pub(crate) fn build_oriented_stock_project(
    req: &DriverOrientedStockRequest,
) -> Result<(ProjectDocument, CadDocument, String, StockTransform), StepError> {
    let [lx, ly, lz] = req.part_size_xyz_mm;
    let (step_text, cad_doc) = build_block_step_and_doc(lx, ly, lz)?;

    let mut project = ProjectDocument::new("Phase 34 Oriented Stock");
    project.tools = default_starter_tool_library().tools;
    project.models.push(ModelEntry::new(
        "model_part",
        "part.step",
        compute_sha256_hex(step_text.as_bytes()),
    ));
    let tool_id = pick_flat_endmill_id(&project)?;

    let setup = &mut project.setups[0];
    setup.name = "Tilted Stock Setup".to_string();
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(req.stock_margin_xy_mm),
        side_neg_x: ParamLength::from_mm(req.stock_margin_xy_mm),
        side_pos_y: ParamLength::from_mm(req.stock_margin_xy_mm),
        side_neg_y: ParamLength::from_mm(req.stock_margin_xy_mm),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(req.stock_margin_top_mm),
        bottom_offset_z: ParamLength::from_mm(req.stock_margin_bottom_mm),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };

    // Op 1: Facing clears sloped top of oriented blank down to model top + 0.5 mm.
    let mut face_op = Operation::new("op_face", "Face Sloped Top", OperationKind::Facing);
    face_op.tool_id = Some(tool_id.clone());
    face_op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    face_op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.5);
    face_op.passes.max_stepdown = ParamLength::from_mm(2.0);
    face_op.strategy = Some(StrategyParams::Facing(FacingParams {
        stepover: ParamLength::from_mm(3.5),
        ..FacingParams::default()
    }));
    setup.operations.push(face_op);

    // Op 2: 3D Adaptive roughing clears around the part inside the oriented blank.
    let mut rough_op = Operation::new("op_rough3d", "3D Adaptive Rough", OperationKind::Adaptive3D);
    rough_op.tool_id = Some(tool_id);
    rough_op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.5);
    rough_op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -3.0);
    rough_op.passes.max_stepdown = ParamLength::from_mm(3.0);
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
