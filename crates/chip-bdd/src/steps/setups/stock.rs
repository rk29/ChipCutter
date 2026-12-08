//! Stock modes, stock validation, and multi-setup carryover BDD steps (Domain 3, Scenarios 3–5).

use chip_cam::{
    FixedBoxXyAlign, FixedBoxZAlign, ResolvedStockGeometry, Setup, StockAxis, StockConfig,
    WorkOffsetSlot,
};
use chip_math::{DVec3, ParamLength};

use super::{
    helpers::verify_validation_report_has_error_matching,
    rotary::given_3d_part_inside_cylindrical_stock, state::StockExpectation,
    wcs::given_3d_part_in_raw_stock,
};
use crate::{
    builders::project::build_plate_project_and_doc_named,
    registry::{StepError, StepRegistry},
    steps::params::{FixedStockFault, InvalidCarryoverRef, PartStockConfig},
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── Stock modes & validation ───────────────────────────────────────────────────────────────
    reg.given_param(
        "a 3D part model in {stock:PartStockConfig} with generated dimensions",
        given_3d_part_model_in_stock,
    );
    reg.when(
        "I resolve the setup across relative box, fixed box, and cylindrical stock modes",
        when_resolve_setup_across_stock_modes,
    );
    reg.then(
        "each stock mode computes exact setup stock bounds matching the generated parameters",
        then_stock_modes_compute_exact_bounds,
    );
    reg.when_param(
        "I configure fixed stock {fault:FixedStockFault}",
        when_configure_fixed_stock_fault,
    );

    reg.given(
        "a multi-setup project with a 3D part model",
        given_multi_setup_project_with_3d_part,
    );
    reg.when_param(
        "I configure stock carryover to reference {rel:InvalidCarryoverRef} setup",
        when_configure_invalid_carryover_ref,
    );
}

fn given_3d_part_model_in_stock(
    world: &mut BddWorld,
    stock: PartStockConfig,
) -> Result<(), StepError> {
    match stock {
        PartStockConfig::Default => given_3d_part_model(world),
        PartStockConfig::RelativeBox => given_3d_part_in_raw_stock(world),
        PartStockConfig::Cylindrical => given_3d_part_inside_cylindrical_stock(world),
    }
}

fn when_configure_fixed_stock_fault(
    world: &mut BddWorld,
    fault: FixedStockFault,
) -> Result<(), StepError> {
    match fault {
        FixedStockFault::SmallerThanPart => when_configure_fixed_stock_smaller_than_part(world),
        FixedStockFault::NonPositiveDimension => when_configure_fixed_stock_non_positive(world),
    }
}

fn when_configure_invalid_carryover_ref(
    world: &mut BddWorld,
    rel: InvalidCarryoverRef,
) -> Result<(), StepError> {
    match rel {
        InvalidCarryoverRef::Later => when_configure_carryover_later_setup(world),
        InvalidCarryoverRef::Same => when_configure_carryover_self_reference(world),
    }
}

// ── Stock Modes & Validation ─────────────────────────────────────────────────────────────────────

pub(super) fn given_3d_part_model(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("stock_part_x_mm", 36.0, 74.0, 2.0);
    let ly = world.rng.f64_step("stock_part_y_mm", 28.0, 58.0, 2.0);
    let lz = world.rng.f64_step("stock_part_z_mm", 10.0, 20.0, 1.0);
    let (project, doc, step_bytes) = build_plate_project_and_doc_named(
        "Stock Modes Validation Project",
        "bdd_stock_part.step",
        lx,
        ly,
        lz,
    )?;
    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("bdd_stock_part.step", step_bytes);
    world.setups_state.part_size_xyz_mm = [lx, ly, lz];
    Ok(())
}

fn when_resolve_setup_across_stock_modes(world: &mut BddWorld) -> Result<(), StepError> {
    let [lx, ly, lz] = world.setups_state.part_size_xyz_mm;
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

    world.setups_state.stock_mode_checks.clear();
    for (label, cfg, exp) in modes {
        let mut proj_copy = project.clone();
        proj_copy.setups[0].stock = cfg;
        let resolved = world.driver.resolve_setup(&proj_copy, 0, doc, model_ref)?;
        world
            .setups_state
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
    if world.setups_state.stock_mode_checks.len() < 4 {
        return Err(StepError::Assertion(format!(
            "expected all 4 stock modes to be checked, got {}",
            world.setups_state.stock_mode_checks.len()
        )));
    }
    for (label, stock, exp) in &world.setups_state.stock_mode_checks {
        verify_resolved_stock_matches_expectation(label, stock, exp)?;
    }
    Ok(())
}

fn when_configure_fixed_stock_smaller_than_part(world: &mut BddWorld) -> Result<(), StepError> {
    let [lx, ly, lz] = world.setups_state.part_size_xyz_mm;
    let shrink_axis = world.rng.usize_range("undersized_axis_idx", 0, 2);
    let shrink_mm = world.rng.f64_step("undersized_shrink_mm", 2.0, 8.0, 1.0);

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let (wx, dy, hz) = match shrink_axis {
        0 => ((lx - shrink_mm).max(1.0), ly + 6.0, lz + 4.0),
        1 => (lx + 6.0, (ly - shrink_mm).max(1.0), lz + 4.0),
        _ => (lx + 6.0, ly + 6.0, (lz - shrink_mm).max(1.0)),
    };
    project.setups[0].stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(wx),
        depth_y: ParamLength::from_mm(dy),
        height_z: ParamLength::from_mm(hz),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    world.cam_2d.expected_validation_error =
        Some(then_validation_fails_with_undersized_stock_error);
    Ok(())
}

fn then_validation_fails_with_undersized_stock_error(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_validation_report_has_error_matching(
        report,
        &["smaller than model", "stock"],
        "undersized fixed stock",
    )
}

fn when_configure_fixed_stock_non_positive(world: &mut BddWorld) -> Result<(), StepError> {
    let [lx, ly, lz] = world.setups_state.part_size_xyz_mm;
    let bad_axis = world.rng.usize_range("non_positive_axis_idx", 0, 2);
    let non_pos_val = -world.rng.f64_step("non_positive_stock_mm", 0.0, 6.0, 1.0);

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    project.setups[0].stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(if bad_axis == 0 { non_pos_val } else { lx + 6.0 }),
        depth_y: ParamLength::from_mm(if bad_axis == 1 { non_pos_val } else { ly + 6.0 }),
        height_z: ParamLength::from_mm(if bad_axis == 2 { non_pos_val } else { lz + 4.0 }),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    world.cam_2d.expected_validation_error =
        Some(then_validation_fails_with_non_positive_stock_error);
    Ok(())
}

fn then_validation_fails_with_non_positive_stock_error(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_validation_report_has_error_matching(
        report,
        &["must be finite and > 0", "stock dimension"],
        "non-positive fixed stock",
    )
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

fn when_configure_carryover_self_reference(world: &mut BddWorld) -> Result<(), StepError> {
    world.cam_2d.expected_validation_error =
        Some(then_validation_fails_with_carryover_self_ref_error);
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let s1_id = project.setups[0].id.clone();
    project.setups[0].carryover_from_setup_id = Some(s1_id);
    Ok(())
}

fn then_validation_fails_with_carryover_self_ref_error(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_validation_report_has_error_matching(
        report,
        &["same setup", "self-reference", "carryover"],
        "carryover self-reference",
    )
}

fn when_configure_carryover_later_setup(world: &mut BddWorld) -> Result<(), StepError> {
    world.cam_2d.expected_validation_error =
        Some(then_validation_fails_with_carryover_later_ref_error);
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let s2_id = project.setups[1].id.clone();
    project.setups[0].carryover_from_setup_id = Some(s2_id);
    Ok(())
}

fn then_validation_fails_with_carryover_later_ref_error(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_validation_report_has_error_matching(
        report,
        &["must precede", "carryover"],
        "carryover later-setup reference",
    )
}
