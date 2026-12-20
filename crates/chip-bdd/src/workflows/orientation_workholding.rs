//! Driver-agnostic orientation, stock placement, and workholding project builders, geometry
//! inspectors, and typed request/outcome contracts shared by composable BDD steps and drivers.

use chip_cad::CadDocument;
#[cfg(test)]
use chip_cam::FixtureGridPattern;
use chip_cam::{
    AxisAnchor, BoxAnchor27, FacingParams, FixtureKind, FixturePlatePreset, HeightReference,
    HeightSpec, MachiningBoundaryMode, Operation, OperationKind, OperationRotaryMode,
    RotaryAxisKind, RotaryChuckKind, RotaryDriveMode, RotaryFixturePreset, RotaryJawOrientation,
    Setup, SetupModelTransform, StockAxis, StockTransform, StrategyParams, WcsOriginMode,
    WorkOffsetSlot, resolve_setup_fixtures_parametric,
};
use chip_fixtures::sample_rotary_shaft_stl_bytes;
use chip_math::{DVec2, DVec3, DisplayUnit, ParamLength};
use chip_project::{FixturePlateWorkflowConfig, FlipAxis, FlipJigPinCount, ProjectDocument};

use crate::{
    builders::{
        project::{
            ProjectBuilder, adaptive_3d_op, build_plate_project_and_doc, facing_op,
            fixed_cylinder_stock, relative_box_stock,
        },
        tools::find_flat_endmill_id,
    },
    driver::DriverModelPoseSpec,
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

/// Captured geometry and simulation metrics for built-in 4th-axis rotary module fixtures.
#[derive(Debug, Clone)]
pub struct RotaryFixtureOutcome {
    pub default_chuck_is_four_jaw: bool,
    pub applied_chuck_kind: RotaryChuckKind,
    pub applied_jaw_orientation: RotaryJawOrientation,
    pub has_tailstock: bool,
    pub resolved_triangle_count: usize,
    pub resolved_span_u_mm: f64,
    #[cfg(test)]
    pub encroaching_fixture_collisions: usize,
    #[cfg(test)]
    pub safe_fixture_collisions: usize,
}

/// Request parameters for verifying SMW 20mm staggered default grid, `"makera-z1"` alias
/// resolution, and opposite-end/side balanced clamps.
#[derive(Debug, Clone)]
pub struct SmwAliasClampsRequest {
    pub part_size_xyz_mm: [f64; 3],
    pub flip_axis: FlipAxis,
}

/// Captured metrics for SMW 20mm staggered default grid, alias resolution, and opposing clamps.
#[cfg(test)]
#[allow(dead_code)]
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

/// Captured metrics for independent per-setup model orientation, carryover simulation, and Undo.
#[cfg(test)]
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

/// Captured metrics for arbitrary oriented/tilted stock volumetric promotion and round-trip.
#[cfg(test)]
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

/// Builds a 4th-axis rotary fixture project configured either for a safe-clearance pass or for a
/// toolpath deliberately encroaching into the rotary chuck/headstock assembly.
pub(crate) fn build_rotary_fixture_project(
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

/// Resolves the parametric rotary fixture mesh in WCS and returns `(triangle_count, span_u_mm)`.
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

/// Inspects modular fixture-plate clamps and returns `(clamp_count, inward_unit_dot)`.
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

/// Builds a parametric plate project and modular fixture-plate flip wizard configuration.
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

/// Builds a two-setup project sharing one 3D part model with stock carryover from Setup 1 to
/// Setup 2.
pub(crate) fn build_two_setup_model_pose_project(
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

/// Builds a setup with facing and 3D adaptive roughing operations ready for arbitrary stock
/// orientation and translation.
pub(crate) fn build_oriented_stock_project(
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
