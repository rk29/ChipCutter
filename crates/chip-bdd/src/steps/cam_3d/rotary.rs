//! BDD steps for 4th-axis rotary surfacing bounds & chuck keep-out, indexed multi-angle
//! stock carryover, and rotary validation (`rotary_4axis_machining.feature`).

use std::sync::atomic::AtomicBool;

use chip_cad::{CadKernel, MeshImportOptions, MonstertruckKernel, load_mesh_cad_document};
use chip_cam::{
    BoxAnchor27, ClEvent, GeneratedToolpath, GeometrySelectionItem, HeightReference, HeightSpec,
    MachiningBoundaryMode, MotionRole, Operation, OperationKind, OperationRotaryMode,
    RestMachiningMode, RotaryAxialBoundaryMode, RotaryAxisKind, RotaryCutDirection,
    RotaryDriveMode, RotaryPatternMode, SegmentMotion3D, Setup, StockAxis, StockConfig,
    StrategyParams, ToolContainmentMode, WcsOriginMode, WorkOffsetSlot,
    generate_operation_toolpath_with_rest, rotary_chuck_guard_u,
    validate_toolpath_rotary_chuck_clearance,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DisplayUnit, ParamLength};
use chip_project::{DiagnosticSeverity, ProjectValidationReport};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};

use crate::{
    registry::{StepError, StepRegistry},
    steps::{
        cad::build_parametric_plate_step,
        common::{
            ball_endmill, cached_toolpath, cutting_path_length_mm, flat_endmill,
            project_with_model, rect_ccw_polyline,
        },
    },
    world::BddWorld,
};

use super::{
    geometry::build_rotary_shaft_stl,
    state::{RotaryBoundsState, RotaryIndexedCarryoverState, RotaryValidationState},
};

pub(super) fn register(reg: &mut StepRegistry) {
    // File 3: rotary_4axis_machining.feature
    reg.given(
        "a 4th-axis rotary setup with a 3D shaft inside cylindrical stock and a rotary chuck keep-out zone",
        given_rotary_setup_with_shaft_and_chuck,
    );
    reg.given(
        "a 4th-axis rotary surfacing operation configured with explicit axial bounds and a partial angular span extending toward the chuck",
        given_rotary_surfacing_with_explicit_bounds_and_sector,
    );
    reg.then(
        "every rotary cutting move stays within the configured axial and angular bounds and outside the rotary chuck keep-out clearance",
        then_rotary_cuts_stay_within_bounds_and_clear_of_chuck,
    );

    reg.given(
        "a 4th-axis rotary setup with a 3D bar inside cylindrical stock and sequential indexed roughing operations at distinct rotary angles with rest machining enabled",
        given_indexed_rotary_setup_with_sequential_rest_ops,
    );
    reg.then(
        "the subsequent indexed rotary roughing pass carries remaining stock from the preceding angle and cuts less material than without stock carryover",
        then_indexed_rotary_carries_stock_and_cuts_less,
    );

    reg.given(
        "a 4th-axis rotary setup containing a rotary operation with an inverted angular span and a wrapped 2D operation intruding into the rotary chuck keep-out zone",
        given_rotary_setup_with_inverted_span_and_chuck_wrap,
    );
    reg.when(
        "I validate the rotary operations in the project",
        when_validate_rotary_ops,
    );
    reg.then(
        "validation fails with an error for the inverted rotary angular span",
        then_validation_fails_for_inverted_rotary_span,
    );
    reg.then(
        "validation emits a warning that the wrapped geometry intrudes into the rotary chuck keep-out zone",
        then_validation_warns_wrapped_chuck_intrusion,
    );
}

// ── Scenario 6: 4th-Axis Rotary Bounds & Chuck Keep-Out ──────────────────────────────────────────

fn given_rotary_setup_with_shaft_and_chuck(world: &mut BddWorld) -> Result<(), StepError> {
    let shaft_len = world.rng.f64_step("s6_shaft_len_mm", 70.0, 90.0, 5.0);
    let base_r = world.rng.f64_step("s6_shaft_base_r_mm", 9.0, 12.0, 1.0);
    let lobe_amp = world.rng.f64_step("s6_lobe_amp_mm", 2.0, 3.5, 0.5);
    let stock_d = 2.0 * (base_r + lobe_amp + 2.0);
    let chuck_len = world.rng.f64_step("s6_chuck_len_mm", 14.0, 20.0, 2.0);
    let chuck_d = stock_d + 16.0;

    let stl_bytes = build_rotary_shaft_stl(shaft_len, base_r, lobe_amp, 24, 36);
    let cad_doc = load_mesh_cad_document(
        "bdd_rotary_shaft.stl",
        &stl_bytes,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load rotary shaft STL: {e}")))?;

    let mut setup = Setup::new("setup_1", "Setup 1 — 4th-Axis Rotary", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_d),
        length: ParamLength::from_mm(shaft_len),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.chuck_end_positive = false;
    setup.rotary.chuck_length = ParamLength::from_mm(chuck_len);
    setup.rotary.chuck_diameter = ParamLength::from_mm(chuck_d);
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(5.0);

    let resolved = setup
        .resolve_immutable(&cad_doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve rotary setup: {e}")))?;
    let rot = resolved
        .rotary
        .ok_or_else(|| StepError::Execution("rotary config did not resolve".to_string()))?;

    let project = project_with_model(
        world,
        "4th-Axis Rotary Bounds Project",
        "bdd_rotary_shaft.stl",
        &stl_bytes,
        setup,
    );
    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_3d.rotary_bounds = Some(RotaryBoundsState {
        explicit_u_start_mm: 0.0,
        explicit_u_end_mm: 0.0,
        start_angle_deg: 0.0,
        end_angle_deg: 360.0,
        chuck_guard_u_mm: 0.0,
        resolved_rotary: rot,
        tool_d_mm: 0.0,
    });
    Ok(())
}

fn given_rotary_surfacing_with_explicit_bounds_and_sector(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let tool_d = world.rng.f64_step("s6_rotary_ball_d_mm", 4.0, 6.0, 2.0);
    let start_ang = world.rng.f64_step("s6_start_ang_deg", 20.0, 70.0, 10.0);
    let ang_span = world.rng.f64_step("s6_ang_span_deg", 110.0, 180.0, 10.0);
    let end_ang = start_ang + ang_span;
    let right_trim = world.rng.f64_step("s6_u_end_trim_mm", 6.0, 12.0, 2.0);

    let (rot, u_start_req, u_end_req, guard_u) = {
        let st = world
            .cam_3d
            .rotary_bounds
            .as_mut()
            .ok_or_else(|| StepError::MissingState("rotary_bounds".to_string()))?;
        let rot = st.resolved_rotary;
        let guard_u = rotary_chuck_guard_u(&rot, tool_d);
        // Intentionally request `explicit_u_start` reaching into the -X chuck keep-out zone
        // so the rotary window MUST clamp it to `guard_u`!
        let u_start_req = rot.stock_u_min + 2.0;
        let u_end_req = (rot.stock_u_max - right_trim).max(guard_u + 14.0);
        st.explicit_u_start_mm = u_start_req;
        st.explicit_u_end_mm = u_end_req;
        st.start_angle_deg = start_ang;
        st.end_angle_deg = end_ang;
        st.chuck_guard_u_mm = guard_u;
        st.tool_d_mm = tool_d;
        (rot, u_start_req, u_end_req, guard_u)
    };
    let _ = rot;
    world
        .rng
        .record_param("s6_chuck_guard_u_mm", format!("{guard_u:.4}"));
    world
        .rng
        .record_param("s6_explicit_u_start_mm", format!("{u_start_req:.4}"));
    world
        .rng
        .record_param("s6_explicit_u_end_mm", format!("{u_end_req:.4}"));

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tool = ball_endmill("bdd_s6_ball", 1, tool_d)
        .flute_length(20.0)
        .build();
    project.ensure_tool_embedded(&tool);

    let mut op = Operation::new(
        "op_s6_rotary",
        "4th-Axis Rotary Surfacing",
        OperationKind::Rotary2Linear,
    );
    op.tool_id = Some(tool.id.clone());
    op.preset_id = tool.presets.first().map(|p| p.id.clone());
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    if let StrategyParams::Rotary2Linear(p) = op.strategy_mut() {
        p.pattern = RotaryPatternMode::AxialParallel;
        p.cut_direction = RotaryCutDirection::ZigZag;
        p.stepover = ParamLength::from_mm(3.0);
        p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ExplicitRange;
        p.axial_boundary.axial_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.axial_boundary.explicit_u_start = ParamLength::from_mm(u_start_req);
        p.axial_boundary.explicit_u_end = ParamLength::from_mm(u_end_req);
        p.axial_boundary.start_angle_deg = start_ang;
        p.axial_boundary.end_angle_deg = end_ang;
    }

    project.setups[world.active_setup_idx].operations = vec![op];
    Ok(())
}

/// Verifies every rotary cutting segment stays within `[effective_u_start, u_end]`, within
/// `[start_angle_deg, end_angle_deg]`, and strictly clears the rotary chuck keep-out zone.
/// Exposed publicly for negative unit testing.
pub fn verify_rotary_bounds_and_chuck_clearance(
    tp: &GeneratedToolpath,
    st: &RotaryBoundsState,
) -> Result<(), StepError> {
    validate_toolpath_rotary_chuck_clearance(
        tp,
        &st.resolved_rotary,
        st.tool_d_mm,
        None,
        "4th-Axis Rotary Surfacing",
    )
    .map_err(|e| StepError::Assertion(format!("rotary chuck clearance failed: {e}")))?;

    let effective_u_min = st.explicit_u_start_mm.max(st.chuck_guard_u_mm);
    let effective_u_max = st.explicit_u_end_mm;
    let u_tol = 0.25;
    let ang_tol = 0.5;
    let mut rotary_cut_count = 0usize;

    for seg in &tp.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) {
            rotary_cut_count += 1;
            for pt in [seg.start_wcs, seg.end_wcs] {
                let u = pt.x; // XAxis rotary
                if u < effective_u_min - u_tol || u > effective_u_max + u_tol {
                    return Err(StepError::Assertion(format!(
                        "rotary cutting move axial U={u:.3} mm violates clamped axial bounds [{effective_u_min:.3}, {effective_u_max:.3}] mm (chuck guard={:.3} mm)",
                        st.chuck_guard_u_mm
                    )));
                }
            }
            for ang in [seg.start_rotary_deg, seg.end_rotary_deg] {
                if ang < st.start_angle_deg - ang_tol || ang > st.end_angle_deg + ang_tol {
                    return Err(StepError::Assertion(format!(
                        "rotary cutting move angle {ang:.2}° violates configured angular span [{:.2}°, {:.2}°]",
                        st.start_angle_deg, st.end_angle_deg
                    )));
                }
            }
        }
    }

    if rotary_cut_count == 0 {
        return Err(StepError::Assertion(
            "4th-axis rotary operation emitted zero rotary cutting moves".to_string(),
        ));
    }
    Ok(())
}

fn then_rotary_cuts_stay_within_bounds_and_clear_of_chuck(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .rotary_bounds
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_bounds".to_string()))?;
    let tp = cached_toolpath(world, world.active_setup_idx, 0, "rotary surfacing")?;
    verify_rotary_bounds_and_chuck_clearance(&tp, st)
}

// ── Scenario 7: Indexed Multi-Angle Rotary Stock Carryover ───────────────────────────────────────

fn given_indexed_rotary_setup_with_sequential_rest_ops(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let bar_len = world.rng.f64_step("s7_bar_len_mm", 44.0, 56.0, 4.0);
    let bar_side = world.rng.f64_step("s7_bar_side_mm", 14.0, 18.0, 2.0);
    // Inscribed square bar inside cylindrical stock (stock radius comfortably > half-diagonal)
    let stock_d = ((bar_side * std::f64::consts::SQRT_2) + 8.0).ceil();
    let tool_d = world.rng.f64_step("s7_tool_d_mm", 6.0, 8.0, 2.0);
    let angle_first = 0.0_f64;
    let angle_second = world
        .rng
        .pick("s7_second_index_deg", &[90.0_f64, 270.0_f64])
        .copied()
        .unwrap_or(90.0);

    // Extrude a square bar centered in YZ around (0, 0) along X in [0, bar_len]
    let step_text = build_parametric_plate_step(
        "bdd_indexed_bar.step",
        [bar_len, bar_side, bar_side],
        -0.5 * bar_side,
        &[],
        &[],
        false,
    )?;
    let cad_doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_indexed_bar.step",
            step_text.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load indexed bar STEP: {e}")))?;

    let tool = flat_endmill("bdd_s7_flat", 1, tool_d)
        .flute_length(22.0)
        .build();

    let mut setup = Setup::new(
        "setup_1",
        "Setup 1 — Indexed 3+1 Carryover",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_d),
        length: ParamLength::from_mm(bar_len + 8.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Indexed3Plus1;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.chuck_end_positive = false;
    setup.rotary.chuck_length = ParamLength::from_mm(0.0);
    setup.rotary.chuck_diameter = ParamLength::from_mm(stock_d + 8.0);
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(5.0);

    let make_indexed_adaptive = |id: &str, name: &str, angle_deg: f64, rest: bool| -> Operation {
        let mut op = Operation::new(id, name, OperationKind::Adaptive3D);
        op.tool_id = Some(tool.id.clone());
        op.preset_id = tool.presets.first().map(|p| p.id.clone());
        op.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg };
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        // Cut down to the centerline (Z = 0) across full StockBox so the 0° pass removes the upper
        // quadrants of cylindrical stock that overlap with the subsequent 90°/270° indexed roughing pass!
        op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -0.5 * bar_side);
        op.passes.stock_to_leave_radial = ParamLength::from_mm(0.2);
        op.passes.stock_to_leave_axial = ParamLength::from_mm(0.2);
        if rest {
            op.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
                source_op_ids: vec!["op_s7_idx0".to_string()],
            };
        }
        if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
            p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
            p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
            p.max_roughing_stepdown = ParamLength::from_mm(3.5);
            p.fine_stepdown = ParamLength::from_mm(0.0);
            p.adaptive.optimal_load = ParamLength::from_mm(0.45 * tool_d);
        }
        op
    };

    let op0 = make_indexed_adaptive("op_s7_idx0", "Indexed 0deg Rough", angle_first, false);
    let op1 = make_indexed_adaptive("op_s7_idx1", "Indexed Next Rest Rough", angle_second, true);
    setup.operations = vec![op0, op1];

    let mut project = project_with_model(
        world,
        "Indexed Multi-Angle Rotary Carryover Project",
        "bdd_indexed_bar.step",
        step_text.as_bytes(),
        setup,
    );
    project.ensure_tool_embedded(&tool);

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_3d.rotary_indexed = Some(RotaryIndexedCarryoverState {
        angle_first_deg: angle_first,
        angle_second_deg: angle_second,
    });
    Ok(())
}

/// Verifies that the second indexed rotary roughing pass operates at `angle_second_deg` and cuts
/// strictly less material (shorter cutting path length) with in-setup rotary carryover than without.
/// Exposed publicly for negative unit testing.
pub fn verify_indexed_rotary_carryover_reduction(
    tp_first: &GeneratedToolpath,
    tp_second_with_carryover: &GeneratedToolpath,
    tp_second_without_carryover: &GeneratedToolpath,
    angle_first_deg: f64,
    angle_second_deg: f64,
) -> Result<(), StepError> {
    let first_len = cutting_path_length_mm(tp_first);
    if first_len <= 1.0 {
        return Err(StepError::Assertion(format!(
            "first indexed rotary operation at {angle_first_deg:.1}° emitted negligible cutting length ({first_len:.2} mm)"
        )));
    }

    // Verify second toolpath carries the expected rotary index angle (in ClEvent::RotaryIndex and segments)
    let has_expected_angle = tp_second_with_carryover.events.iter().any(|ev| {
        matches!(
            ev,
            ClEvent::RotaryIndex { angle_deg, .. }
                if (*angle_deg - angle_second_deg).abs() < 0.5
        )
    }) || tp_second_with_carryover.segments_wcs.iter().any(|seg| {
        (seg.start_rotary_deg - angle_second_deg).abs() < 0.5
            && (seg.end_rotary_deg - angle_second_deg).abs() < 0.5
    });
    if !has_expected_angle {
        return Err(StepError::Assertion(format!(
            "second indexed rotary toolpath did not position to expected index angle {angle_second_deg:.1}°"
        )));
    }

    let with_len = cutting_path_length_mm(tp_second_with_carryover);
    let without_len = cutting_path_length_mm(tp_second_without_carryover);
    if without_len <= 1.0 {
        return Err(StepError::Assertion(
            "baseline indexed rotary operation without carryover emitted negligible cutting length"
                .to_string(),
        ));
    }
    if with_len >= without_len - 1.0 {
        return Err(StepError::Assertion(format!(
            "indexed rotary carryover did not reduce cutting path length at {angle_second_deg:.1}°: with carryover={with_len:.2} mm vs without carryover={without_len:.2} mm"
        )));
    }
    Ok(())
}

fn then_indexed_rotary_carries_stock_and_cuts_less(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .rotary_indexed
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_indexed".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;

    let tp0 = cached_toolpath(world, world.active_setup_idx, 0, "indexed op 0")?;
    let tp1_carryover = cached_toolpath(world, world.active_setup_idx, 1, "indexed op 1")?;

    // Compute baseline Op 1 with rest machining disabled (no carryover stock)
    let setup = &project.setups[world.active_setup_idx];
    let resolved = setup
        .resolve_with_sketches(cad_doc, &project.sketches, project.display_units)
        .map_err(|e| StepError::Execution(format!("resolve indexed setup for baseline: {e}")))?;
    let mut op1_no_rest = setup.operations[1].clone();
    op1_no_rest.passes.rest_machining.mode = RestMachiningMode::Disabled;
    let tool_id = op1_no_rest
        .tool_id
        .as_ref()
        .ok_or_else(|| StepError::MissingState("indexed tool_id".to_string()))?;
    let tool = project
        .tool(tool_id)
        .ok_or_else(|| StepError::MissingState("indexed tool".to_string()))?;
    let cancel = AtomicBool::new(false);
    let tp1_baseline = generate_operation_toolpath_with_rest(&chip_cam::OperationGenRequest {
        doc: cad_doc,
        sketches: &project.sketches,
        setup: &resolved,
        op: &op1_no_rest,
        tool,
        clearing_tool: None,
        display_unit: project.display_units,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &project.avoid_regions,
        cancel: &cancel,
    })
    .map_err(|e| {
        StepError::Execution(format!("generate indexed baseline without carryover: {e}"))
    })?;

    verify_indexed_rotary_carryover_reduction(
        &tp0,
        &tp1_carryover,
        &tp1_baseline,
        st.angle_first_deg,
        st.angle_second_deg,
    )
}

// ── Scenario 8: Inverted Rotary Angular Span Error & Wrapped Chuck Intrusion Warning ─────────────

fn given_rotary_setup_with_inverted_span_and_chuck_wrap(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let shaft_len = world.rng.f64_step("s8_shaft_len_mm", 70.0, 90.0, 5.0);
    let stock_d = world.rng.f64_step("s8_stock_d_mm", 24.0, 32.0, 2.0);
    let chuck_len = world.rng.f64_step("s8_chuck_len_mm", 14.0, 20.0, 2.0);
    let start_ang = world.rng.f64_step("s8_inv_start_deg", 190.0, 300.0, 10.0);
    let end_ang = world.rng.f64_step("s8_inv_end_deg", 20.0, 160.0, 10.0);

    let stl_bytes = build_rotary_shaft_stl(shaft_len, 0.5 * stock_d - 2.0, 1.5, 16, 24);
    let cad_doc = load_mesh_cad_document(
        "bdd_rotary_val_shaft.stl",
        &stl_bytes,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load rotary validation STL: {e}")))?;

    let tool = ball_endmill("bdd_s8_ball", 1, 4.0)
        .flute_length(18.0)
        .build();

    let mut setup = Setup::new(
        "setup_1",
        "Setup 1 — Rotary Validation",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_d),
        length: ParamLength::from_mm(shaft_len),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.chuck_end_positive = false;
    setup.rotary.chuck_length = ParamLength::from_mm(chuck_len);
    setup.rotary.chuck_diameter = ParamLength::from_mm(stock_d + 16.0);

    let resolved = setup
        .resolve_immutable(&cad_doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve rotary validation setup: {e}")))?;
    let rot = resolved
        .rotary
        .ok_or_else(|| StepError::Execution("missing resolved rotary".to_string()))?;
    let guard_u = rotary_chuck_guard_u(&rot, 4.0);

    // Sketch contour extending deeply into the -X rotary chuck keep-out zone (`x_min < guard_u - 4.0`)
    let wrap_x_min = (guard_u - 6.0).max(rot.stock_u_min);
    let wrap_x_max = (guard_u + 14.0).min(rot.stock_u_max - 4.0);
    let mut sk = SketchLayer::new("sk_s8_wrap", "Wrapped Chuck Contour", &setup.id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_wrap_rect".to_string(),
        name: "Intruding Wrapped Rect".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_polyline(wrap_x_min, -6.0, wrap_x_max, 6.0)),
    });
    sk.rebuild_regions(None);

    // Op 0: Native rotary op with inverted angular span (`start_ang > end_ang`)
    let mut op_inv = Operation::new(
        "op_s8_inverted",
        "Inverted Angular Span Rotary",
        OperationKind::Rotary2Linear,
    );
    op_inv.tool_id = Some(tool.id.clone());
    if let StrategyParams::Rotary2Linear(p) = op_inv.strategy_mut() {
        p.axial_boundary.start_angle_deg = start_ang;
        p.axial_boundary.end_angle_deg = end_ang;
    }

    // Op 1: Wrapped 2D contour intruding into the rotary chuck keep-out zone
    let mut op_wrap = Operation::new(
        "op_s8_wrap_chuck",
        "Wrapped Contour In Chuck",
        OperationKind::Contour2D,
    );
    op_wrap.tool_id = Some(tool.id.clone());
    op_wrap.rotary = OperationRotaryMode::WrapCylinder {
        wrap_radius: ParamLength::from_mm(0.5 * stock_d),
        axial_offset: ParamLength::from_mm(0.0),
        angle_offset_deg: 0.0,
    };
    op_wrap.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_s8_wrap".to_string(),
        entity_id: "ent_wrap_rect".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op_wrap.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_wrap.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.0);

    setup.operations = vec![op_inv, op_wrap];

    let mut project = project_with_model(
        world,
        "Rotary Validation Errors & Warnings Project",
        "bdd_rotary_val_shaft.stl",
        &stl_bytes,
        setup,
    );
    project.ensure_tool_embedded(&tool);
    project.sketches.push(sk);

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_3d.rotary_validation = Some(RotaryValidationState {
        inverted_op_id: "op_s8_inverted".to_string(),
        wrap_chuck_op_id: "op_s8_wrap_chuck".to_string(),
        validation_report: None,
    });
    Ok(())
}

fn when_validate_rotary_ops(world: &mut BddWorld) -> Result<(), StepError> {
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
    let report = world
        .driver
        .validate_project(project, None, Some(cad_doc), model_ref, None)?;
    world.mark_driver_exercised();
    let st = world
        .cam_3d
        .rotary_validation
        .as_mut()
        .ok_or_else(|| StepError::MissingState("rotary_validation".to_string()))?;
    st.validation_report = Some(report);
    Ok(())
}

/// Verifies `report` contains an `Error` for an inverted rotary angular span.
/// Exposed publicly for negative unit testing.
pub fn verify_inverted_rotary_span_error(
    report: &ProjectValidationReport,
) -> Result<(), StepError> {
    let found = report.diagnostics.iter().any(|d| {
        d.severity == DiagnosticSeverity::Error
            && d.message.to_ascii_lowercase().contains("angular span")
    });
    if !found {
        return Err(StepError::Assertion(format!(
            "expected Error diagnostic for inverted rotary angular span; got: {:?}",
            report.diagnostics
        )));
    }
    Ok(())
}

/// Verifies `report` contains a `Warning` for wrapped 2D geometry intruding into the rotary chuck keep-out zone.
/// Exposed publicly for negative unit testing.
pub fn verify_wrapped_chuck_intrusion_warning(
    report: &ProjectValidationReport,
) -> Result<(), StepError> {
    let found = report.diagnostics.iter().any(|d| {
        let low = d.message.to_ascii_lowercase();
        d.severity == DiagnosticSeverity::Warning
            && low.contains("wrapped")
            && low.contains("chuck")
    });
    if !found {
        return Err(StepError::Assertion(format!(
            "expected Warning diagnostic for wrapped geometry intruding into rotary chuck; got: {:?}",
            report.diagnostics
        )));
    }
    Ok(())
}

fn then_validation_fails_for_inverted_rotary_span(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .rotary_validation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_validation".to_string()))?;
    let report = st
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_inverted_rotary_span_error(report)
}

fn then_validation_warns_wrapped_chuck_intrusion(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .rotary_validation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_validation".to_string()))?;
    let report = st
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_wrapped_chuck_intrusion_warning(report)
}
