//! 4th-axis rotary setup configuration BDD steps (Domain 3, Scenarios 12 & 13).

#[cfg(test)]
use chip_cam::ResolvedRotaryConfig;
use chip_cam::{
    BoxAnchor27, Operation, OperationKind, RotaryAxisKind, RotaryConfig, RotaryDirection,
    RotaryDriveMode, StockConfig, WcsOriginMode,
};
use chip_math::{DVec3, ParamLength};
use chip_project::{ProjectCommand, ProjectSession};

use super::{helpers::verify_validation_report_has_error_matching, state::RotaryExpectation};
use crate::{
    builders::{project::build_plate_project_and_doc_named, tools::find_ball_endmill_id},
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── 4th-axis rotary setup configuration ────────────────────────────────────────────────────
    reg.when(
        "I enable a 4th-axis rotary setup with generated axis and chuck parameters",
        when_enable_rotary_setup,
    );
    reg.then(
        "the resolved setup establishes the expected rotary centerline, clearance radius outside the stock, and chuck keep-out zone",
        then_rotary_setup_establishes_centerline_clearance_and_chuck,
    );

    reg.when(
        "I assign a 4th-axis rotary operation to the 3-axis setup",
        when_assign_rotary_op_to_3axis_setup,
    );
}

// ── 4th-Axis Rotary Setup Configuration ──────────────────────────────────────────────────────────

pub(super) fn given_3d_part_inside_cylindrical_stock(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let lx = world.rng.f64_step("rot_part_x_mm", 36.0, 64.0, 2.0);
    let ly = world.rng.f64_step("rot_part_y_mm", 16.0, 26.0, 2.0);
    let lz = world.rng.f64_step("rot_part_z_mm", 16.0, 26.0, 2.0);
    let (mut project, doc, step_bytes) = build_plate_project_and_doc_named(
        "4th-Axis Rotary Setup Project",
        "bdd_rotary_part.step",
        lx,
        ly,
        lz,
    )?;
    project.setups[0].wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    world.install_project(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("bdd_rotary_part.step", step_bytes);
    world.setups_state.part_size_xyz_mm = [lx, ly, lz];
    Ok(())
}

fn when_enable_rotary_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let [lx, ly, lz] = world.setups_state.part_size_xyz_mm;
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

    let project = world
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

    let stock = StockConfig::FixedCylinder {
        axis: axis.to_stock_axis(),
        diameter: ParamLength::from_mm(stock_dia),
        length: ParamLength::from_mm(stock_len),
        axial_top_offset: ParamLength::from_mm(4.0),
    };
    let rotary = RotaryConfig {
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
    let mut session = ProjectSession::new(project);
    session
        .execute(ProjectCommand::ConfigureSetupStock {
            setup_idx: 0,
            stock: Some(stock),
            stock_transform: None,
        })
        .map_err(|e| StepError::Execution(format!("ConfigureSetupStock failed: {e}")))?;
    session
        .execute(ProjectCommand::ConfigureSetupRotary {
            setup_idx: 0,
            rotary,
        })
        .map_err(|e| StepError::Execution(format!("ConfigureSetupRotary failed: {e}")))?;
    let project = session.into_document();

    let resolved = world.driver.resolve_setup(&project, 0, doc, model_ref)?;
    world.mark_driver_exercised();
    world.install_project(project);

    let expected_center = match axis {
        RotaryAxisKind::XAxis => DVec3::new(0.0, off_a, off_b),
        RotaryAxisKind::YAxis => DVec3::new(off_a, 0.0, off_b),
        RotaryAxisKind::ZAxis => DVec3::new(off_a, off_b, 0.0),
    };

    world.setups_state.resolved_setup = Some(resolved);
    world.setups_state.rotary_expected = Some(RotaryExpectation {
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
#[cfg(test)]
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
    let exp = world
        .setups_state
        .rotary_expected
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_expected".to_string()))?
        .clone();
    let insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, 0))?
        .map_err(|e| StepError::Assertion(format!("rotary query_setup_inspection failed: {e}")))?;
    let rot = insp
        .rotary
        .as_ref()
        .ok_or_else(|| StepError::Assertion("SetupInspectionReport.rotary is None".to_string()))?;
    if rot.axis != exp.axis {
        return Err(StepError::Assertion(format!(
            "rotary axis mismatch: got {:?}, expected {:?}",
            rot.axis, exp.axis
        )));
    }
    let center = chip_math::DVec3::from_array(rot.center_wcs);
    if (center - exp.expected_center_wcs).length() > 1e-4 {
        return Err(StepError::Assertion(format!(
            "rotary centerline {center:?} != expected {:?}",
            exp.expected_center_wcs
        )));
    }
    let expected_clr = rot.stock_outer_radius_mm + exp.clearance_radial_offset_mm;
    if (rot.clearance_radius_mm - expected_clr).abs() > 1e-3
        || rot.clearance_radius_mm <= rot.stock_outer_radius_mm
    {
        return Err(StepError::Assertion(format!(
            "rotary clearance_radius_mm ({:.4}) != stock_outer_radius ({:.4}) + offset ({:.4})",
            rot.clearance_radius_mm, rot.stock_outer_radius_mm, exp.clearance_radial_offset_mm
        )));
    }
    if exp.chuck_end_positive {
        if rot.chuck_guard_u_mm > rot.stock_u_max + 1e-3 {
            return Err(StepError::Assertion(format!(
                "positive-end chuck guard ({:.4}) exceeds stock_u_max ({:.4})",
                rot.chuck_guard_u_mm, rot.stock_u_max
            )));
        }
    } else if rot.chuck_guard_u_mm < rot.stock_u_min - 1e-3 {
        return Err(StepError::Assertion(format!(
            "negative-end chuck guard ({:.4}) below stock_u_min ({:.4})",
            rot.chuck_guard_u_mm, rot.stock_u_min
        )));
    }
    Ok(())
}

fn when_assign_rotary_op_to_3axis_setup(world: &mut BddWorld) -> Result<(), StepError> {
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
    project.setups[0].rotary.mode = RotaryDriveMode::Disabled3Axis;

    let tool_id = find_ball_endmill_id(project)?;
    let mut op = Operation::new("op_rot_bad", "Rotary Op On 3-Axis Setup", op_kind);
    op.tool_id = Some(tool_id);
    project.setups[0].operations.push(op);
    world.cam_2d.expected_validation_error =
        Some(then_validation_fails_with_rotary_requirement_error);
    Ok(())
}

pub(super) fn then_validation_fails_with_rotary_requirement_error(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_validation_report_has_error_matching(
        report,
        &["4th-axis rotary", "rotary"],
        "4th-axis rotary op on 3-axis setup",
    )
}
