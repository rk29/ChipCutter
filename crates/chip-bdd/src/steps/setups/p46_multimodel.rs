//! Phase 46 (`p46-m5`) BDD steps for `behavior/setups/multi_model_arrangement_and_pose_parity.feature`.
//!
//! Routes 100% through `world.driver.p46_execute(...)` (parity across `InProcess`, `CLI`, `GUI`, `MCP`).

use chip_cam::{Setup, SetupModelTransform, SetupPartPlacement, WorkOffsetSlot};
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};

use crate::{
    builders::{geometry::build_parametric_plate_step, tools::flat_endmill},
    driver::p46_types::{
        P46AlignMode, P46AlignReport, P46AlignReq, P46ArrangeMode, P46ArrangeReport, P46ArrangeReq,
        P46CoreOutcome, P46CoreRequest, P46PartBounds, P46PoseReport, P46PoseReq, P46ZGroundMode,
    },
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

const TOL_MM: f64 = 0.08;

pub fn register(reg: &mut StepRegistry) {
    // Scenario 1 (note: `a multi-model project with multiple part models placed independently in one 3-axis setup`
    // is already registered in `multi_model.rs`)
    reg.when(
        "I arrange the setup parts in a linear row with generated spacing and stock-bottom grounding",
        when_arrange_linear_row,
    );
    reg.when(
        "I arrange the setup parts in a wrapped two-dimensional grid with generated spacing and stock-bottom grounding",
        when_arrange_wrapped_grid,
    );
    reg.then(
        "every arranged part model is non-overlapping with the configured spacing and grounded to the stock bottom",
        then_verify_arranged_parts,
    );
    reg.when(
        "I arrange the setup parts in a linear Y column with generated spacing and stock-bottom grounding",
        when_arrange_linear_y_column,
    );
    reg.then(
        "every arranged part model is stacked along Y with the configured spacing, centered in X, and grounded to the stock bottom",
        then_verify_linear_y_arranged_parts,
    );

    // Scenario 2
    reg.given(
        "a multi-model project with multiple part models at distinct positions in one 3-axis setup",
        given_three_parts_at_distinct_positions,
    );
    reg.when(
        "I align a subset of setup parts to shared bottom, top, and center reference planes",
        when_align_subset_bottom_top_center,
    );
    reg.then(
        "the aligned parts share the target bottom, top, and center planes while non-selected parts remain undisturbed",
        then_verify_aligned_parts,
    );

    // Scenario 3
    reg.given(
        "a multi-model project with an imported 3D model placed in a 3-axis setup",
        given_one_model_across_two_setups,
    );
    reg.when(
        "I apply axis-angle rotation, flat-face orientation, and Z-leveling to the setup part",
        when_apply_pose_rot_flat_z0,
    );
    reg.then(
        "the setup part pose updates consistently across the project without altering unrelated setups",
        then_verify_pose_update,
    );

    // Scenario 4
    reg.when(
        "I attempt to arrange setup parts with invalid spacing or an unknown part identifier",
        when_attempt_invalid_arrange,
    );
    reg.then(
        "the invalid arrangement or unknown part request is rejected with a clear error without modifying existing placements",
        then_verify_invalid_arrange_rejected,
    );
}

fn build_box_step_bytes(name: &str, dims: [f64; 3]) -> Result<Vec<u8>, StepError> {
    build_parametric_plate_step(name, dims, 0.0, &[], &[], false).map(String::into_bytes)
}

fn when_arrange_linear_row(world: &mut BddWorld) -> Result<(), StepError> {
    let gap_mm = world.rng.f64_step("p46_arrange_gap", 4.0, 12.0, 1.0);
    world.p46.arrange_gap_mm = gap_mm;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let out = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::ArrangeParts(P46ArrangeReq {
            setup_id: "setup_1".to_string(),
            mode: P46ArrangeMode::LinearX,
            gap_mm,
            ground_z: P46ZGroundMode::StockBottom,
            part_selectors: Vec::new(),
        }),
    )?;
    world.mark_driver_exercised();
    let P46CoreOutcome::Arrange(rep) = out else {
        return Err(StepError::Execution("expected Arrange outcome".into()));
    };
    world.p46.linear_report = Some(rep);
    Ok(())
}

fn when_arrange_wrapped_grid(world: &mut BddWorld) -> Result<(), StepError> {
    let gap_mm = world.p46.arrange_gap_mm.max(4.0);
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    // Choose row width slightly larger than first part's width so the second part wraps to row 2.
    let first_width = world
        .p46
        .linear_report
        .as_ref()
        .and_then(|r| r.parts.first())
        .map_or(30.0, |p| p.max_mm[0] - p.min_mm[0]);
    let max_row_width_mm = first_width + 2.0;

    let out = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::ArrangeParts(P46ArrangeReq {
            setup_id: "setup_1".to_string(),
            mode: P46ArrangeMode::GridXY { max_row_width_mm },
            gap_mm,
            ground_z: P46ZGroundMode::StockBottom,
            part_selectors: Vec::new(),
        }),
    )?;
    world.mark_driver_exercised();
    let P46CoreOutcome::Arrange(rep) = out else {
        return Err(StepError::Execution("expected Arrange outcome".into()));
    };
    world.p46.grid_report = Some(rep);
    Ok(())
}

pub(crate) fn verify_arranged_parts(
    linear: &P46ArrangeReport,
    grid: &P46ArrangeReport,
    gap_mm: f64,
) -> Result<(), StepError> {
    if linear.parts.len() < 2 || grid.parts.len() < 2 {
        return Err(StepError::Assertion(
            "expected at least 2 arranged parts".into(),
        ));
    }
    // Check linear spacing and stock-bottom grounding.
    for i in 1..linear.parts.len() {
        let prev = &linear.parts[i - 1];
        let curr = &linear.parts[i];
        let actual_gap = curr.min_mm[0] - prev.max_mm[0];
        if (actual_gap - gap_mm).abs() > TOL_MM {
            return Err(StepError::Assertion(format!(
                "linear gap {actual_gap:.3} mm != expected {gap_mm:.3} mm"
            )));
        }
    }
    for p in &linear.parts {
        if (p.min_mm[2] - linear.stock_bottom_z).abs() > TOL_MM {
            return Err(StepError::Assertion(format!(
                "linear part '{}' min_z={:.3} != stock_bottom_z={:.3}",
                p.part_key, p.min_mm[2], linear.stock_bottom_z
            )));
        }
    }
    // Check wrapped 2D grid row count, non-overlap, exact inter-column/inter-row gap_mm,
    // and stock-bottom grounding.
    if grid.row_count < 2 {
        return Err(StepError::Assertion(format!(
            "expected wrapped 2D grid row_count >= 2, got {}",
            grid.row_count
        )));
    }
    for i in 0..grid.parts.len() {
        let a = &grid.parts[i];
        if (a.min_mm[2] - grid.stock_bottom_z).abs() > TOL_MM {
            return Err(StepError::Assertion(format!(
                "grid part '{}' min_z={:.3} != stock_bottom_z={:.3}",
                a.part_key, a.min_mm[2], grid.stock_bottom_z
            )));
        }
        for b in grid.parts.iter().skip(i + 1) {
            let overlap_x =
                a.min_mm[0] < b.max_mm[0] - TOL_MM && a.max_mm[0] > b.min_mm[0] + TOL_MM;
            let overlap_y =
                a.min_mm[1] < b.max_mm[1] - TOL_MM && a.max_mm[1] > b.min_mm[1] + TOL_MM;
            if overlap_x && overlap_y {
                return Err(StepError::Assertion(format!(
                    "grid parts '{}' and '{}' overlap in XY",
                    a.part_key, b.part_key
                )));
            }
        }
    }
    // Group grid parts into Y rows by shared `min_mm[1]` and verify exact inter-row & inter-column
    // spacing equals `gap_mm`.
    let mut rows: Vec<Vec<&P46PartBounds>> = Vec::new();
    for p in &grid.parts {
        if let Some(row) = rows
            .iter_mut()
            .find(|r| (r[0].min_mm[1] - p.min_mm[1]).abs() <= TOL_MM)
        {
            row.push(p);
        } else {
            rows.push(vec![p]);
        }
    }
    rows.sort_by(|a, b| a[0].min_mm[1].total_cmp(&b[0].min_mm[1]));
    if rows.len() < 2 || rows.len() != grid.row_count {
        return Err(StepError::Assertion(format!(
            "grid Y-row grouping mismatch: found {} rows, report says {}",
            rows.len(),
            grid.row_count
        )));
    }
    for row in &mut rows {
        row.sort_by(|a, b| a.min_mm[0].total_cmp(&b.min_mm[0]));
        for pair in row.windows(2) {
            let col_gap = pair[1].min_mm[0] - pair[0].max_mm[0];
            if (col_gap - gap_mm).abs() > TOL_MM {
                return Err(StepError::Assertion(format!(
                    "grid inter-column gap {col_gap:.3} mm != expected {gap_mm:.3} mm"
                )));
            }
        }
    }
    for pair in rows.windows(2) {
        let prev_max_y = pair[0]
            .iter()
            .map(|p| p.max_mm[1])
            .fold(f64::NEG_INFINITY, f64::max);
        let curr_min_y = pair[1]
            .iter()
            .map(|p| p.min_mm[1])
            .fold(f64::INFINITY, f64::min);
        let row_gap = curr_min_y - prev_max_y;
        if (row_gap - gap_mm).abs() > TOL_MM {
            return Err(StepError::Assertion(format!(
                "grid inter-row gap {row_gap:.3} mm != expected {gap_mm:.3} mm"
            )));
        }
    }
    Ok(())
}

fn then_verify_arranged_parts(world: &mut BddWorld) -> Result<(), StepError> {
    let linear = world
        .p46
        .linear_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("linear arrange report".into()))?;
    let grid = world
        .p46
        .grid_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("grid arrange report".into()))?;
    verify_arranged_parts(linear, grid, world.p46.arrange_gap_mm)
}

fn when_arrange_linear_y_column(world: &mut BddWorld) -> Result<(), StepError> {
    let gap_mm = world.rng.f64_step("p46_arrange_y_gap", 4.0, 12.0, 1.0);
    world.p46.arrange_gap_mm = gap_mm;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let out = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::ArrangeParts(P46ArrangeReq {
            setup_id: "setup_1".to_string(),
            mode: P46ArrangeMode::LinearY,
            gap_mm,
            ground_z: P46ZGroundMode::StockBottom,
            part_selectors: Vec::new(),
        }),
    )?;
    world.mark_driver_exercised();
    let P46CoreOutcome::Arrange(rep) = out else {
        return Err(StepError::Execution("expected Arrange outcome".into()));
    };
    world.p46.linear_y_report = Some(rep);
    Ok(())
}

pub(crate) fn verify_linear_y_arranged_parts(
    linear_y: &P46ArrangeReport,
    gap_mm: f64,
) -> Result<(), StepError> {
    if linear_y.parts.len() < 2 {
        return Err(StepError::Assertion(
            "expected at least 2 arranged parts".into(),
        ));
    }
    for i in 1..linear_y.parts.len() {
        let prev = &linear_y.parts[i - 1];
        let curr = &linear_y.parts[i];
        let actual_gap = curr.min_mm[1] - prev.max_mm[1];
        if (actual_gap - gap_mm).abs() > TOL_MM {
            return Err(StepError::Assertion(format!(
                "linear-y gap {actual_gap:.3} mm != expected {gap_mm:.3} mm"
            )));
        }
    }
    for p in &linear_y.parts {
        let cx = 0.5 * (p.min_mm[0] + p.max_mm[0]);
        if cx.abs() > TOL_MM {
            return Err(StepError::Assertion(format!(
                "linear-y part '{}' X center={cx:.3} != 0.0",
                p.part_key
            )));
        }
        if (p.min_mm[2] - linear_y.stock_bottom_z).abs() > TOL_MM {
            return Err(StepError::Assertion(format!(
                "linear-y part '{}' min_z={:.3} != stock_bottom_z={:.3}",
                p.part_key, p.min_mm[2], linear_y.stock_bottom_z
            )));
        }
    }
    Ok(())
}

fn then_verify_linear_y_arranged_parts(world: &mut BddWorld) -> Result<(), StepError> {
    let linear_y = world
        .p46
        .linear_y_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("linear_y arrange report".into()))?;
    verify_linear_y_arranged_parts(linear_y, world.p46.arrange_gap_mm)
}

fn given_three_parts_at_distinct_positions(world: &mut BddWorld) -> Result<(), StepError> {
    let bytes_a = build_box_step_bytes("PartA", [24.0, 20.0, 12.0])?;
    let bytes_b = build_box_step_bytes("PartB", [30.0, 24.0, 18.0])?;
    let bytes_c = build_box_step_bytes("PartC", [20.0, 18.0, 10.0])?;
    let _ = world.driver.import_step("part_a.step", &bytes_a)?;
    world.mark_driver_exercised();

    let mut project = ProjectDocument::new("Multi-Part Align");
    project.setups.clear();
    project.models.push(ModelEntry::new(
        "part_a",
        "part_a.step",
        compute_sha256_hex(&bytes_a),
    ));
    project.models.push(ModelEntry::new(
        "part_b",
        "part_b.step",
        compute_sha256_hex(&bytes_b),
    ));
    project.models.push(ModelEntry::new(
        "part_c",
        "part_c.step",
        compute_sha256_hex(&bytes_c),
    ));
    let tool = flat_endmill("em_6mm", 1, 6.0).build();
    project.ensure_tool_embedded(&tool);

    let z_a = world.rng.f64_step("p46_align_za", 2.0, 8.0, 1.0);
    let z_b = world.rng.f64_step("p46_align_zb", 10.0, 18.0, 1.0);
    let mut setup = Setup::new("setup_1", "Align Setup", WorkOffsetSlot::G54);
    setup.part_placements = vec![
        SetupPartPlacement {
            model_id: "part_a".into(),
            body_index: None,
            body_name_hint: None,
            included: true,
            transform: SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [0.0, 0.0, z_a]),
            ..SetupPartPlacement::default()
        },
        SetupPartPlacement {
            model_id: "part_b".into(),
            body_index: None,
            body_name_hint: None,
            included: true,
            transform: SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [45.0, 22.0, z_b]),
            ..SetupPartPlacement::default()
        },
        SetupPartPlacement {
            model_id: "part_c".into(),
            body_index: None,
            body_name_hint: None,
            included: true,
            transform: SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [110.0, 55.0, 7.5]),
            ..SetupPartPlacement::default()
        },
    ];
    project.setups.push(setup);

    world.model_files.clear();
    world.model_files.insert("part_a.step".into(), bytes_a);
    world.model_files.insert("part_b.step".into(), bytes_b);
    world.model_files.insert("part_c.step".into(), bytes_c);
    world.project = Some(project);
    Ok(())
}

fn when_align_subset_bottom_top_center(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let pre = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::InspectSetupParts {
            setup_id: "setup_1".into(),
        },
    )?;
    if let P46CoreOutcome::SetupParts(parts) = pre {
        world.p46.align_pre_parts = parts;
    }

    // Align using `"part_b"` (the SECOND part in `subset`, not element 0) so every driver must
    // genuinely honor `reference_part` rather than silently falling back to `subset[0]`.
    let subset = vec!["part_a".to_string(), "part_b".to_string()];
    let out_bot = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::AlignParts(P46AlignReq {
            setup_id: "setup_1".into(),
            mode: P46AlignMode::Bottoms,
            reference: Some("part_b".into()),
            part_selectors: subset.clone(),
        }),
    )?;
    let P46CoreOutcome::Align(rep_bot) = out_bot else {
        return Err(StepError::Execution("expected Align outcome".into()));
    };
    world.p46.align_bottom_report = Some(rep_bot);

    let out_top = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::AlignParts(P46AlignReq {
            setup_id: "setup_1".into(),
            mode: P46AlignMode::Tops,
            reference: Some("part_b".into()),
            part_selectors: subset.clone(),
        }),
    )?;
    let P46CoreOutcome::Align(rep_top) = out_top else {
        return Err(StepError::Execution("expected Align outcome".into()));
    };
    world.p46.align_top_report = Some(rep_top);

    let out_cx = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::AlignParts(P46AlignReq {
            setup_id: "setup_1".into(),
            mode: P46AlignMode::CenterX,
            reference: Some("part_b".into()),
            part_selectors: subset,
        }),
    )?;
    world.mark_driver_exercised();
    let P46CoreOutcome::Align(rep_cx) = out_cx else {
        return Err(StepError::Execution("expected Align outcome".into()));
    };
    world.p46.align_center_report = Some(rep_cx);
    Ok(())
}

fn find_part<'a>(parts: &'a [P46PartBounds], id: &str) -> Result<&'a P46PartBounds, StepError> {
    parts
        .iter()
        .find(|p| p.model_id == id)
        .ok_or_else(|| StepError::MissingState(format!("part '{id}'")))
}

pub(crate) fn verify_aligned_parts(
    pre: &[P46PartBounds],
    bot: &P46AlignReport,
    top: &P46AlignReport,
    center: &P46AlignReport,
) -> Result<(), StepError> {
    let pre_b = find_part(pre, "part_b")?;
    let pre_b_cx = (pre_b.min_mm[0] + pre_b.max_mm[0]) * 0.5;

    let ba = find_part(&bot.parts, "part_a")?;
    let bb = find_part(&bot.parts, "part_b")?;
    if (ba.min_mm[2] - pre_b.min_mm[2]).abs() > TOL_MM
        || (bb.min_mm[2] - pre_b.min_mm[2]).abs() > TOL_MM
    {
        return Err(StepError::Assertion(format!(
            "bottoms not aligned to reference part_b ({:.3}): a={:.3}, b={:.3}",
            pre_b.min_mm[2], ba.min_mm[2], bb.min_mm[2]
        )));
    }
    let ta = find_part(&top.parts, "part_a")?;
    let tb = find_part(&top.parts, "part_b")?;
    if (ta.max_mm[2] - pre_b.max_mm[2]).abs() > TOL_MM
        || (tb.max_mm[2] - pre_b.max_mm[2]).abs() > TOL_MM
    {
        return Err(StepError::Assertion(format!(
            "tops not aligned to reference part_b ({:.3}): a={:.3}, b={:.3}",
            pre_b.max_mm[2], ta.max_mm[2], tb.max_mm[2]
        )));
    }
    let ca = find_part(&center.parts, "part_a")?;
    let cb = find_part(&center.parts, "part_b")?;
    let cxa = (ca.min_mm[0] + ca.max_mm[0]) * 0.5;
    let cxb = (cb.min_mm[0] + cb.max_mm[0]) * 0.5;
    if (cxa - pre_b_cx).abs() > TOL_MM || (cxb - pre_b_cx).abs() > TOL_MM {
        return Err(StepError::Assertion(format!(
            "center_x not aligned to reference part_b ({pre_b_cx:.3}): a={cxa:.3}, b={cxb:.3}"
        )));
    }
    let pre_c = find_part(pre, "part_c")?;
    let post_c = find_part(&center.parts, "part_c")?;
    for k in 0..3 {
        if (pre_c.translate_mm[k] - post_c.translate_mm[k]).abs() > 1e-6 {
            return Err(StepError::Assertion(format!(
                "non-selected part_c moved on axis {k}: {:?} -> {:?}",
                pre_c.translate_mm, post_c.translate_mm
            )));
        }
    }
    Ok(())
}

fn then_verify_aligned_parts(world: &mut BddWorld) -> Result<(), StepError> {
    let bot = world
        .p46
        .align_bottom_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("bottom align report".into()))?;
    let top = world
        .p46
        .align_top_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("top align report".into()))?;
    let center = world
        .p46
        .align_center_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("center align report".into()))?;
    verify_aligned_parts(&world.p46.align_pre_parts, bot, top, center)
}

fn given_one_model_across_two_setups(world: &mut BddWorld) -> Result<(), StepError> {
    let bytes_a = build_box_step_bytes("PartA", [30.0, 20.0, 12.0])?;
    let _ = world.driver.import_step("part_a.step", &bytes_a)?;
    world.mark_driver_exercised();

    let mut project = ProjectDocument::new("Pose Parity Project");
    project.setups.clear();
    project.models.push(ModelEntry::new(
        "part_a",
        "part_a.step",
        compute_sha256_hex(&bytes_a),
    ));
    let mut setup1 = Setup::new("setup_1", "Top Setup", WorkOffsetSlot::G54);
    setup1.part_placements.push(SetupPartPlacement {
        model_id: "part_a".into(),
        body_index: None,
        body_name_hint: None,
        included: true,
        transform: SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [0.0, 0.0, 5.0]),
        ..SetupPartPlacement::default()
    });
    let mut setup2 = Setup::new("setup_2", "Flip Setup", WorkOffsetSlot::G55);
    setup2.model_transform =
        SetupModelTransform::with_euler_deg([180.0, 0.0, 0.0], [0.0, 0.0, 12.0]);
    world.p46.setup2_initial_poses = vec![(
        setup2.model_transform.translate_mm,
        setup2.model_transform.rotate_deg,
    )];
    project.setups.push(setup1);
    project.setups.push(setup2);

    world.model_files.clear();
    world.model_files.insert("part_a.step".into(), bytes_a);
    world.project = Some(project);
    Ok(())
}

fn when_apply_pose_rot_flat_z0(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let pre = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::InspectSetupParts {
            setup_id: "setup_1".into(),
        },
    )?;
    if let P46CoreOutcome::SetupParts(parts) = pre {
        world.p46.pose_pre_bounds = parts.into_iter().find(|p| p.model_id == "part_a");
    }

    let angle = world.rng.f64_step("p46_pose_angle", 15.0, 75.0, 15.0);
    world.p46.pose_rot_angle_deg = angle;
    let out = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::SetPartPose(P46PoseReq {
            setup_id: "setup_1".into(),
            part_selector: "part_a".into(),
            rot_axis: Some([0.0, 0.0, 1.0]),
            rot_angle_deg: Some(angle),
            lay_flat_face: Some(0),
            drop_z0: true,
        }),
    )?;
    world.mark_driver_exercised();
    let P46CoreOutcome::Pose(rep) = out else {
        return Err(StepError::Execution("expected Pose outcome".into()));
    };
    world.p46.pose_report = Some(rep);
    Ok(())
}

pub(crate) fn verify_pose_update(
    rep: &P46PoseReport,
    initial_other_setups: &[([f64; 3], [f64; 3])],
    expected_rot_angle_deg: f64,
    pre_bounds: Option<&P46PartBounds>,
) -> Result<(), StepError> {
    if rep.part.min_mm[2].abs() > TOL_MM {
        return Err(StepError::Assertion(format!(
            "expected drop_z0 to ground min_z to 0.0, got {:.3}",
            rep.part.min_mm[2]
        )));
    }
    let rot_mag = (rep.part.rotate_deg[0].powi(2)
        + rep.part.rotate_deg[1].powi(2)
        + rep.part.rotate_deg[2].powi(2))
    .sqrt();
    if rot_mag < expected_rot_angle_deg - 1.0 {
        return Err(StepError::Assertion(format!(
            "pose rotate_deg {:?} does not reflect requested rotation ({expected_rot_angle_deg:.1} deg)",
            rep.part.rotate_deg
        )));
    }
    let ext_x = rep.part.max_mm[0] - rep.part.min_mm[0];
    let ext_y = rep.part.max_mm[1] - rep.part.min_mm[1];
    let ext_z = rep.part.max_mm[2] - rep.part.min_mm[2];
    if let Some(pre) = pre_bounds {
        let mut dims = [
            pre.max_mm[0] - pre.min_mm[0],
            pre.max_mm[1] - pre.min_mm[1],
            pre.max_mm[2] - pre.min_mm[2],
        ];
        // Identify which box dimension became the vertical Z thickness after lay_flat_face.
        let z_match_idx = dims
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| (*a - ext_z).abs().total_cmp(&(*b - ext_z).abs()))
            .map_or(2, |(i, _)| i);
        if (dims[z_match_idx] - ext_z).abs() > TOL_MM * 2.0 {
            return Err(StepError::Assertion(format!(
                "laid-flat Z extent {ext_z:.3} does not match any box dimension {dims:?}"
            )));
        }
        dims.swap(z_match_idx, 2);
        let (l1, l2) = (dims[0], dims[1]);
        let (s, c) = expected_rot_angle_deg.to_radians().sin_cos();
        let exp_a = l1 * c.abs() + l2 * s.abs();
        let exp_b = l1 * s.abs() + l2 * c.abs();
        let match_direct =
            (ext_x - exp_a).abs() <= TOL_MM * 3.0 && (ext_y - exp_b).abs() <= TOL_MM * 3.0;
        let match_swapped =
            (ext_x - exp_b).abs() <= TOL_MM * 3.0 && (ext_y - exp_a).abs() <= TOL_MM * 3.0;
        if !match_direct && !match_swapped {
            return Err(StepError::Assertion(format!(
                "posed XY extents ({ext_x:.2}x{ext_y:.2}) do not reflect lay_flat_face + {expected_rot_angle_deg:.1} deg rotation (expected {exp_a:.2}x{exp_b:.2})"
            )));
        }
    }
    if rep.other_setup_poses != initial_other_setups {
        return Err(StepError::Assertion(
            "unrelated setup pose was altered".into(),
        ));
    }
    Ok(())
}

fn then_verify_pose_update(world: &mut BddWorld) -> Result<(), StepError> {
    let rep = world
        .p46
        .pose_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("pose report".into()))?;
    verify_pose_update(
        rep,
        &world.p46.setup2_initial_poses,
        world.p46.pose_rot_angle_deg,
        world.p46.pose_pre_bounds.as_ref(),
    )
}

fn when_attempt_invalid_arrange(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let pre = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::InspectSetupParts {
            setup_id: "setup_1".into(),
        },
    )?;
    if let P46CoreOutcome::SetupParts(parts) = pre {
        world.p46.pre_error_parts = parts;
    }

    let neg_res = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::ArrangeParts(P46ArrangeReq {
            setup_id: "setup_1".into(),
            mode: P46ArrangeMode::LinearX,
            gap_mm: -5.0,
            ground_z: P46ZGroundMode::Zero,
            part_selectors: Vec::new(),
        }),
    );
    let unk_res = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::ArrangeParts(P46ArrangeReq {
            setup_id: "setup_1".into(),
            mode: P46ArrangeMode::LinearX,
            gap_mm: 5.0,
            ground_z: P46ZGroundMode::Zero,
            part_selectors: vec!["nonexistent_part_xyz".into()],
        }),
    );
    world.mark_driver_exercised();
    world.p46.error_msg = match (neg_res, unk_res) {
        (Err(e1), Err(e2)) => Some(format!("{e1}; {e2}")),
        (Ok(_), _) => {
            return Err(StepError::Assertion(
                "negative gap was unexpectedly accepted".into(),
            ));
        }
        (_, Ok(_)) => {
            return Err(StepError::Assertion(
                "unknown part selector was unexpectedly accepted".into(),
            ));
        }
    };
    Ok(())
}

pub(crate) fn verify_invalid_arrange_rejected(
    err: Option<&str>,
    pre_parts: &[P46PartBounds],
    post_parts: &[P46PartBounds],
) -> Result<(), StepError> {
    let Some(msg) = err else {
        return Err(StepError::Assertion(
            "expected clear error for invalid arrangement / unknown part".into(),
        ));
    };
    if msg.trim().is_empty() {
        return Err(StepError::Assertion("error message was empty".into()));
    }
    if pre_parts != post_parts {
        return Err(StepError::Assertion(
            "existing placements were modified despite rejected request".into(),
        ));
    }
    Ok(())
}

fn then_verify_invalid_arrange_rejected(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let post = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::InspectSetupParts {
            setup_id: "setup_1".into(),
        },
    )?;
    let P46CoreOutcome::SetupParts(post_parts) = post else {
        return Err(StepError::Execution("expected SetupParts outcome".into()));
    };
    verify_invalid_arrange_rejected(
        world.p46.error_msg.as_deref(),
        &world.p46.pre_error_parts,
        &post_parts,
    )
}
