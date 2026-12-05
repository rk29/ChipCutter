//! Extended Setup, WCS, Stock, Height Hierarchy, Workholding Fixtures, Keep-Out Regions,
//! Workholding Wizards, and 4th-Axis Rotary Setup BDD steps (Domain 3).

use std::collections::HashMap;

use chip_cad::{CadDocument, CadKernel, MonstertruckKernel, SelectionBinding};
use chip_cam::{
    AdaptiveClearingParams, BoxAnchor27, CamError, FixedBoxXyAlign, FixedBoxZAlign, FixtureKind,
    GeneratedToolpath, GeometrySelectionItem, HeightReference, HeightSpec, MotionRole, Operation,
    OperationKind, PocketStrategyKind, ResolvedRotaryConfig, ResolvedSetup, ResolvedStockGeometry,
    RotaryAxisKind, RotaryConfig, RotaryDirection, RotaryDriveMode, SegmentMotion3D, Setup,
    SharedAvoidRegion, StockAxis, StockConfig, StrategyParams, ViseClampAxis, WcsFeaturePointRef,
    WcsOrientationMode, WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{
    Aabb2, Aabb3, ArcPolyline2D, ArcSegment2D, DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3,
    DisplayUnit, ParamLength,
};
use chip_project::{
    DiagnosticSeverity, FlipAxis, FlipJigConfig, FlipJigPinCount, ModelEntry, ModelRole,
    ProjectDocument, ProjectValidationReport, SoftJawBoltPattern, SoftJawConfig, SoftJawOutputMode,
    compute_sha256_hex,
};
use chip_sketch::{SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef};
use chip_tools::{CutterGeometry, ToolId, default_starter_tool_library};

use crate::{
    driver::{DriverFlipJigOutcome, DriverGenerateRequest, DriverSoftJawOutcome},
    registry::{StepError, StepRegistry},
    steps::cad::build_parametric_plate_step,
    world::BddWorld,
};

/// Dedicated Domain 3 BDD scenario state stored on `BddWorld`.
#[derive(Debug, Default)]
pub struct SetupsExtState {
    pub part_size_xyz_mm: [f64; 3],
    pub wcs_anchor: Option<BoxAnchor27>,
    pub wcs_extra_offset_mm: DVec3,
    pub wcs_margins_xy_z: [f64; 6],
    pub resolved_setup: Option<ResolvedSetup>,
    pub baseline_resolved_setup: Option<ResolvedSetup>,
    pub stock_mode_checks: Vec<(String, ResolvedStockGeometry, StockExpectation)>,
    pub validation_reports: Vec<(String, ProjectValidationReport)>,
    pub last_generation_failed: Option<bool>,
    pub last_generation_errors: Vec<String>,
    pub fixture_model_id: Option<String>,
    pub keepout_box_aabb_wcs: Option<Aabb2>,
    pub keepout_clearance_mm: f64,
    pub keepout_tool_radius_mm: f64,
    pub flip_jig_config: Option<FlipJigConfig>,
    pub flip_jig_outcome: Option<DriverFlipJigOutcome>,
    pub soft_jaw_config: Option<SoftJawConfig>,
    pub soft_jaw_outcome: Option<DriverSoftJawOutcome>,
    pub rotary_expected: Option<RotaryExpectation>,
}

/// Expected stock bounds used to verify RelativeBox, FixedBox, RelativeCylinder, and FixedCylinder.
#[derive(Debug, Clone)]
pub struct StockExpectation {
    pub expected_size_xyz: Option<DVec3>,
    pub expected_cylinder_axis: Option<StockAxis>,
    pub expected_radius_mm: Option<f64>,
    pub expected_length_mm: Option<f64>,
}

/// Expected resolved 4th-axis rotary kinematics parameters.
#[derive(Debug, Clone)]
pub struct RotaryExpectation {
    pub axis: RotaryAxisKind,
    pub expected_letter: char,
    pub expected_center_wcs: DVec3,
    pub clearance_radial_offset_mm: f64,
    pub chuck_length_mm: f64,
    pub chuck_diameter_mm: f64,
    pub chuck_end_positive: bool,
}

pub fn register(reg: &mut StepRegistry) {
    // ── WCS orientation & origin ───────────────────────────────────────────────────────────────
    reg.given(
        "a 3D part model placed inside raw stock with generated dimensions",
        given_3d_part_in_raw_stock,
    );
    reg.when(
        "I anchor the setup work coordinate system to a stock box point with a generated XYZ offset",
        when_anchor_wcs_to_stock_box_with_offset,
    );
    reg.then(
        "the resolved work coordinate system places the anchored stock point shifted by the generated offset at the origin",
        then_wcs_places_shifted_anchor_at_origin,
    );
    reg.then(
        "the resolved part bounds match the generated model dimensions relative to the shifted work coordinate system",
        then_part_bounds_match_generated_dims_in_wcs,
    );

    reg.given(
        "a pure-2D project with no 3D CAD model",
        given_pure_2d_project_without_3d_model,
    );
    reg.when(
        "I configure the setup work coordinate system to reference a 3D CAD feature and validate the project",
        when_configure_3d_cad_feature_wcs_on_pure_2d_and_validate,
    );
    reg.then(
        "project validation fails with a clear work coordinate system error",
        then_validation_fails_with_wcs_error,
    );

    // ── Stock modes & validation ───────────────────────────────────────────────────────────────
    reg.given(
        "a 3D part model with generated dimensions",
        given_3d_part_model,
    );
    reg.when(
        "I resolve the setup across relative box, fixed box, and cylindrical stock modes",
        when_resolve_setup_across_stock_modes,
    );
    reg.then(
        "each stock mode computes exact setup stock bounds matching the generated parameters",
        then_stock_modes_compute_exact_bounds,
    );
    reg.when(
        "I configure fixed stock smaller than the part or with non-positive dimensions and validate the project",
        when_configure_invalid_fixed_stock_and_validate,
    );
    reg.then(
        "project validation fails with stock dimension errors",
        then_validation_fails_with_stock_dimension_errors,
    );

    reg.given(
        "a multi-setup project with a 3D part model",
        given_multi_setup_project_with_3d_part,
    );
    reg.when(
        "I configure stock carryover to reference the same setup or a later setup and validate the project",
        when_configure_invalid_carryover_and_validate,
    );
    reg.then(
        "project validation fails with stock carryover ordering errors",
        then_validation_fails_with_carryover_ordering_errors,
    );

    // ── Height hierarchy validation ────────────────────────────────────────────────────────────
    reg.given(
        "a setup with a 3D part model and a machining operation",
        given_setup_with_3d_part_and_operation,
    );
    reg.when(
        "I invert an operation Z height plane order and validate and attempt toolpath generation",
        when_invert_height_planes_validate_and_generate,
    );
    reg.then(
        "project validation rejects the inverted Z height planes",
        then_validation_rejects_inverted_heights,
    );
    reg.then(
        "toolpath generation fails before producing a toolpath",
        then_toolpath_generation_failed_without_toolpath,
    );

    // ── Workholding fixtures & reusable keep-out regions ───────────────────────────────────────
    reg.when(
        "I add workholding fixtures and a fixture-role model extending beyond the part",
        when_add_workholding_fixtures_and_fixture_model,
    );
    reg.then(
        "the resolved target part bounds match only the target part model without fixture pollution",
        then_target_part_bounds_unpolluted_by_fixtures,
    );
    reg.then(
        "project validation recognizes the fixture-role model as workholding rather than a target part",
        then_validation_recognizes_fixture_role_model,
    );

    reg.given(
        "a setup with a 3D part model and two machining operations over the same face",
        given_setup_with_two_ops_over_same_face,
    );
    reg.given(
        "a reusable keep-out region placed inside the machining area with a positive clearance margin",
        given_reusable_keepout_region_inside_machining_area,
    );
    reg.when(
        "I link the reusable keep-out region to both operations",
        when_link_reusable_keepout_to_both_ops,
    );
    reg.then(
        "cutting passes in every linked operation stay outside the keep-out region by at least the generated clearance margin",
        then_linked_ops_cutting_passes_stay_outside_keepout,
    );

    reg.given(
        "a setup with a 3D part model and a reusable keep-out region",
        given_setup_with_part_and_reusable_keepout,
    );
    reg.when(
        "I configure a negative clearance margin on the keep-out region and validate the project",
        when_set_negative_keepout_clearance_and_validate,
    );
    reg.then(
        "project validation fails with a keep-out clearance margin error",
        then_validation_fails_with_keepout_clearance_error,
    );

    // ── Workholding automation wizards ─────────────────────────────────────────────────────────
    reg.given(
        "a setup with a 3D part model ready for two-sided machining",
        given_setup_ready_for_two_sided_machining,
    );
    reg.when(
        "I run the Flip-Jig Wizard with generated pin diameter, pin count, and flip axis",
        when_run_flip_jig_wizard,
    );
    reg.then(
        "the generated dowel registration holes lie outside the part silhouette and remain invariant under a 180-degree flip",
        then_flip_jig_pins_outside_part_and_flip_invariant,
    );
    reg.then(
        "the wizard creates a paired 180-degree flipped setup with stock carryover and matching dowel keep-out bodies",
        then_flip_jig_creates_paired_carryover_setup,
    );

    reg.given(
        "a setup with a 3D part model ready for vise clamping",
        given_setup_ready_for_vise_clamping,
    );
    reg.when(
        "I run the Auto Soft-Jaw Wizard with generated jaw dimensions, grip depth, and part clearance",
        when_run_soft_jaw_wizard,
    );
    reg.then(
        "the wizard creates a machinable soft-jaw setup with clamping pocket geometry and machining operations",
        then_soft_jaw_creates_machinable_setup,
    );
    reg.then(
        "the generated fixed and movable 3D-printable jaw meshes are valid closed triangle meshes",
        then_soft_jaw_stls_are_closed_meshes,
    );

    // ── 4th-axis rotary setup configuration ────────────────────────────────────────────────────
    reg.given(
        "a 3D part model inside cylindrical stock with generated dimensions",
        given_3d_part_inside_cylindrical_stock,
    );
    reg.when(
        "I enable a 4th-axis rotary setup with generated axis, centerline offset, clearance offset, and chuck dimensions",
        when_enable_rotary_setup,
    );
    reg.then(
        "the resolved setup establishes the expected rotary centerline, clearance radius outside the stock, and chuck keep-out zone",
        then_rotary_setup_establishes_centerline_clearance_and_chuck,
    );

    reg.given(
        "a standard 3-axis setup with a 3D part model",
        given_standard_3axis_setup_with_3d_part,
    );
    reg.when(
        "I assign a 4th-axis rotary operation to the 3-axis setup and validate the project",
        when_assign_rotary_op_to_3axis_setup_and_validate,
    );
    reg.then(
        "project validation fails with a rotary setup requirement error",
        then_validation_fails_with_rotary_requirement_error,
    );
}

// ── Shared builders ──────────────────────────────────────────────────────────────────────────────

fn build_plate_project_and_doc(
    lx: f64,
    ly: f64,
    lz: f64,
    project_name: &str,
    model_filename: &str,
) -> Result<(ProjectDocument, CadDocument, Vec<u8>), StepError> {
    let step = build_parametric_plate_step(model_filename, [lx, ly, lz], 0.0, &[], &[], false)?;
    let doc = MonstertruckKernel
        .load_step_bytes(model_filename, step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load plate STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());
    let mut project = ProjectDocument::new(project_name);
    project
        .models
        .push(ModelEntry::new("part_model_1", model_filename, &sha));
    let starter = default_starter_tool_library();
    for t in &starter.tools {
        project.ensure_tool_embedded(t);
    }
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
        .ok_or_else(|| StepError::Execution("no flat endmill in project tools".to_string()))
}

fn find_ball_endmill_id(project: &ProjectDocument) -> Result<ToolId, StepError> {
    project
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. }))
        .map(|t| t.id.clone())
        .ok_or_else(|| StepError::Execution("no ball endmill in project tools".to_string()))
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

// ── Scenario 1 & 2: WCS Orientation & Origin ─────────────────────────────────────────────────────

fn given_3d_part_in_raw_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("wcs_part_x_mm", 40.0, 90.0, 2.0);
    let ly = world.rng.f64_step("wcs_part_y_mm", 32.0, 72.0, 2.0);
    let lz = world.rng.f64_step("wcs_part_z_mm", 10.0, 22.0, 1.0);
    let side_px = world.rng.f64_step("wcs_stock_pos_x_mm", 1.5, 5.0, 0.5);
    let side_nx = world.rng.f64_step("wcs_stock_neg_x_mm", 1.5, 5.0, 0.5);
    let side_py = world.rng.f64_step("wcs_stock_pos_y_mm", 1.5, 5.0, 0.5);
    let side_ny = world.rng.f64_step("wcs_stock_neg_y_mm", 1.5, 5.0, 0.5);
    let top_z = world.rng.f64_step("wcs_stock_top_z_mm", 0.5, 3.0, 0.5);
    let bot_z = world.rng.f64_step("wcs_stock_bot_z_mm", 0.5, 3.0, 0.5);

    let (mut project, doc, step_bytes) =
        build_plate_project_and_doc(lx, ly, lz, "WCS & Stock Setup Project", "bdd_wcs_part.step")?;
    project.setups[0].stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(side_px),
        side_neg_x: ParamLength::from_mm(side_nx),
        side_pos_y: ParamLength::from_mm(side_py),
        side_neg_y: ParamLength::from_mm(side_ny),
        symmetric_xy: false,
        top_offset_z: ParamLength::from_mm(top_z),
        bottom_offset_z: ParamLength::from_mm(bot_z),
        sheet_thickness_z: ParamLength::from_mm(lz + top_z + bot_z),
        round_increment_mm: None,
    };
    let baseline = project.setups[0]
        .resolve_with_sketches(&doc, &project.sketches, project.display_units)
        .map_err(|e| StepError::Execution(format!("baseline setup resolve: {e}")))?;

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("bdd_wcs_part.step", step_bytes);
    world.setups_ext.part_size_xyz_mm = [lx, ly, lz];
    world.setups_ext.wcs_margins_xy_z = [side_nx, side_px, side_ny, side_py, bot_z, top_z];
    world.setups_ext.baseline_resolved_setup = Some(baseline);
    Ok(())
}

fn when_anchor_wcs_to_stock_box_with_offset(world: &mut BddWorld) -> Result<(), StepError> {
    let anchors = BoxAnchor27::all_27();
    let anchor = world
        .rng
        .pick("wcs_stock_box_anchor", &anchors)
        .copied()
        .ok_or_else(|| StepError::Execution("empty BoxAnchor27 list".to_string()))?;
    let off_x = world.rng.f64_step("wcs_offset_x_mm", -12.0, 12.0, 0.5);
    let off_y = world.rng.f64_step("wcs_offset_y_mm", -12.0, 12.0, 0.5);
    let off_z = world.rng.f64_step("wcs_offset_z_mm", -6.0, 6.0, 0.5);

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

    let setup = &mut project.setups[0];
    setup.wcs.orientation = WcsOrientationMode::ModelOrientation {
        flip_z: false,
        flip_x: false,
        clock_90: 0,
        extra_z_rot_deg: 0.0,
    };
    setup.wcs.origin = WcsOriginMode::StockBoxPoint { anchor };
    setup.wcs.additional_offset_wcs = [
        ParamLength::from_mm(off_x),
        ParamLength::from_mm(off_y),
        ParamLength::from_mm(off_z),
    ];

    let resolved = world.driver.resolve_setup(&project, 0, doc, model_ref)?;
    world.mark_driver_exercised();

    world.project = Some(project);
    world.setups_ext.wcs_anchor = Some(anchor);
    world.setups_ext.wcs_extra_offset_mm = DVec3::new(off_x, off_y, off_z);
    world.setups_ext.resolved_setup = Some(resolved);
    Ok(())
}

/// Verifies that `anchor.eval_on_aabb(stock_aabb_wcs) + extra_offset_wcs == (0, 0, 0)`.
/// Exposed publicly for negative unit tests.
pub fn verify_wcs_shifted_anchor_at_origin(
    resolved: &ResolvedSetup,
    anchor: BoxAnchor27,
    extra_offset_mm: DVec3,
) -> Result<(), StepError> {
    let stock_aabb = resolved.stock.aabb_wcs();
    let anchored_pt_in_wcs = anchor.eval_on_aabb(&stock_aabb);
    let shifted_pt = anchored_pt_in_wcs + extra_offset_mm;
    let err = shifted_pt.length();
    if err > 1e-4 {
        return Err(StepError::Assertion(format!(
            "anchored stock box point ({:.4}, {:.4}, {:.4}) + offset ({:.4}, {:.4}, {:.4}) = ({:.4}, {:.4}, {:.4}), expected (0, 0, 0) (err={err:.6} mm)",
            anchored_pt_in_wcs.x,
            anchored_pt_in_wcs.y,
            anchored_pt_in_wcs.z,
            extra_offset_mm.x,
            extra_offset_mm.y,
            extra_offset_mm.z,
            shifted_pt.x,
            shifted_pt.y,
            shifted_pt.z,
        )));
    }
    let origin_roundtrip = resolved
        .frame
        .world_to_local_point(resolved.frame.origin_mm);
    if origin_roundtrip.length() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "frame origin round-trip failed: got {origin_roundtrip:?}"
        )));
    }
    Ok(())
}

fn then_wcs_places_shifted_anchor_at_origin(world: &mut BddWorld) -> Result<(), StepError> {
    let resolved = world
        .setups_ext
        .resolved_setup
        .as_ref()
        .ok_or_else(|| StepError::MissingState("resolved_setup".to_string()))?;
    let anchor = world
        .setups_ext
        .wcs_anchor
        .ok_or_else(|| StepError::MissingState("wcs_anchor".to_string()))?;
    verify_wcs_shifted_anchor_at_origin(resolved, anchor, world.setups_ext.wcs_extra_offset_mm)
}

fn then_part_bounds_match_generated_dims_in_wcs(world: &mut BddWorld) -> Result<(), StepError> {
    let resolved = world
        .setups_ext
        .resolved_setup
        .as_ref()
        .ok_or_else(|| StepError::MissingState("resolved_setup".to_string()))?;
    let [lx, ly, lz] = world.setups_ext.part_size_xyz_mm;
    let [nx, px, ny, py, bz, tz] = world.setups_ext.wcs_margins_xy_z;
    let part_sz = resolved.model_aabb_wcs.size();
    let expected_part = DVec3::new(lx, ly, lz);
    if (part_sz - expected_part).abs().max_element() > 5e-2 {
        return Err(StepError::Assertion(format!(
            "resolved model size {part_sz:?} does not match generated {expected_part:?}"
        )));
    }
    let stock_aabb = resolved.stock.aabb_wcs();
    let model_aabb = resolved.model_aabb_wcs;
    let actual_margins = [
        model_aabb.min.x - stock_aabb.min.x,
        stock_aabb.max.x - model_aabb.max.x,
        model_aabb.min.y - stock_aabb.min.y,
        stock_aabb.max.y - model_aabb.max.y,
        model_aabb.min.z - stock_aabb.min.z,
        stock_aabb.max.z - model_aabb.max.z,
    ];
    let expected_margins = [nx, px, ny, py, bz, tz];
    for (idx, (act, exp)) in actual_margins
        .iter()
        .zip(expected_margins.iter())
        .enumerate()
    {
        if (act - exp).abs() > 5e-2 {
            return Err(StepError::Assertion(format!(
                "stock-to-part margin #{idx} mismatch: got {act:.4} mm, expected {exp:.4} mm"
            )));
        }
    }
    Ok(())
}

fn given_pure_2d_project_without_3d_model(world: &mut BddWorld) -> Result<(), StepError> {
    let sheet_z = world.rng.f64_step("pure2d_sheet_z_mm", 6.0, 18.0, 1.0);
    let rect_w = world.rng.f64_step("pure2d_rect_w_mm", 40.0, 80.0, 2.0);
    let rect_h = world.rng.f64_step("pure2d_rect_h_mm", 30.0, 60.0, 2.0);
    let starter = default_starter_tool_library();
    let mut project = ProjectDocument::new_pure_2d_sheet(
        "Pure-2D WCS Validation Project",
        sheet_z,
        DisplayUnit::Millimeter,
        &starter.tools,
    );
    let mut sk = SketchLayer::new("sk_2d", "2D Layout", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "e_rect".to_string(),
        name: "Outer Profile".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(closed_rect_polyline(0.0, 0.0, rect_w, rect_h)),
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    Ok(())
}

fn when_configure_3d_cad_feature_wcs_on_pure_2d_and_validate(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let use_origin_mode = world.rng.bool_choice("pure2d_test_origin_feature_mode");
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let dummy_binding = SelectionBinding {
        body_id: chip_cad::BodyId(0),
        last_index: 0,
        signature: chip_cad::GeometricSignature {
            kind: chip_cad::EntitySignatureKind::PlanarFace,
            normal_or_axis: DVec3::Z,
            centroid_mm: DVec3::ZERO,
            characteristic_measure: 100.0,
            aabb_mm: Aabb3::new(DVec3::ZERO, DVec3::new(10.0, 10.0, 1.0)),
        },
    };

    if use_origin_mode {
        project.setups[0].wcs.origin = WcsOriginMode::SelectedCadFeature {
            feature: WcsFeaturePointRef::EdgeStart(dummy_binding),
        };
    } else {
        project.setups[0].wcs.orientation = WcsOrientationMode::SelectZAndX {
            z_ref: chip_cam::WcsAxisRef::FaceAxis(dummy_binding.clone()),
            x_ref: Some(chip_cam::WcsAxisRef::EdgeDirection(dummy_binding)),
            flip_z: false,
            flip_x: false,
            clock_90: 0,
            extra_z_rot_deg: 0.0,
        };
    }

    // Also verify direct Setup::resolve returns CamError::Pure2dRequiresBoxWcs
    let empty_doc = CadDocument::empty();
    let direct_res = project.setups[0].resolve_with_sketches(
        &empty_doc,
        &project.sketches,
        project.display_units,
    );
    if !matches!(direct_res, Err(CamError::Pure2dRequiresBoxWcs)) {
        return Err(StepError::Assertion(format!(
            "expected Setup::resolve_with_sketches to return Pure2dRequiresBoxWcs, got {direct_res:?}"
        )));
    }

    let proj_clone = project.clone();
    let report = world
        .driver
        .validate_project(&proj_clone, None, None, None, None)?;
    world.mark_driver_exercised();
    world
        .setups_ext
        .validation_reports
        .push(("pure_2d_wcs".to_string(), report));
    Ok(())
}

/// Verifies `report` contains at least one Error diagnostic matching any keyword in `keywords`.
/// Exposed publicly for negative unit tests.
pub fn verify_validation_report_has_error_matching(
    report: &ProjectValidationReport,
    keywords: &[&str],
    context_label: &str,
) -> Result<(), StepError> {
    if report.is_valid() {
        return Err(StepError::Assertion(format!(
            "expected validation error for {context_label}, but report was valid ({} warnings)",
            report.warning_count()
        )));
    }
    let matched = report.diagnostics.iter().any(|d| {
        if d.severity != DiagnosticSeverity::Error {
            return false;
        }
        let lower = d.message.to_ascii_lowercase();
        keywords.iter().any(|kw| lower.contains(kw))
    });
    if !matched {
        let msgs: Vec<&str> = report
            .diagnostics
            .iter()
            .filter(|d| d.severity == DiagnosticSeverity::Error)
            .map(|d| d.message.as_str())
            .collect();
        return Err(StepError::Assertion(format!(
            "validation errors for {context_label} did not match any expected keyword {keywords:?}; got: {msgs:?}"
        )));
    }
    Ok(())
}

fn then_validation_fails_with_wcs_error(world: &mut BddWorld) -> Result<(), StepError> {
    let (_, report) = world
        .setups_ext
        .validation_reports
        .last()
        .ok_or_else(|| StepError::MissingState("validation_reports".to_string()))?;
    verify_validation_report_has_error_matching(
        report,
        &["pure-2d", "wcs", "3d"],
        "pure-2D 3D-CAD-feature WCS",
    )
}

// ── Scenario 3, 4, 5: Stock Modes & Validation ───────────────────────────────────────────────────

fn given_3d_part_model(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("stock_part_x_mm", 36.0, 74.0, 2.0);
    let ly = world.rng.f64_step("stock_part_y_mm", 28.0, 58.0, 2.0);
    let lz = world.rng.f64_step("stock_part_z_mm", 10.0, 20.0, 1.0);
    let (project, doc, step_bytes) = build_plate_project_and_doc(
        lx,
        ly,
        lz,
        "Stock Modes Validation Project",
        "bdd_stock_part.step",
    )?;
    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("bdd_stock_part.step", step_bytes);
    world.setups_ext.part_size_xyz_mm = [lx, ly, lz];
    Ok(())
}

fn when_resolve_setup_across_stock_modes(world: &mut BddWorld) -> Result<(), StepError> {
    let [lx, ly, lz] = world.setups_ext.part_size_xyz_mm;
    let rel_px = world.rng.f64_step("rel_px_mm", 1.0, 5.0, 0.5);
    let rel_nx = world.rng.f64_step("rel_nx_mm", 1.0, 5.0, 0.5);
    let rel_py = world.rng.f64_step("rel_py_mm", 1.0, 5.0, 0.5);
    let rel_ny = world.rng.f64_step("rel_ny_mm", 1.0, 5.0, 0.5);
    let rel_tz = world.rng.f64_step("rel_tz_mm", 0.5, 3.0, 0.5);
    let rel_bz = world.rng.f64_step("rel_bz_mm", 0.5, 3.0, 0.5);

    let fix_wx = lx + world.rng.f64_step("fix_extra_x_mm", 4.0, 14.0, 1.0);
    let fix_dy = ly + world.rng.f64_step("fix_extra_y_mm", 4.0, 14.0, 1.0);
    let fix_hz = lz + world.rng.f64_step("fix_extra_z_mm", 2.0, 8.0, 1.0);
    let fix_top_allow = world.rng.f64_step("fix_top_allow_mm", 0.5, 2.0, 0.5);

    let cyl_axis = world
        .rng
        .pick("cyl_stock_axis", &StockAxis::ALL)
        .copied()
        .ok_or_else(|| StepError::Execution("empty StockAxis::ALL".to_string()))?;
    let rel_cyl_rad = world.rng.f64_step("rel_cyl_rad_off_mm", 1.5, 6.0, 0.5);
    let rel_cyl_top = world.rng.f64_step("rel_cyl_top_off_mm", 1.0, 4.0, 0.5);
    let rel_cyl_bot = world.rng.f64_step("rel_cyl_bot_off_mm", 1.0, 4.0, 0.5);

    let (model_rad_on_axis, model_len_on_axis) = match cyl_axis {
        StockAxis::Z => (0.5 * lx.hypot(ly), lz),
        StockAxis::X => (0.5 * ly.hypot(lz), lx),
        StockAxis::Y => (0.5 * lx.hypot(lz), ly),
    };
    let fix_cyl_dia = (2.0 * model_rad_on_axis).ceil()
        + world.rng.f64_step("fix_cyl_extra_dia_mm", 4.0, 16.0, 2.0);
    let fix_cyl_len =
        model_len_on_axis + world.rng.f64_step("fix_cyl_extra_len_mm", 4.0, 16.0, 2.0);

    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;

    let modes: Vec<(String, StockConfig, StockExpectation)> = vec![
        (
            "RelativeBox".to_string(),
            StockConfig::RelativeBox {
                side_pos_x: ParamLength::from_mm(rel_px),
                side_neg_x: ParamLength::from_mm(rel_nx),
                side_pos_y: ParamLength::from_mm(rel_py),
                side_neg_y: ParamLength::from_mm(rel_ny),
                symmetric_xy: false,
                top_offset_z: ParamLength::from_mm(rel_tz),
                bottom_offset_z: ParamLength::from_mm(rel_bz),
                sheet_thickness_z: ParamLength::from_mm(lz + rel_tz + rel_bz),
                round_increment_mm: None,
            },
            StockExpectation {
                expected_size_xyz: Some(DVec3::new(
                    lx + rel_px + rel_nx,
                    ly + rel_py + rel_ny,
                    lz + rel_tz + rel_bz,
                )),
                expected_cylinder_axis: None,
                expected_radius_mm: None,
                expected_length_mm: None,
            },
        ),
        (
            "FixedBox".to_string(),
            StockConfig::FixedBox {
                width_x: ParamLength::from_mm(fix_wx),
                depth_y: ParamLength::from_mm(fix_dy),
                height_z: ParamLength::from_mm(fix_hz),
                xy_align: FixedBoxXyAlign::CenterXy,
                z_align: FixedBoxZAlign::OffsetFromTop {
                    top_allowance: ParamLength::from_mm(fix_top_allow),
                },
            },
            StockExpectation {
                expected_size_xyz: Some(DVec3::new(fix_wx, fix_dy, fix_hz)),
                expected_cylinder_axis: None,
                expected_radius_mm: None,
                expected_length_mm: None,
            },
        ),
        (
            "RelativeCylinder".to_string(),
            StockConfig::RelativeCylinder {
                axis: cyl_axis,
                radial_offset: ParamLength::from_mm(rel_cyl_rad),
                top_offset: ParamLength::from_mm(rel_cyl_top),
                bottom_offset: ParamLength::from_mm(rel_cyl_bot),
            },
            StockExpectation {
                expected_size_xyz: None,
                expected_cylinder_axis: Some(cyl_axis),
                expected_radius_mm: Some(model_rad_on_axis + rel_cyl_rad),
                expected_length_mm: Some(model_len_on_axis + rel_cyl_top + rel_cyl_bot),
            },
        ),
        (
            "FixedCylinder".to_string(),
            StockConfig::FixedCylinder {
                axis: cyl_axis,
                diameter: ParamLength::from_mm(fix_cyl_dia),
                length: ParamLength::from_mm(fix_cyl_len),
                axial_top_offset: ParamLength::from_mm(1.5),
            },
            StockExpectation {
                expected_size_xyz: None,
                expected_cylinder_axis: Some(cyl_axis),
                expected_radius_mm: Some(0.5 * fix_cyl_dia),
                expected_length_mm: Some(fix_cyl_len),
            },
        ),
    ];

    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    world.setups_ext.stock_mode_checks.clear();
    for (label, cfg, exp) in modes {
        let mut proj_copy = project.clone();
        proj_copy.setups[0].stock = cfg;
        let resolved = world.driver.resolve_setup(&proj_copy, 0, doc, model_ref)?;
        world
            .setups_ext
            .stock_mode_checks
            .push((label, resolved.stock, exp));
    }
    world.mark_driver_exercised();
    Ok(())
}

/// Verifies a single resolved stock geometry against its [`StockExpectation`].
/// Exposed publicly for negative unit tests.
pub fn verify_resolved_stock_matches_expectation(
    label: &str,
    stock: &ResolvedStockGeometry,
    exp: &StockExpectation,
) -> Result<(), StepError> {
    let tol = 0.05;
    if let Some(exp_sz) = exp.expected_size_xyz {
        let act_sz = stock.aabb_wcs().size();
        if (act_sz - exp_sz).abs().max_element() > tol {
            return Err(StepError::Assertion(format!(
                "{label} box size {act_sz:?} does not match expected {exp_sz:?} (tol={tol})"
            )));
        }
    }
    if let Some(exp_axis) = exp.expected_cylinder_axis {
        match *stock {
            ResolvedStockGeometry::Cylinder {
                axis,
                radius_mm,
                min_axial_mm,
                max_axial_mm,
                ..
            } => {
                if axis != exp_axis {
                    return Err(StepError::Assertion(format!(
                        "{label} cylinder axis {axis:?} != expected {exp_axis:?}"
                    )));
                }
                if let Some(exp_r) = exp.expected_radius_mm
                    && (radius_mm - exp_r).abs() > tol
                {
                    return Err(StepError::Assertion(format!(
                        "{label} cylinder radius {radius_mm:.4} mm != expected {exp_r:.4} mm"
                    )));
                }
                let act_len = (max_axial_mm - min_axial_mm).abs();
                if let Some(exp_len) = exp.expected_length_mm
                    && (act_len - exp_len).abs() > tol
                {
                    return Err(StepError::Assertion(format!(
                        "{label} cylinder length {act_len:.4} mm != expected {exp_len:.4} mm"
                    )));
                }
            }
            ResolvedStockGeometry::Box { .. } => {
                return Err(StepError::Assertion(format!(
                    "{label} resolved to Box instead of Cylinder"
                )));
            }
        }
    }
    Ok(())
}

fn then_stock_modes_compute_exact_bounds(world: &mut BddWorld) -> Result<(), StepError> {
    if world.setups_ext.stock_mode_checks.len() < 4 {
        return Err(StepError::Assertion(format!(
            "expected all 4 stock modes to be checked, got {}",
            world.setups_ext.stock_mode_checks.len()
        )));
    }
    for (label, stock, exp) in &world.setups_ext.stock_mode_checks {
        verify_resolved_stock_matches_expectation(label, stock, exp)?;
    }
    Ok(())
}

fn when_configure_invalid_fixed_stock_and_validate(world: &mut BddWorld) -> Result<(), StepError> {
    let [lx, ly, lz] = world.setups_ext.part_size_xyz_mm;
    let shrink_axis = world.rng.usize_range("undersized_axis_idx", 0, 2);
    let shrink_mm = world.rng.f64_step("undersized_shrink_mm", 2.0, 8.0, 1.0);
    let non_pos_val = -world.rng.f64_step("non_positive_stock_mm", 0.0, 6.0, 1.0);

    let project = world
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

    // Case 1: FixedBox smaller than model on chosen axis
    let mut proj_small = project.clone();
    let (wx, dy, hz) = match shrink_axis {
        0 => ((lx - shrink_mm).max(1.0), ly + 6.0, lz + 4.0),
        1 => (lx + 6.0, (ly - shrink_mm).max(1.0), lz + 4.0),
        _ => (lx + 6.0, ly + 6.0, (lz - shrink_mm).max(1.0)),
    };
    proj_small.setups[0].stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(wx),
        depth_y: ParamLength::from_mm(dy),
        height_z: ParamLength::from_mm(hz),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    let rep_small = world
        .driver
        .validate_project(&proj_small, None, Some(doc), model_ref, None)?;

    // Case 2: FixedBox with non-positive dimension
    let mut proj_nonpos = project;
    proj_nonpos.setups[0].stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(if shrink_axis == 0 {
            non_pos_val
        } else {
            lx + 6.0
        }),
        depth_y: ParamLength::from_mm(if shrink_axis == 1 {
            non_pos_val
        } else {
            ly + 6.0
        }),
        height_z: ParamLength::from_mm(if shrink_axis == 2 {
            non_pos_val
        } else {
            lz + 4.0
        }),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    let rep_nonpos =
        world
            .driver
            .validate_project(&proj_nonpos, None, Some(doc), model_ref, None)?;
    world.mark_driver_exercised();

    world.setups_ext.validation_reports.clear();
    world
        .setups_ext
        .validation_reports
        .push(("undersized_fixed_stock".to_string(), rep_small));
    world
        .setups_ext
        .validation_reports
        .push(("non_positive_fixed_stock".to_string(), rep_nonpos));
    Ok(())
}

fn then_validation_fails_with_stock_dimension_errors(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    if world.setups_ext.validation_reports.len() < 2 {
        return Err(StepError::MissingState(
            "expected undersized + non-positive validation reports".to_string(),
        ));
    }
    verify_validation_report_has_error_matching(
        &world.setups_ext.validation_reports[0].1,
        &["smaller than model", "stock"],
        "undersized fixed stock",
    )?;
    verify_validation_report_has_error_matching(
        &world.setups_ext.validation_reports[1].1,
        &["must be finite and > 0", "stock dimension"],
        "non-positive fixed stock",
    )?;
    Ok(())
}

fn given_multi_setup_project_with_3d_part(world: &mut BddWorld) -> Result<(), StepError> {
    given_3d_part_model(world)?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup2 = Setup::new("setup_2", "Setup 2 — Flipped", WorkOffsetSlot::G55);
    project.setups.push(setup2);
    Ok(())
}

fn when_configure_invalid_carryover_and_validate(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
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

    // Case 1: self-reference (setup_1 -> setup_1)
    let mut proj_self = project.clone();
    proj_self.setups[0].carryover_from_setup_id = Some(proj_self.setups[0].id.clone());
    let rep_self = world
        .driver
        .validate_project(&proj_self, None, Some(doc), model_ref, None)?;

    // Case 2: forward/later reference (setup_1 -> setup_2)
    let mut proj_later = project;
    let s2_id = proj_later.setups[1].id.clone();
    proj_later.setups[0].carryover_from_setup_id = Some(s2_id);
    let rep_later = world
        .driver
        .validate_project(&proj_later, None, Some(doc), model_ref, None)?;
    world.mark_driver_exercised();

    world.setups_ext.validation_reports.clear();
    world
        .setups_ext
        .validation_reports
        .push(("carryover_self_ref".to_string(), rep_self));
    world
        .setups_ext
        .validation_reports
        .push(("carryover_later_ref".to_string(), rep_later));
    Ok(())
}

fn then_validation_fails_with_carryover_ordering_errors(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    if world.setups_ext.validation_reports.len() < 2 {
        return Err(StepError::MissingState(
            "carryover validation reports".to_string(),
        ));
    }
    verify_validation_report_has_error_matching(
        &world.setups_ext.validation_reports[0].1,
        &["same setup", "self-reference", "carryover"],
        "carryover self-reference",
    )?;
    verify_validation_report_has_error_matching(
        &world.setups_ext.validation_reports[1].1,
        &["must precede", "carryover"],
        "carryover later-setup reference",
    )?;
    Ok(())
}

// ── Scenario 6: Operation Z Height Hierarchy Validation ──────────────────────────────────────────

fn given_setup_with_3d_part_and_operation(world: &mut BddWorld) -> Result<(), StepError> {
    given_3d_part_in_raw_stock(world)?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tool_id = find_flat_endmill_id(project)?;
    let preset_id = project
        .tool(&tool_id)
        .and_then(|t| t.presets.first().map(|p| p.id.clone()));

    let mut op = Operation::new("op_face", "Face Top", OperationKind::Facing);
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    project.setups[0].operations.push(op);
    Ok(())
}

fn when_invert_height_planes_validate_and_generate(world: &mut BddWorld) -> Result<(), StepError> {
    let inversion_kind = world.rng.usize_range("height_inversion_pair", 0, 3);
    let delta_mm = world
        .rng
        .f64_step("height_inversion_delta_mm", 1.5, 6.0, 0.5);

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

    let op = project.setups[0]
        .operations
        .first_mut()
        .ok_or_else(|| StepError::MissingState("operation".to_string()))?;

    // Explicitly anchor all 5 planes to StockTop and invert the chosen adjacent pair
    op.heights.clearance = HeightSpec::new(HeightReference::StockTop, 10.0);
    op.heights.retract = HeightSpec::new(HeightReference::StockTop, 5.0);
    op.heights.feed = HeightSpec::new(HeightReference::StockTop, 2.0);
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -1.0);

    match inversion_kind {
        0 => {
            // Retract > Clearance
            op.heights.retract = HeightSpec::new(HeightReference::StockTop, 10.0 + delta_mm);
        }
        1 => {
            // Feed > Retract
            op.heights.feed = HeightSpec::new(HeightReference::StockTop, 5.0 + delta_mm);
        }
        2 => {
            // Top > Feed
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 2.0 + delta_mm);
        }
        _ => {
            // Bottom > Top
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, delta_mm);
        }
    }

    let report = world
        .driver
        .validate_project(&project, None, Some(doc), model_ref, None)?;
    let outcome = world.driver.generate_project(DriverGenerateRequest {
        project: &mut project,
        cad_doc: doc,
        cad_revision: world.cad_revision,
        cache: &mut world.toolpath_cache,
        model_bytes: model_ref,
        setup_filter: None,
        op_filter: None,
    })?;
    world.mark_driver_exercised();

    world.project = Some(project);
    world.setups_ext.validation_reports.clear();
    world
        .setups_ext
        .validation_reports
        .push(("inverted_heights".to_string(), report));
    world.setups_ext.last_generation_failed = Some(!outcome.errors.is_empty());
    world.setups_ext.last_generation_errors =
        outcome.errors.into_iter().map(|(_, msg)| msg).collect();
    Ok(())
}

fn then_validation_rejects_inverted_heights(world: &mut BddWorld) -> Result<(), StepError> {
    let (_, report) = world
        .setups_ext
        .validation_reports
        .last()
        .ok_or_else(|| StepError::MissingState("validation_reports".to_string()))?;
    verify_validation_report_has_error_matching(
        report,
        &["height hierarchy", "must be >="],
        "inverted Z height planes",
    )
}

fn then_toolpath_generation_failed_without_toolpath(world: &mut BddWorld) -> Result<(), StepError> {
    let failed = world
        .setups_ext
        .last_generation_failed
        .ok_or_else(|| StepError::MissingState("last_generation_failed".to_string()))?;
    if !failed {
        return Err(StepError::Assertion(
            "expected toolpath generation to fail on inverted Z heights, but it succeeded"
                .to_string(),
        ));
    }
    let has_height_err = world.setups_ext.last_generation_errors.iter().any(|e| {
        let lo = e.to_ascii_lowercase();
        lo.contains("height hierarchy") || lo.contains("must be >=")
    });
    if !has_height_err {
        return Err(StepError::Assertion(format!(
            "toolpath generation errors did not mention height hierarchy: {:?}",
            world.setups_ext.last_generation_errors
        )));
    }
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    if world
        .toolpath_cache
        .get_for_operation(project, 0, 0, world.cad_revision)
        .is_some()
    {
        return Err(StepError::Assertion(
            "toolpath cache unexpectedly contains a toolpath after inverted-height failure"
                .to_string(),
        ));
    }
    Ok(())
}

// ── Scenario 7, 8, 9: Workholding Fixtures & Reusable Keep-Out Regions ───────────────────────────

fn when_add_workholding_fixtures_and_fixture_model(world: &mut BddWorld) -> Result<(), StepError> {
    let clamp_x = world
        .rng
        .f64_step("fixture_clamp_extra_x_mm", 20.0, 45.0, 2.0);
    let clamp_y = world
        .rng
        .f64_step("fixture_clamp_extra_y_mm", 15.0, 35.0, 2.0);
    let fix_model_id = "fixture_tombstone_1".to_string();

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

    let report = world.driver.add_workholding_fixtures(
        &mut project,
        doc,
        model_ref,
        DVec2::new(clamp_x, clamp_y),
        &fix_model_id,
    )?;
    let resolved = project.setups[0]
        .resolve_with_sketches(doc, &project.sketches, project.display_units)
        .map_err(|e| StepError::Execution(format!("resolve setup with fixtures: {e}")))?;
    world.mark_driver_exercised();

    world.project = Some(project);
    world.setups_ext.fixture_model_id = Some(fix_model_id);
    world.setups_ext.resolved_setup = Some(resolved);
    world.setups_ext.validation_reports.clear();
    world
        .setups_ext
        .validation_reports
        .push(("fixtures_and_role".to_string(), report));
    Ok(())
}

/// Verifies `after.model_aabb_wcs` and `after.stock.aabb_wcs()` are unaffected by fixtures.
/// Exposed publicly for negative unit tests.
pub fn verify_part_bounds_unpolluted(
    before: &ResolvedSetup,
    after: &ResolvedSetup,
) -> Result<(), StepError> {
    let model_diff = (after.model_aabb_wcs.min - before.model_aabb_wcs.min)
        .abs()
        .max((after.model_aabb_wcs.max - before.model_aabb_wcs.max).abs())
        .max_element();
    if model_diff > 1e-5 {
        return Err(StepError::Assertion(format!(
            "target part bounds shifted by {model_diff:.6} mm after adding fixtures (before={:?}, after={:?})",
            before.model_aabb_wcs, after.model_aabb_wcs
        )));
    }
    let stock_before = before.stock.aabb_wcs();
    let stock_after = after.stock.aabb_wcs();
    let stock_diff = (stock_after.min - stock_before.min)
        .abs()
        .max((stock_after.max - stock_before.max).abs())
        .max_element();
    if stock_diff > 1e-5 {
        return Err(StepError::Assertion(format!(
            "stock bounds shifted by {stock_diff:.6} mm after adding fixtures (before={stock_before:?}, after={stock_after:?})"
        )));
    }
    Ok(())
}

fn then_target_part_bounds_unpolluted_by_fixtures(world: &mut BddWorld) -> Result<(), StepError> {
    let before = world
        .setups_ext
        .baseline_resolved_setup
        .as_ref()
        .ok_or_else(|| StepError::MissingState("baseline_resolved_setup".to_string()))?;
    let after = world
        .setups_ext
        .resolved_setup
        .as_ref()
        .ok_or_else(|| StepError::MissingState("resolved_setup".to_string()))?;
    verify_part_bounds_unpolluted(before, after)
}

fn then_validation_recognizes_fixture_role_model(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let fix_id = world
        .setups_ext
        .fixture_model_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("fixture_model_id".to_string()))?;

    let primary = project
        .primary_part_model()
        .ok_or_else(|| StepError::Assertion("primary_part_model() returned None".to_string()))?;
    if primary.id == fix_id || primary.role != ModelRole::Part {
        return Err(StepError::Assertion(format!(
            "primary_part_model() unexpectedly returned fixture model {:?}",
            primary
        )));
    }
    if !project.fixture_models().any(|m| m.id == fix_id) {
        return Err(StepError::Assertion(format!(
            "fixture_models() did not include fixture-role model '{fix_id}'"
        )));
    }

    let (_, report) = world
        .setups_ext
        .validation_reports
        .last()
        .ok_or_else(|| StepError::MissingState("validation_reports".to_string()))?;
    if !report.is_valid() {
        return Err(StepError::Assertion(format!(
            "expected valid project with fixture-role model, got errors: {:?}",
            report.diagnostics
        )));
    }
    let has_role_warning = report
        .diagnostics
        .iter()
        .any(|d| d.message.to_ascii_lowercase().contains("has role 'part'"));
    if has_role_warning {
        return Err(StepError::Assertion(format!(
            "validation unexpectedly warned that fixture-role model has role 'part': {:?}",
            report.diagnostics
        )));
    }
    Ok(())
}

fn given_setup_with_two_ops_over_same_face(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("keepout_part_x_mm", 76.0, 96.0, 2.0);
    let ly = world.rng.f64_step("keepout_part_y_mm", 64.0, 80.0, 2.0);
    let lz = world.rng.f64_step("keepout_part_z_mm", 12.0, 18.0, 1.0);

    let (mut project, doc, step_bytes) = build_plate_project_and_doc(
        lx,
        ly,
        lz,
        "Shared Keep-Out Project",
        "bdd_keepout_part.step",
    )?;
    world.set_primary_model_bytes("bdd_keepout_part.step", step_bytes);
    project.setups[0].wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    project.setups[0].stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(2.0),
        side_neg_x: ParamLength::from_mm(2.0),
        side_pos_y: ParamLength::from_mm(2.0),
        side_neg_y: ParamLength::from_mm(2.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(2.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(lz + 2.0),
        round_increment_mm: None,
    };

    let tool_id = find_flat_endmill_id(&project)?;
    let tool = project
        .tool(&tool_id)
        .ok_or_else(|| StepError::Execution("flat endmill lookup failed".to_string()))?;
    let tool_r = 0.5 * tool.geometry.cutting_diameter_mm();
    let preset_id = tool.presets.first().map(|p| p.id.clone());

    // Build a machining pocket sketch centered on the top face
    let half_px = 0.42 * lx;
    let half_py = 0.42 * ly;
    let mut mach_sk = SketchLayer::new("sk_mach_area", "Machining Area", "setup_1");
    mach_sk.anchor = SketchAnchor::SetupXy {
        setup_id: "setup_1".to_string(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    mach_sk.entities.push(SketchEntityEntry {
        id: "e_mach_rect".to_string(),
        name: "Pocket Boundary".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(closed_rect_polyline(
            -half_px, -half_py, half_px, half_py,
        )),
    });
    mach_sk.rebuild_regions(None);
    let mach_region_id = mach_sk
        .regions
        .first()
        .ok_or_else(|| {
            StepError::Execution("machining sketch produced no closed region".to_string())
        })?
        .id
        .clone();
    project.sketches.push(mach_sk);

    let sel = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_mach_area".to_string(),
        region_id: mach_region_id,
    }];

    // Op 1: 2D Pocket (ContourParallel)
    let mut op1 = Operation::new("op1_pocket", "Pocket Pass 1", OperationKind::Pocket2D);
    op1.tool_id = Some(tool_id.clone());
    op1.preset_id = preset_id.clone();
    op1.selections = sel.clone();
    op1.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op1.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.0);
    op1.passes.multiple_depths = false;
    op1.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op1.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op1.strategy_mut() {
        p.strategy = PocketStrategyKind::ContourParallel;
    }

    // Op 2: 2D Adaptive Clearing (`Pocket2D` with `PocketStrategyKind::Adaptive`)
    let mut op2 = Operation::new_adaptive_2d("op2_adaptive", "Adaptive Pass 2");
    op2.tool_id = Some(tool_id);
    op2.preset_id = preset_id;
    op2.selections = sel;
    op2.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op2.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.0);
    op2.passes.multiple_depths = false;
    op2.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op2.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op2.strategy_mut() {
        p.strategy = PocketStrategyKind::Adaptive(AdaptiveClearingParams::default());
    }

    project.setups[0].operations = vec![op1, op2];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.setups_ext.part_size_xyz_mm = [lx, ly, lz];
    world.setups_ext.keepout_tool_radius_mm = tool_r;
    Ok(())
}

fn given_reusable_keepout_region_inside_machining_area(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let keep_w = world.rng.f64_step("keepout_width_mm", 12.0, 18.0, 1.0);
    let keep_h = world.rng.f64_step("keepout_height_mm", 10.0, 16.0, 1.0);
    let cx = world.rng.f64_step("keepout_cx_mm", -5.0, 5.0, 1.0);
    let cy = world.rng.f64_step("keepout_cy_mm", -4.0, 4.0, 1.0);
    let clearance = world.rng.f64_step("keepout_clearance_mm", 1.0, 3.0, 0.5);

    let min_x = cx - 0.5 * keep_w;
    let max_x = cx + 0.5 * keep_w;
    let min_y = cy - 0.5 * keep_h;
    let max_y = cy + 0.5 * keep_h;

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let mut keep_sk = SketchLayer::new("sk_keepout", "Keep-Out Footprint", "setup_1");
    keep_sk.anchor = SketchAnchor::SetupXy {
        setup_id: "setup_1".to_string(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    keep_sk.entities.push(SketchEntityEntry {
        id: "e_keepout_rect".to_string(),
        name: "Clamp Keep-Out".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(closed_rect_polyline(min_x, min_y, max_x, max_y)),
    });
    keep_sk.rebuild_regions(None);
    let keep_region_id = keep_sk
        .regions
        .first()
        .ok_or_else(|| {
            StepError::Execution("keep-out sketch produced no closed region".to_string())
        })?
        .id
        .clone();
    project.sketches.push(keep_sk);

    let mut shared = SharedAvoidRegion::new("shared_keepout_1", "Reusable Clamp Keep-Out");
    shared.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_keepout".to_string(),
        region_id: keep_region_id,
    });
    shared.radial_clearance = Some(ParamLength::from_mm(clearance));
    project.avoid_regions.push(shared);

    world.setups_ext.keepout_box_aabb_wcs = Some(Aabb2 {
        min: DVec2::new(min_x, min_y),
        max: DVec2::new(max_x, max_y),
    });
    world.setups_ext.keepout_clearance_mm = clearance;
    Ok(())
}

fn when_link_reusable_keepout_to_both_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let shared_id = project
        .avoid_regions
        .first()
        .ok_or_else(|| StepError::MissingState("shared avoid_region".to_string()))?
        .id
        .clone();
    let op_ids: Vec<String> = project.setups[0]
        .operations
        .iter()
        .map(|op| op.id.clone())
        .collect();
    world
        .driver
        .link_shared_keepout(&mut project, 0, &shared_id, &op_ids, model_ref)?;
    world.mark_driver_exercised();
    world.project = Some(project);
    Ok(())
}

/// Verifies every cutting sample in `tp` stays outside `keepout_box` by at least
/// `tool_radius_mm + clearance_margin_mm - tol`.
/// Exposed publicly for negative unit tests.
pub fn verify_cutting_passes_outside_keepout_box(
    tp: &GeneratedToolpath,
    keepout_box: Aabb2,
    tool_radius_mm: f64,
    clearance_margin_mm: f64,
) -> Result<(), StepError> {
    let required_dist = tool_radius_mm + clearance_margin_mm;
    let tol = 0.20;
    let mut checked_cuts = 0usize;
    let mut worst_dist = f64::INFINITY;
    let mut worst_pt = DVec2::ZERO;

    for seg in &tp.segments_wcs {
        let role = match seg.motion {
            SegmentMotion3D::Linear { role, .. } | SegmentMotion3D::Arc { role, .. } => role,
            SegmentMotion3D::Rapid => continue,
        };
        if !matches!(
            role,
            MotionRole::Cut | MotionRole::LeadIn | MotionRole::LeadOut | MotionRole::Ramp
        ) {
            continue;
        }
        let len = seg.length_mm();
        let samples = ((len / 0.5).ceil() as usize).clamp(2, 64);
        for i in 0..=samples {
            let t = (i as f64) / (samples as f64);
            let p = seg.sample_point(t);
            let xy = DVec2::new(p.x, p.y);
            let dist = signed_dist_point_to_aabb2(xy, keepout_box);
            checked_cuts += 1;
            if dist < worst_dist {
                worst_dist = dist;
                worst_pt = xy;
            }
        }
    }

    if checked_cuts == 0 {
        return Err(StepError::Assertion(
            "operation produced zero cutting motion samples to verify".to_string(),
        ));
    }
    if worst_dist < required_dist - tol {
        return Err(StepError::Assertion(format!(
            "cutting pass at ({:.2}, {:.2}) intruded into keep-out box: dist={worst_dist:.3} mm < required tool_r+clearance={required_dist:.3} mm (tol={tol})",
            worst_pt.x, worst_pt.y
        )));
    }
    Ok(())
}

fn signed_dist_point_to_aabb2(p: DVec2, aabb: Aabb2) -> f64 {
    let dx = (aabb.min.x - p.x).max(0.0).max(p.x - aabb.max.x);
    let dy = (aabb.min.y - p.y).max(0.0).max(p.y - aabb.max.y);
    if dx > 0.0 || dy > 0.0 {
        dx.hypot(dy)
    } else {
        // Strictly inside the box: negative distance to nearest edge
        let d_left = p.x - aabb.min.x;
        let d_right = aabb.max.x - p.x;
        let d_bot = p.y - aabb.min.y;
        let d_top = aabb.max.y - p.y;
        -d_left.min(d_right).min(d_bot).min(d_top)
    }
}

fn then_linked_ops_cutting_passes_stay_outside_keepout(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let keepout_box = world
        .setups_ext
        .keepout_box_aabb_wcs
        .ok_or_else(|| StepError::MissingState("keepout_box_aabb_wcs".to_string()))?;
    let clearance = world.setups_ext.keepout_clearance_mm;
    let tool_r = world.setups_ext.keepout_tool_radius_mm;

    let op_count = project.setups[0].operations.len();
    if op_count < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 linked operations, got {op_count}"
        )));
    }
    for op_idx in 0..op_count {
        let (_, tp) = world
            .toolpath_cache
            .get_for_operation(project, 0, op_idx, world.cad_revision)
            .ok_or_else(|| {
                StepError::MissingState(format!("cached toolpath for linked op #{op_idx}"))
            })?;
        verify_cutting_passes_outside_keepout_box(&tp, keepout_box, tool_r, clearance).map_err(
            |e| StepError::Assertion(format!("linked op #{op_idx} failed keep-out check: {e}")),
        )?;
    }
    Ok(())
}

fn given_setup_with_part_and_reusable_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    given_3d_part_in_raw_stock(world)?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let shared = SharedAvoidRegion::new("shared_keepout_neg", "Keep-Out Negative Test");
    project.avoid_regions.push(shared);
    Ok(())
}

fn when_set_negative_keepout_clearance_and_validate(world: &mut BddWorld) -> Result<(), StepError> {
    let neg_margin = -world
        .rng
        .f64_step("neg_keepout_clearance_mm", 0.25, 4.0, 0.25);
    let test_axial = world.rng.bool_choice("neg_keepout_test_axial");

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;

    let shared = project
        .avoid_regions
        .first_mut()
        .ok_or_else(|| StepError::MissingState("shared avoid_region".to_string()))?;
    if test_axial {
        shared.axial_clearance = Some(ParamLength::from_mm(neg_margin));
    } else {
        shared.radial_clearance = Some(ParamLength::from_mm(neg_margin));
    }

    let proj_clone = project.clone();
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let report = world
        .driver
        .validate_project(&proj_clone, None, Some(doc), model_ref, None)?;
    world.mark_driver_exercised();
    world.setups_ext.validation_reports.clear();
    world
        .setups_ext
        .validation_reports
        .push(("negative_keepout_clearance".to_string(), report));
    Ok(())
}

fn then_validation_fails_with_keepout_clearance_error(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (_, report) = world
        .setups_ext
        .validation_reports
        .last()
        .ok_or_else(|| StepError::MissingState("validation_reports".to_string()))?;
    verify_validation_report_has_error_matching(
        report,
        &["clearance", "must be finite and >= 0"],
        "negative keep-out clearance margin",
    )
}

// ── Scenario 10 & 11: Workholding Automation Wizards ─────────────────────────────────────────────

fn given_setup_ready_for_two_sided_machining(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("flip_part_x_mm", 44.0, 72.0, 2.0);
    let ly = world.rng.f64_step("flip_part_y_mm", 34.0, 56.0, 2.0);
    let lz = world.rng.f64_step("flip_part_z_mm", 10.0, 18.0, 1.0);
    let (mut project, doc, step_bytes) = build_plate_project_and_doc(
        lx,
        ly,
        lz,
        "Flip-Jig Wizard Project",
        "bdd_flip_jig_part.step",
    )?;
    project.setups[0].wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("bdd_flip_jig_part.step", step_bytes);
    world.setups_ext.part_size_xyz_mm = [lx, ly, lz];
    Ok(())
}

fn when_run_flip_jig_wizard(world: &mut BddWorld) -> Result<(), StepError> {
    let flip_axis = world
        .rng
        .pick("flip_jig_axis", &FlipAxis::ALL)
        .copied()
        .ok_or_else(|| StepError::Execution("empty FlipAxis::ALL".to_string()))?;
    let pin_count = world
        .rng
        .pick("flip_jig_pin_count", &FlipJigPinCount::ALL)
        .copied()
        .ok_or_else(|| StepError::Execution("empty FlipJigPinCount::ALL".to_string()))?;
    let pin_dia = world
        .rng
        .pick("flip_jig_pin_dia_mm", &[4.0_f64, 6.0, 8.0])
        .copied()
        .ok_or_else(|| StepError::Execution("empty pin diameter choices".to_string()))?;
    let edge_margin = world.rng.f64_step("flip_jig_edge_margin_mm", 4.0, 8.0, 1.0);
    let poka_yoke = if world.rng.bool_choice("flip_jig_use_poka_yoke") {
        world.rng.f64_step("flip_jig_poka_yoke_mm", 2.0, 6.0, 1.0)
    } else {
        0.0
    };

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

    let config = FlipJigConfig {
        flip_axis,
        pin_diameter_mm: pin_dia,
        pin_count,
        edge_margin_mm: edge_margin,
        poka_yoke_offset_mm: poka_yoke,
        expand_stock_if_needed: true,
        include_spoilboard_setup: true,
        ..FlipJigConfig::default()
    };

    let outcome = world
        .driver
        .run_flip_jig_wizard(project, doc, model_ref, &config)?;
    world.mark_driver_exercised();

    world.setups_ext.flip_jig_config = Some(config);
    world.setups_ext.flip_jig_outcome = Some(outcome);
    Ok(())
}

/// Independently verifies that `pins` are strictly invariant under reflection across
/// `flip_centerline_mm` along `flip_axis`.
/// Exposed publicly for negative unit tests.
pub fn verify_pins_flip_invariant(
    pins: &[DVec2],
    flip_axis: FlipAxis,
    flip_centerline_mm: f64,
) -> Result<(), StepError> {
    if pins.is_empty() {
        return Err(StepError::Assertion(
            "flip-jig pin list is empty".to_string(),
        ));
    }
    for (idx, &p) in pins.iter().enumerate() {
        let mirrored = match flip_axis {
            FlipAxis::XAxis => DVec2::new(p.x, 2.0 * flip_centerline_mm - p.y),
            FlipAxis::YAxis => DVec2::new(2.0 * flip_centerline_mm - p.x, p.y),
        };
        let min_dist = pins
            .iter()
            .map(|&q| (q - mirrored).length())
            .fold(f64::INFINITY, f64::min);
        if min_dist > 1e-6 {
            return Err(StepError::Assertion(format!(
                "pin #{idx} at ({:.3}, {:.3}) mirrored to ({:.3}, {:.3}) has no symmetric mate (nearest={min_dist:.6} mm)",
                p.x, p.y, mirrored.x, mirrored.y
            )));
        }
    }
    Ok(())
}

fn then_flip_jig_pins_outside_part_and_flip_invariant(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let config = world
        .setups_ext
        .flip_jig_config
        .as_ref()
        .ok_or_else(|| StepError::MissingState("flip_jig_config".to_string()))?;
    let outcome = world
        .setups_ext
        .flip_jig_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("flip_jig_outcome".to_string()))?;

    if outcome.pin_centers_setup1_wcs.len() != config.pin_count.count() {
        return Err(StepError::Assertion(format!(
            "expected {} registration pins, got {}",
            config.pin_count.count(),
            outcome.pin_centers_setup1_wcs.len()
        )));
    }
    if outcome.min_part_clearance_mm < config.edge_margin_mm - 1e-2 {
        return Err(StepError::Assertion(format!(
            "pin part clearance {:.4} mm < requested edge_margin {:.4} mm",
            outcome.min_part_clearance_mm, config.edge_margin_mm
        )));
    }
    if outcome.max_symmetry_error_mm > 1e-6 {
        return Err(StepError::Assertion(format!(
            "plan reported symmetry error {:.6} mm > 1e-6 mm",
            outcome.max_symmetry_error_mm
        )));
    }
    verify_pins_flip_invariant(
        &outcome.pin_centers_setup1_wcs,
        outcome.flip_axis,
        outcome.flip_centerline_mm,
    )?;
    if outcome.pin_sketch_entity_count != config.pin_count.count() {
        return Err(StepError::Assertion(format!(
            "pin sketch entity count {} != expected {}",
            outcome.pin_sketch_entity_count,
            config.pin_count.count()
        )));
    }
    Ok(())
}

fn then_flip_jig_creates_paired_carryover_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let config = world
        .setups_ext
        .flip_jig_config
        .as_ref()
        .ok_or_else(|| StepError::MissingState("flip_jig_config".to_string()))?;
    let outcome = world
        .setups_ext
        .flip_jig_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("flip_jig_outcome".to_string()))?;

    let s2 = &outcome.setup2_flip;
    if s2.carryover_from_setup_id.as_deref() != Some(project.setups[0].id.as_str()) {
        return Err(StepError::Assertion(format!(
            "Setup 2 carryover_from_setup_id {:?} != Some({:?})",
            s2.carryover_from_setup_id, project.setups[0].id
        )));
    }
    match s2.wcs.orientation {
        WcsOrientationMode::ModelOrientation { flip_z: true, .. } => {}
        ref other => {
            return Err(StepError::Assertion(format!(
                "Setup 2 WCS orientation is not flipped 180 degrees (flip_z=true): {other:?}"
            )));
        }
    }
    let cyl_keepouts = s2
        .fixtures
        .iter()
        .filter(|f| matches!(f.kind, FixtureKind::CylinderKeepOut { .. }))
        .count();
    if cyl_keepouts != config.pin_count.count() {
        return Err(StepError::Assertion(format!(
            "Setup 2 expected {} CylinderKeepOut dowel bodies, got {cyl_keepouts}",
            config.pin_count.count()
        )));
    }
    Ok(())
}

fn given_setup_ready_for_vise_clamping(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("softjaw_part_x_mm", 30.0, 44.0, 2.0);
    let ly = world.rng.f64_step("softjaw_part_y_mm", 24.0, 36.0, 2.0);
    let lz = world.rng.f64_step("softjaw_part_z_mm", 12.0, 18.0, 1.0);
    let (mut project, doc, step_bytes) = build_plate_project_and_doc(
        lx,
        ly,
        lz,
        "Auto Soft-Jaw Wizard Project",
        "bdd_softjaw_part.step",
    )?;
    project.setups[0].wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("bdd_softjaw_part.step", step_bytes);
    world.setups_ext.part_size_xyz_mm = [lx, ly, lz];
    Ok(())
}

fn when_run_soft_jaw_wizard(world: &mut BddWorld) -> Result<(), StepError> {
    let [lx, ly, _lz] = world.setups_ext.part_size_xyz_mm;
    let clamp_axis = world
        .rng
        .pick("softjaw_clamp_axis", &ViseClampAxis::ALL)
        .copied()
        .ok_or_else(|| StepError::Execution("empty ViseClampAxis::ALL".to_string()))?;
    let jaw_width = lx.max(ly) + world.rng.f64_step("softjaw_extra_w_mm", 30.0, 50.0, 2.0);
    let jaw_depth = world.rng.f64_step("softjaw_depth_mm", 22.0, 30.0, 2.0);
    let jaw_height = world.rng.f64_step("softjaw_height_mm", 28.0, 40.0, 2.0);
    let jaw_gap = world.rng.f64_step("softjaw_gap_mm", 4.0, 10.0, 1.0);
    let grip_depth = world.rng.f64_step("softjaw_grip_depth_mm", 3.0, 6.0, 0.5);
    let part_clearance = world.rng.f64_step("softjaw_clearance_mm", 0.05, 0.25, 0.05);
    let corner_relief = world
        .rng
        .f64_step("softjaw_corner_relief_mm", 1.0, 2.0, 0.5);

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

    let config = SoftJawConfig {
        clamp_axis,
        jaw_width_mm: jaw_width,
        jaw_depth_mm: jaw_depth,
        jaw_height_mm: jaw_height,
        jaw_gap_mm: jaw_gap,
        grip_depth_mm: grip_depth,
        part_clearance_mm: part_clearance,
        corner_relief_radius_mm: corner_relief,
        mounting_bolt_pattern: SoftJawBoltPattern::Milo4Inch,
        output_mode: SoftJawOutputMode::Both,
        ..SoftJawConfig::default()
    };

    let outcome = world
        .driver
        .run_soft_jaw_wizard(project, doc, model_ref, &config)?;
    world.mark_driver_exercised();

    world.setups_ext.soft_jaw_config = Some(config);
    world.setups_ext.soft_jaw_outcome = Some(outcome);
    Ok(())
}

fn then_soft_jaw_creates_machinable_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = world
        .setups_ext
        .soft_jaw_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("soft_jaw_outcome".to_string()))?;

    let sj_setup = outcome.machining_setup.as_ref().ok_or_else(|| {
        StepError::Assertion("SoftJawPlan produced no machining_setup".to_string())
    })?;
    let sj_sketch = outcome
        .pocket_sketch
        .as_ref()
        .ok_or_else(|| StepError::Assertion("SoftJawPlan produced no pocket_sketch".to_string()))?;

    if sj_setup.operations.is_empty() {
        return Err(StepError::Assertion(
            "soft-jaw machining setup contains zero operations".to_string(),
        ));
    }
    if sj_sketch.entities.is_empty() {
        return Err(StepError::Assertion(
            "soft-jaw pocket sketch contains zero entities".to_string(),
        ));
    }
    if !outcome.has_both_pockets {
        return Err(StepError::Assertion(
            "expected non-empty clamping pockets in both fixed and movable jaws".to_string(),
        ));
    }
    Ok(())
}

/// Validates that `stl_bytes` is a valid binary STL encoding a closed 2-manifold triangle mesh
/// with positive enclosed volume (every directed half-edge has exactly one opposing twin).
/// Exposed publicly for negative unit tests.
pub fn verify_closed_binary_stl_mesh(
    label: &str,
    stl_bytes: &[u8],
    expected_tri_count: usize,
) -> Result<(), StepError> {
    if stl_bytes.len() < 84 {
        return Err(StepError::Assertion(format!(
            "{label} STL buffer too short ({} bytes < 84)",
            stl_bytes.len()
        )));
    }
    let header_tris =
        u32::from_le_bytes([stl_bytes[80], stl_bytes[81], stl_bytes[82], stl_bytes[83]]) as usize;
    if header_tris == 0 || header_tris != expected_tri_count {
        return Err(StepError::Assertion(format!(
            "{label} STL triangle count mismatch: header={header_tris}, expected={expected_tri_count}"
        )));
    }
    let expected_len = 84 + header_tris * 50;
    if stl_bytes.len() != expected_len {
        return Err(StepError::Assertion(format!(
            "{label} STL byte length {} != expected {expected_len}",
            stl_bytes.len()
        )));
    }

    let read_f32 = |off: usize| -> f64 {
        f64::from(f32::from_le_bytes([
            stl_bytes[off],
            stl_bytes[off + 1],
            stl_bytes[off + 2],
            stl_bytes[off + 3],
        ]))
    };
    type QuantVertex = (i64, i64, i64);
    let quantize = |p: DVec3| -> QuantVertex {
        (
            (p.x * 1e4).round() as i64,
            (p.y * 1e4).round() as i64,
            (p.z * 1e4).round() as i64,
        )
    };

    let mut directed_edges: HashMap<(QuantVertex, QuantVertex), usize> =
        HashMap::with_capacity(header_tris * 3);
    let mut signed_vol6 = 0.0_f64;

    for t in 0..header_tris {
        let base = 84 + t * 50;
        let v0 = DVec3::new(
            read_f32(base + 12),
            read_f32(base + 16),
            read_f32(base + 20),
        );
        let v1 = DVec3::new(
            read_f32(base + 24),
            read_f32(base + 28),
            read_f32(base + 32),
        );
        let v2 = DVec3::new(
            read_f32(base + 36),
            read_f32(base + 40),
            read_f32(base + 44),
        );
        if !v0.is_finite() || !v1.is_finite() || !v2.is_finite() {
            return Err(StepError::Assertion(format!(
                "{label} STL triangle #{t} contains non-finite vertex"
            )));
        }
        signed_vol6 += v0.dot(v1.cross(v2));

        let q0 = quantize(v0);
        let q1 = quantize(v1);
        let q2 = quantize(v2);
        if q0 == q1 || q1 == q2 || q2 == q0 {
            continue;
        }
        for (a, b) in [(q0, q1), (q1, q2), (q2, q0)] {
            *directed_edges.entry((a, b)).or_insert(0) += 1;
        }
    }

    let mut open_edges = 0usize;
    for (&(a, b), &count) in &directed_edges {
        let twin_count = directed_edges.get(&(b, a)).copied().unwrap_or(0);
        if count != twin_count {
            open_edges += 1;
        }
    }
    if open_edges > 0 {
        return Err(StepError::Assertion(format!(
            "{label} STL mesh is not closed: found {open_edges} unmatched directed half-edges"
        )));
    }
    let volume_mm3 = signed_vol6 / 6.0;
    if volume_mm3 <= 1.0 {
        return Err(StepError::Assertion(format!(
            "{label} STL mesh enclosed volume is non-positive ({volume_mm3:.3} mm³)"
        )));
    }
    Ok(())
}

fn then_soft_jaw_stls_are_closed_meshes(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = world
        .setups_ext
        .soft_jaw_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("soft_jaw_outcome".to_string()))?;

    let fixed = outcome
        .fixed_jaw_stl
        .as_deref()
        .ok_or_else(|| StepError::Assertion("SoftJawPlan missing fixed_jaw_stl".to_string()))?;
    let movable = outcome
        .movable_jaw_stl
        .as_deref()
        .ok_or_else(|| StepError::Assertion("SoftJawPlan missing movable_jaw_stl".to_string()))?;

    verify_closed_binary_stl_mesh("fixed soft jaw", fixed, outcome.fixed_jaw_triangle_count)?;
    verify_closed_binary_stl_mesh(
        "movable soft jaw",
        movable,
        outcome.movable_jaw_triangle_count,
    )?;
    Ok(())
}

// ── Scenario 12 & 13: 4th-Axis Rotary Setup Configuration ────────────────────────────────────────

fn given_3d_part_inside_cylindrical_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("rot_part_x_mm", 36.0, 64.0, 2.0);
    let ly = world.rng.f64_step("rot_part_y_mm", 16.0, 26.0, 2.0);
    let lz = world.rng.f64_step("rot_part_z_mm", 16.0, 26.0, 2.0);
    let (mut project, doc, step_bytes) = build_plate_project_and_doc(
        lx,
        ly,
        lz,
        "4th-Axis Rotary Setup Project",
        "bdd_rotary_part.step",
    )?;
    project.setups[0].wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("bdd_rotary_part.step", step_bytes);
    world.setups_ext.part_size_xyz_mm = [lx, ly, lz];
    Ok(())
}

fn when_enable_rotary_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let [lx, ly, lz] = world.setups_ext.part_size_xyz_mm;
    let axis = world
        .rng
        .pick("rot_axis", &[RotaryAxisKind::XAxis, RotaryAxisKind::YAxis])
        .copied()
        .ok_or_else(|| StepError::Execution("empty rotary axis choices".to_string()))?;
    let mode = world
        .rng
        .pick(
            "rot_drive_mode",
            &[
                RotaryDriveMode::TwoLinearPlusRotary,
                RotaryDriveMode::Indexed3Plus1,
                RotaryDriveMode::Simultaneous4Axis,
            ],
        )
        .copied()
        .ok_or_else(|| StepError::Execution("empty rotary mode choices".to_string()))?;
    let off_a = world.rng.f64_step("rot_center_off_a_mm", -3.0, 3.0, 0.5);
    let off_b = world.rng.f64_step("rot_center_off_b_mm", -3.0, 3.0, 0.5);
    let clr_off = world.rng.f64_step("rot_clearance_off_mm", 6.0, 16.0, 1.0);
    let chuck_len = world.rng.f64_step("rot_chuck_len_mm", 16.0, 32.0, 2.0);
    let chuck_dia = world.rng.f64_step("rot_chuck_dia_mm", 55.0, 85.0, 5.0);
    let chuck_end_pos = world.rng.bool_choice("rot_chuck_end_positive");

    let stock_dia = (ly.hypot(lz).max(lx.hypot(lz)) + 8.0).ceil();
    let stock_len = lx.max(ly) + 12.0;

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

    let setup = &mut project.setups[0];
    setup.stock = StockConfig::FixedCylinder {
        axis: axis.to_stock_axis(),
        diameter: ParamLength::from_mm(stock_dia),
        length: ParamLength::from_mm(stock_len),
        axial_top_offset: ParamLength::from_mm(4.0),
    };
    setup.rotary = RotaryConfig {
        mode,
        axis,
        direction: RotaryDirection::RightHandCcw,
        axis_letter_override: None,
        center_offset_wcs: [ParamLength::from_mm(off_a), ParamLength::from_mm(off_b)],
        clearance_radial_offset: ParamLength::from_mm(clr_off),
        chuck_end_positive: chuck_end_pos,
        chuck_length: ParamLength::from_mm(chuck_len),
        chuck_diameter: ParamLength::from_mm(chuck_dia),
        unwind_mode: chip_cam::RotaryUnwindMode::ContinuousMultiTurn,
    };

    let resolved = world.driver.resolve_setup(&project, 0, doc, model_ref)?;
    world.mark_driver_exercised();
    world.project = Some(project);

    let expected_center = match axis {
        RotaryAxisKind::XAxis => DVec3::new(0.0, off_a, off_b),
        RotaryAxisKind::YAxis => DVec3::new(off_a, 0.0, off_b),
        RotaryAxisKind::ZAxis => DVec3::new(off_a, off_b, 0.0),
    };

    world.setups_ext.resolved_setup = Some(resolved);
    world.setups_ext.rotary_expected = Some(RotaryExpectation {
        axis,
        expected_letter: axis.default_letter(),
        expected_center_wcs: expected_center,
        clearance_radial_offset_mm: clr_off,
        chuck_length_mm: chuck_len,
        chuck_diameter_mm: chuck_dia,
        chuck_end_positive: chuck_end_pos,
    });
    Ok(())
}

/// Verifies `rot` matches generated rotary centerline, clearance radius, and chuck keep-out zone.
/// Exposed publicly for negative unit tests.
pub fn verify_resolved_rotary_config(
    rot: &ResolvedRotaryConfig,
    exp: &RotaryExpectation,
) -> Result<(), StepError> {
    if rot.axis != exp.axis || rot.axis_letter != exp.expected_letter {
        return Err(StepError::Assertion(format!(
            "rotary axis/letter mismatch: got ({:?}, {}), expected ({:?}, {})",
            rot.axis, rot.axis_letter, exp.axis, exp.expected_letter
        )));
    }
    if (rot.center_wcs - exp.expected_center_wcs).length() > 1e-5 {
        return Err(StepError::Assertion(format!(
            "rotary centerline {:?} != expected {:?}",
            rot.center_wcs, exp.expected_center_wcs
        )));
    }
    let expected_clr = rot.stock_outer_radius_mm + exp.clearance_radial_offset_mm;
    if (rot.clearance_radius_mm - expected_clr).abs() > 1e-4
        || rot.clearance_radius_mm <= rot.stock_outer_radius_mm
    {
        return Err(StepError::Assertion(format!(
            "rotary clearance_radius_mm ({:.4}) != stock_outer_radius ({:.4}) + offset ({:.4})",
            rot.clearance_radius_mm, rot.stock_outer_radius_mm, exp.clearance_radial_offset_mm
        )));
    }
    let actual_chuck_len = rot.chuck_u_max - rot.chuck_u_min;
    if (actual_chuck_len - exp.chuck_length_mm).abs() > 1e-4 {
        return Err(StepError::Assertion(format!(
            "chuck axial length {actual_chuck_len:.4} mm != expected {:.4} mm",
            exp.chuck_length_mm
        )));
    }
    if exp.chuck_end_positive {
        if (rot.chuck_u_min - rot.stock_u_max).abs() > 1e-4 {
            return Err(StepError::Assertion(format!(
                "positive-end chuck_u_min ({:.4}) != stock_u_max ({:.4})",
                rot.chuck_u_min, rot.stock_u_max
            )));
        }
    } else if (rot.chuck_u_max - rot.stock_u_min).abs() > 1e-4 {
        return Err(StepError::Assertion(format!(
            "negative-end chuck_u_max ({:.4}) != stock_u_min ({:.4})",
            rot.chuck_u_max, rot.stock_u_min
        )));
    }
    let min_expected_chuck_r = (0.5 * exp.chuck_diameter_mm).max(rot.stock_outer_radius_mm);
    if (rot.chuck_radius_mm - min_expected_chuck_r).abs() > 1e-4 {
        return Err(StepError::Assertion(format!(
            "chuck_radius_mm ({:.4}) != expected ({min_expected_chuck_r:.4})",
            rot.chuck_radius_mm
        )));
    }
    Ok(())
}

fn then_rotary_setup_establishes_centerline_clearance_and_chuck(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let resolved = world
        .setups_ext
        .resolved_setup
        .as_ref()
        .ok_or_else(|| StepError::MissingState("resolved_setup".to_string()))?;
    let exp = world
        .setups_ext
        .rotary_expected
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_expected".to_string()))?;
    let rot = resolved
        .rotary
        .as_ref()
        .ok_or_else(|| StepError::Assertion("ResolvedSetup.rotary is None".to_string()))?;
    verify_resolved_rotary_config(rot, exp)
}

fn given_standard_3axis_setup_with_3d_part(world: &mut BddWorld) -> Result<(), StepError> {
    given_3d_part_model(world)?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    project.setups[0].rotary.mode = RotaryDriveMode::Disabled3Axis;
    Ok(())
}

fn when_assign_rotary_op_to_3axis_setup_and_validate(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let op_kind = world
        .rng
        .pick(
            "rotary_op_kind",
            &[OperationKind::Rotary2Linear, OperationKind::Rotary4AxisSim],
        )
        .copied()
        .ok_or_else(|| StepError::Execution("empty rotary op kinds".to_string()))?;

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;

    let tool_id = find_ball_endmill_id(project)?;
    let mut op = Operation::new("op_rot_bad", "Rotary Op On 3-Axis Setup", op_kind);
    op.tool_id = Some(tool_id);
    project.setups[0].operations.push(op);

    let proj_clone = project.clone();
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let report = world
        .driver
        .validate_project(&proj_clone, None, Some(doc), model_ref, None)?;
    world.mark_driver_exercised();
    world.setups_ext.validation_reports.clear();
    world
        .setups_ext
        .validation_reports
        .push(("rotary_on_3axis".to_string(), report));
    Ok(())
}

fn then_validation_fails_with_rotary_requirement_error(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (_, report) = world
        .setups_ext
        .validation_reports
        .last()
        .ok_or_else(|| StepError::MissingState("validation_reports".to_string()))?;
    verify_validation_report_has_error_matching(
        report,
        &["4th-axis rotary", "rotary"],
        "4th-axis rotary op on 3-axis setup",
    )
}

// ── Unit & Negative Assertion Tests (Rule 4) ─────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use chip_cam::ToolpathBuilder;

    use super::*;

    #[test]
    fn negative_wcs_anchor_assertion_rejects_misaligned_offset() {
        let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(80.0),
            depth_y: ParamLength::from_mm(60.0),
            height_z: ParamLength::from_mm(20.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        let resolved = match setup.resolve(&CadDocument::empty(), DisplayUnit::Millimeter) {
            Ok(r) => r,
            Err(e) => panic!("setup resolve failed: {e}"),
        };
        // Claiming a non-zero offset when actual offset was ZERO must fail!
        let err = verify_wcs_shifted_anchor_at_origin(
            &resolved,
            BoxAnchor27::TOP_CENTER,
            DVec3::new(3.0, 0.0, 0.0),
        );
        assert!(matches!(err, Err(StepError::Assertion(_))));
    }

    #[test]
    fn negative_stock_expectation_rejects_wrong_dimensions() {
        let stock = ResolvedStockGeometry::axis_aligned_box(Aabb3::new(
            DVec3::new(-25.0, -20.0, -10.0),
            DVec3::new(25.0, 20.0, 0.0),
        ));
        let wrong = StockExpectation {
            expected_size_xyz: Some(DVec3::new(60.0, 40.0, 10.0)),
            expected_cylinder_axis: None,
            expected_radius_mm: None,
            expected_length_mm: None,
        };
        assert!(matches!(
            verify_resolved_stock_matches_expectation("FixedBox", &stock, &wrong),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_part_bounds_unpolluted_rejects_shifted_bounds() {
        let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(60.0),
            depth_y: ParamLength::from_mm(40.0),
            height_z: ParamLength::from_mm(12.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        let before = match setup.resolve(&CadDocument::empty(), DisplayUnit::Millimeter) {
            Ok(r) => r,
            Err(e) => panic!("resolve before failed: {e}"),
        };
        let mut after = before.clone();
        after.model_aabb_wcs.max.x += 10.0;
        assert!(matches!(
            verify_part_bounds_unpolluted(&before, &after),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_keepout_assertion_rejects_intruding_cut() {
        let keepout = Aabb2 {
            min: DVec2::new(-10.0, -10.0),
            max: DVec2::new(10.0, 10.0),
        };
        let mut b = ToolpathBuilder::new("intruding_cut");
        b.rapid_to(DVec3::new(-20.0, 0.0, 5.0));
        b.linear_to(DVec3::new(-20.0, 0.0, -2.0), 300.0, MotionRole::Plunge);
        b.linear_to(DVec3::new(20.0, 0.0, -2.0), 800.0, MotionRole::Cut);
        let tp = b.finish();
        assert!(matches!(
            verify_cutting_passes_outside_keepout_box(&tp, keepout, 3.0, 2.0),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_flip_invariance_rejects_asymmetric_pins() {
        let asymmetric = vec![DVec2::new(-30.0, 0.0), DVec2::new(30.0, 5.0)];
        assert!(matches!(
            verify_pins_flip_invariant(&asymmetric, FlipAxis::XAxis, 0.0),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_closed_stl_checker_rejects_open_single_triangle_mesh() {
        let mut stl = vec![0u8; 84 + 50];
        stl[80..84].copy_from_slice(&1u32.to_le_bytes());
        // Single triangle (0,0,0) -> (10,0,0) -> (0,10,0) — open, NOT closed!
        let write_f32 = |buf: &mut [u8], off: usize, v: f32| {
            buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
        };
        write_f32(&mut stl, 84 + 12, 0.0);
        write_f32(&mut stl, 84 + 16, 0.0);
        write_f32(&mut stl, 84 + 20, 0.0);
        write_f32(&mut stl, 84 + 24, 10.0);
        write_f32(&mut stl, 84 + 28, 0.0);
        write_f32(&mut stl, 84 + 32, 0.0);
        write_f32(&mut stl, 84 + 36, 0.0);
        write_f32(&mut stl, 84 + 40, 10.0);
        write_f32(&mut stl, 84 + 44, 0.0);

        assert!(matches!(
            verify_closed_binary_stl_mesh("open_tri", &stl, 1),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_rotary_config_assertion_rejects_wrong_clearance_and_chuck() {
        let rot = ResolvedRotaryConfig {
            mode: RotaryDriveMode::Simultaneous4Axis,
            axis: RotaryAxisKind::XAxis,
            direction: RotaryDirection::RightHandCcw,
            axis_letter: 'A',
            center_wcs: DVec3::ZERO,
            stock_u_min: -30.0,
            stock_u_max: 30.0,
            stock_outer_radius_mm: 20.0,
            clearance_radius_mm: 20.0, // Not > stock_outer_radius_mm!
            chuck_end_positive: false,
            chuck_u_min: -50.0,
            chuck_u_max: -30.0,
            chuck_radius_mm: 32.5,
            tailstock_tip_u_mm: None,
            unwind_mode: chip_cam::RotaryUnwindMode::ContinuousMultiTurn,
        };
        let exp = RotaryExpectation {
            axis: RotaryAxisKind::XAxis,
            expected_letter: 'A',
            expected_center_wcs: DVec3::ZERO,
            clearance_radial_offset_mm: 10.0,
            chuck_length_mm: 20.0,
            chuck_diameter_mm: 65.0,
            chuck_end_positive: false,
        };
        assert!(matches!(
            verify_resolved_rotary_config(&rot, &exp),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_validation_report_matcher_rejects_valid_report() {
        let clean = ProjectValidationReport::default();
        assert!(matches!(
            verify_validation_report_has_error_matching(&clean, &["stock"], "test"),
            Err(StepError::Assertion(_))
        ));
    }
}
