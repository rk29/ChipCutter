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
    steps::params::{MultiModelAlignPlane, MultiModelArrangeFault, MultiModelPoseOp},
    template::StepArgs,
    world::BddWorld,
};

const TOL_MM: f64 = 0.08;

pub fn register(reg: &mut StepRegistry) {
    // Scenarios 1a, 1b, 1c: Linear X, Wrapped 2D Grid, Linear Y arrangement
    reg.when_template(
        "I arrange the setup parts in a linear row with gap {gap:VarNum} mm and stock-bottom grounding",
        when_arrange_linear_row,
    );
    reg.then_template(
        "every linearly arranged part model is spaced by {gap:VarNum} mm along X and grounded to the stock bottom",
        then_verify_linear_x_arranged_parts,
    );
    reg.when_template(
        "I arrange the setup parts in a wrapped 2D grid with gap {gap:VarNum} mm and stock-bottom grounding",
        when_arrange_wrapped_grid,
    );
    reg.then_template(
        "every grid-arranged part model is non-overlapping with {gap:VarNum} mm row and column spacing grounded to stock bottom",
        then_verify_wrapped_grid_arranged_parts,
    );
    reg.when_template(
        "I arrange the setup parts in a linear Y column with gap {gap:VarNum} mm and stock-bottom grounding",
        when_arrange_linear_y_column,
    );
    reg.then_template(
        "every arranged part model is stacked along Y with gap {gap:VarNum} mm, centered in X, and grounded to the stock bottom",
        then_verify_linear_y_arranged_parts,
    );

    // Scenario Outline 2: Align subset to single shared reference plane
    reg.given(
        "a multi-model project with multiple part models at distinct positions in one 3-axis setup",
        given_three_parts_at_distinct_positions,
    );
    reg.when_param(
        "I align a subset of setup parts to the shared {plane:MultiModelAlignPlane} reference plane",
        when_align_subset_to_plane,
    );
    reg.then_param(
        "the aligned parts share the target {plane:MultiModelAlignPlane} reference plane",
        then_verify_aligned_single_plane_target,
    );
    reg.then(
        "non-selected setup parts remain undisturbed",
        then_verify_non_selected_parts_undisturbed,
    );

    // Scenario Outline 3: Single pose operation
    reg.given(
        "a multi-model project with an imported 3D model placed in a 3-axis setup",
        given_one_model_across_two_setups,
    );
    reg.when_param(
        "I apply {op:MultiModelPoseOp} to the setup part",
        when_apply_single_pose_op,
    );
    reg.then_param(
        "the setup part reflects {op:MultiModelPoseOp} without altering unrelated setups",
        then_verify_single_pose_op,
    );

    // Scenario Outline 4: Single-fault invalid arrangement rejection
    reg.when_param(
        "I attempt to arrange setup parts with {fault:MultiModelArrangeFault}",
        when_attempt_single_arrange_fault,
    );
    reg.then_param(
        "the arrangement request fails with a {fault:MultiModelArrangeFault} error without modifying existing placements",
        then_verify_single_arrange_fault_rejected,
    );
}

fn build_box_step_bytes(name: &str, dims: [f64; 3]) -> Result<Vec<u8>, StepError> {
    build_parametric_plate_step(name, dims, 0.0, &[], &[], false).map(String::into_bytes)
}

fn when_arrange_linear_row(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let gap_mm = args.var_num("gap")?;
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
    world.record_observation("linear_x_arranged_parts", format!("{}", rep.parts.len()));
    world.p46.linear_report = Some(rep);
    Ok(())
}

fn when_arrange_wrapped_grid(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let gap_mm = args.var_num("gap")?;
    world.p46.arrange_gap_mm = gap_mm;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    // Inspect first part width so max_row_width_mm guarantees wrapping into >= 2 rows.
    let pre = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::InspectSetupParts {
            setup_id: "setup_1".into(),
        },
    )?;
    let first_width = match pre {
        P46CoreOutcome::SetupParts(ref parts) => {
            parts.first().map_or(30.0, |p| p.max_mm[0] - p.min_mm[0])
        }
        _ => 30.0,
    };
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
    world.record_observation("grid_row_count", format!("{}", rep.row_count));
    world.p46.grid_report = Some(rep);
    Ok(())
}

/// Pure read-only verifier for linear-X arrangement spacing and stock-bottom grounding.
pub fn verify_linear_x_arranged_parts(
    linear: &P46ArrangeReport,
    gap_mm: f64,
) -> Result<(), StepError> {
    if linear.parts.len() < 2 {
        return Err(StepError::Assertion(
            "expected at least 2 arranged parts".into(),
        ));
    }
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
    Ok(())
}

/// Pure read-only verifier for wrapped 2D grid arrangement row/column spacing, non-overlap, and Z grounding.
pub fn verify_wrapped_grid_arranged_parts(
    grid: &P46ArrangeReport,
    gap_mm: f64,
) -> Result<(), StepError> {
    if grid.parts.len() < 2 {
        return Err(StepError::Assertion(
            "expected at least 2 arranged parts".into(),
        ));
    }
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

#[cfg(test)]
pub(crate) fn verify_arranged_parts(
    linear: &P46ArrangeReport,
    grid: &P46ArrangeReport,
    gap_mm: f64,
) -> Result<(), StepError> {
    verify_linear_x_arranged_parts(linear, gap_mm)?;
    verify_wrapped_grid_arranged_parts(grid, gap_mm)
}

fn then_verify_linear_x_arranged_parts(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let gap_mm = args.var_num("gap")?;
    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, 0))?
        .map_err(|e| StepError::Assertion(format!("linear-x clearances query failed: {e}")))?;
    let min_gap = clr.min_part_to_part_gap_mm.ok_or_else(|| {
        StepError::Assertion("linear-x SetupClearanceReport missing min_part_to_part_gap_mm".into())
    })?;
    world.record_observation(
        "p46_linear_x.min_gap_mm",
        format!(
            "{min_gap:.3} (expected {gap_mm:.3}, instances={})",
            clr.placed_instance_count
        ),
    );
    if clr.placed_instance_count < 2 {
        return Err(StepError::Assertion(format!(
            "linear-x expected >= 2 placed instances, got {}",
            clr.placed_instance_count
        )));
    }
    if (min_gap - gap_mm).abs() > TOL_MM {
        return Err(StepError::Assertion(format!(
            "linear-x SetupClearanceReport min_part_to_part_gap_mm {min_gap:.3} != expected {gap_mm:.3}"
        )));
    }
    let linear = world
        .p46
        .linear_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("linear arrange report".into()))?;
    verify_linear_x_arranged_parts(linear, gap_mm)
}

fn then_verify_wrapped_grid_arranged_parts(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let gap_mm = args.var_num("gap")?;
    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, 0))?
        .map_err(|e| StepError::Assertion(format!("wrapped-grid clearances query failed: {e}")))?;
    let min_gap = clr.min_part_to_part_gap_mm.ok_or_else(|| {
        StepError::Assertion(
            "wrapped-grid SetupClearanceReport missing min_part_to_part_gap_mm".into(),
        )
    })?;
    world.record_observation(
        "p46_grid.min_gap_mm",
        format!(
            "{min_gap:.3} (expected >= {gap_mm:.3}, instances={})",
            clr.placed_instance_count
        ),
    );
    if clr.placed_instance_count < 2 {
        return Err(StepError::Assertion(format!(
            "wrapped-grid expected >= 2 placed instances, got {}",
            clr.placed_instance_count
        )));
    }
    if min_gap + TOL_MM < gap_mm {
        return Err(StepError::Assertion(format!(
            "wrapped-grid SetupClearanceReport min_part_to_part_gap_mm {min_gap:.3} < expected {gap_mm:.3}"
        )));
    }
    let grid = world
        .p46
        .grid_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("grid arrange report".into()))?;
    verify_wrapped_grid_arranged_parts(grid, gap_mm)
}

fn when_arrange_linear_y_column(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let gap_mm = args.var_num("gap")?;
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
    world.record_observation("linear_y_arranged_parts", format!("{}", rep.parts.len()));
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

fn then_verify_linear_y_arranged_parts(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let gap_mm = args.var_num("gap")?;
    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, 0))?
        .map_err(|e| StepError::Assertion(format!("linear-y clearances query failed: {e}")))?;
    let min_gap = clr.min_part_to_part_gap_mm.ok_or_else(|| {
        StepError::Assertion("linear-y SetupClearanceReport missing min_part_to_part_gap_mm".into())
    })?;
    world.record_observation(
        "p46_linear_y.min_gap_mm",
        format!(
            "{min_gap:.3} (expected {gap_mm:.3}, instances={})",
            clr.placed_instance_count
        ),
    );
    if clr.placed_instance_count < 2 {
        return Err(StepError::Assertion(format!(
            "linear-y expected >= 2 placed instances, got {}",
            clr.placed_instance_count
        )));
    }
    if (min_gap - gap_mm).abs() > TOL_MM {
        return Err(StepError::Assertion(format!(
            "linear-y SetupClearanceReport min_part_to_part_gap_mm {min_gap:.3} != expected {gap_mm:.3}"
        )));
    }
    let linear_y = world
        .p46
        .linear_y_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("linear_y arrange report".into()))?;
    verify_linear_y_arranged_parts(linear_y, gap_mm)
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
    world.install_project(project);
    Ok(())
}

fn when_align_subset_to_plane(
    world: &mut BddWorld,
    plane: MultiModelAlignPlane,
) -> Result<(), StepError> {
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
    let mode = match plane {
        MultiModelAlignPlane::Bottom => P46AlignMode::Bottoms,
        MultiModelAlignPlane::Top => P46AlignMode::Tops,
        MultiModelAlignPlane::Center => P46AlignMode::CenterX,
    };
    let out = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::AlignParts(P46AlignReq {
            setup_id: "setup_1".into(),
            mode,
            reference: Some("part_b".into()),
            part_selectors: subset,
        }),
    )?;
    world.mark_driver_exercised();
    let P46CoreOutcome::Align(rep) = out else {
        return Err(StepError::Execution("expected Align outcome".into()));
    };
    match plane {
        MultiModelAlignPlane::Bottom => world.p46.align_bottom_report = Some(rep),
        MultiModelAlignPlane::Top => world.p46.align_top_report = Some(rep),
        MultiModelAlignPlane::Center => world.p46.align_center_report = Some(rep),
    }
    world.record_observation("aligned_plane", format!("{plane:?}"));
    Ok(())
}

fn find_part<'a>(parts: &'a [P46PartBounds], id: &str) -> Result<&'a P46PartBounds, StepError> {
    parts
        .iter()
        .find(|p| p.model_id == id)
        .ok_or_else(|| StepError::MissingState(format!("part '{id}'")))
}

/// Pure read-only verifier checking single-plane subset alignment and non-selected stability.
pub fn verify_aligned_single_plane_target(
    pre: &[P46PartBounds],
    rep: &P46AlignReport,
    plane: MultiModelAlignPlane,
) -> Result<(), StepError> {
    let pre_b = find_part(pre, "part_b")?;
    let a = find_part(&rep.parts, "part_a")?;
    let b = find_part(&rep.parts, "part_b")?;
    match plane {
        MultiModelAlignPlane::Bottom => {
            if (a.min_mm[2] - pre_b.min_mm[2]).abs() > TOL_MM
                || (b.min_mm[2] - pre_b.min_mm[2]).abs() > TOL_MM
            {
                return Err(StepError::Assertion(format!(
                    "bottoms not aligned to reference part_b ({:.3}): a={:.3}, b={:.3}",
                    pre_b.min_mm[2], a.min_mm[2], b.min_mm[2]
                )));
            }
        }
        MultiModelAlignPlane::Top => {
            if (a.max_mm[2] - pre_b.max_mm[2]).abs() > TOL_MM
                || (b.max_mm[2] - pre_b.max_mm[2]).abs() > TOL_MM
            {
                return Err(StepError::Assertion(format!(
                    "tops not aligned to reference part_b ({:.3}): a={:.3}, b={:.3}",
                    pre_b.max_mm[2], a.max_mm[2], b.max_mm[2]
                )));
            }
        }
        MultiModelAlignPlane::Center => {
            let pre_b_cx = (pre_b.min_mm[0] + pre_b.max_mm[0]) * 0.5;
            let cxa = (a.min_mm[0] + a.max_mm[0]) * 0.5;
            let cxb = (b.min_mm[0] + b.max_mm[0]) * 0.5;
            if (cxa - pre_b_cx).abs() > TOL_MM || (cxb - pre_b_cx).abs() > TOL_MM {
                return Err(StepError::Assertion(format!(
                    "center_x not aligned to reference part_b ({pre_b_cx:.3}): a={cxa:.3}, b={cxb:.3}"
                )));
            }
        }
    }
    Ok(())
}

pub fn verify_non_selected_parts_undisturbed(
    pre: &[P46PartBounds],
    rep: &P46AlignReport,
) -> Result<(), StepError> {
    let pre_c = find_part(pre, "part_c")?;
    let post_c = find_part(&rep.parts, "part_c")?;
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

#[cfg(test)]
pub fn verify_aligned_single_plane(
    pre: &[P46PartBounds],
    rep: &P46AlignReport,
    plane: MultiModelAlignPlane,
) -> Result<(), StepError> {
    verify_aligned_single_plane_target(pre, rep, plane)?;
    verify_non_selected_parts_undisturbed(pre, rep)
}

#[cfg(test)]
pub(crate) fn verify_aligned_parts(
    pre: &[P46PartBounds],
    bot: &P46AlignReport,
    top: &P46AlignReport,
    center: &P46AlignReport,
) -> Result<(), StepError> {
    verify_aligned_single_plane(pre, bot, MultiModelAlignPlane::Bottom)?;
    verify_aligned_single_plane(pre, top, MultiModelAlignPlane::Top)?;
    verify_aligned_single_plane(pre, center, MultiModelAlignPlane::Center)
}

fn then_verify_aligned_single_plane_target(
    world: &mut BddWorld,
    plane: MultiModelAlignPlane,
) -> Result<(), StepError> {
    let rep = match plane {
        MultiModelAlignPlane::Bottom => world.p46.align_bottom_report.as_ref(),
        MultiModelAlignPlane::Top => world.p46.align_top_report.as_ref(),
        MultiModelAlignPlane::Center => world.p46.align_center_report.as_ref(),
    }
    .ok_or_else(|| StepError::MissingState(format!("{plane:?} align report")))?;
    verify_aligned_single_plane_target(&world.p46.align_pre_parts, rep, plane)
}

fn then_verify_non_selected_parts_undisturbed(world: &mut BddWorld) -> Result<(), StepError> {
    let rep = world
        .p46
        .align_bottom_report
        .as_ref()
        .or(world.p46.align_top_report.as_ref())
        .or(world.p46.align_center_report.as_ref())
        .ok_or_else(|| StepError::MissingState("align report".into()))?;
    verify_non_selected_parts_undisturbed(&world.p46.align_pre_parts, rep)
}

fn given_one_model_across_two_setups(world: &mut BddWorld) -> Result<(), StepError> {
    let bytes_a = build_box_step_bytes("PartA", [30.0, 20.0, 12.0])?;
    let doc_a = world.driver.import_step("part_a.step", &bytes_a)?;
    world.mark_driver_exercised();
    world.cad_doc = Some(doc_a);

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
    world.install_project(project);
    Ok(())
}

fn when_apply_single_pose_op(world: &mut BddWorld, op: MultiModelPoseOp) -> Result<(), StepError> {
    let side_face_idx = world
        .cad_doc
        .as_ref()
        .and_then(|doc| {
            doc.faces
                .iter()
                .find(|f| {
                    matches!(f.surface, chip_cad::SurfaceKind::Plane { normal, .. } if normal.z.abs() < 0.1)
                })
                .map(|f| f.id.0)
        })
        .unwrap_or(0);
    let angle = world.rng.f64_step("p46_pose_angle", 15.0, 75.0, 15.0);
    world.p46.pose_rot_angle_deg = angle;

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

    let req = match op {
        MultiModelPoseOp::AxisAngle => P46PoseReq {
            setup_id: "setup_1".into(),
            part_selector: "part_a".into(),
            rot_axis: Some([0.0, 0.0, 1.0]),
            rot_angle_deg: Some(angle),
            lay_flat_face: None,
            drop_z0: false,
        },
        MultiModelPoseOp::FlatFace => P46PoseReq {
            setup_id: "setup_1".into(),
            part_selector: "part_a".into(),
            rot_axis: None,
            rot_angle_deg: None,
            lay_flat_face: Some(side_face_idx),
            drop_z0: false,
        },
        MultiModelPoseOp::ZLevel => P46PoseReq {
            setup_id: "setup_1".into(),
            part_selector: "part_a".into(),
            rot_axis: None,
            rot_angle_deg: None,
            lay_flat_face: None,
            drop_z0: true,
        },
    };
    let out = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::SetPartPose(req),
    )?;
    world.mark_driver_exercised();
    let P46CoreOutcome::Pose(rep) = out else {
        return Err(StepError::Execution("expected Pose outcome".into()));
    };
    world.record_observation("pose_op_rotate_deg", format!("{:?}", rep.part.rotate_deg));
    world.p46.pose_report = Some(rep);
    Ok(())
}

/// Pure read-only verifier checking a single pose operation and unrelated setup isolation.
pub fn verify_single_pose_op(
    rep: &P46PoseReport,
    initial_other_setups: &[([f64; 3], [f64; 3])],
    op: MultiModelPoseOp,
    expected_rot_angle_deg: f64,
    pre_bounds: Option<&P46PartBounds>,
) -> Result<(), StepError> {
    if rep.other_setup_poses != initial_other_setups {
        return Err(StepError::Assertion(
            "unrelated setup pose was altered".into(),
        ));
    }
    let ext_x = rep.part.max_mm[0] - rep.part.min_mm[0];
    let ext_y = rep.part.max_mm[1] - rep.part.min_mm[1];
    let ext_z = rep.part.max_mm[2] - rep.part.min_mm[2];
    match op {
        MultiModelPoseOp::AxisAngle => {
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
            if let Some(pre) = pre_bounds {
                let l1 = pre.max_mm[0] - pre.min_mm[0];
                let l2 = pre.max_mm[1] - pre.min_mm[1];
                let (s, c) = expected_rot_angle_deg.to_radians().sin_cos();
                let exp_x = l1 * c.abs() + l2 * s.abs();
                let exp_y = l1 * s.abs() + l2 * c.abs();
                if (ext_x - exp_x).abs() > TOL_MM * 3.0 || (ext_y - exp_y).abs() > TOL_MM * 3.0 {
                    return Err(StepError::Assertion(format!(
                        "rotated XY extents ({ext_x:.2}x{ext_y:.2}) != expected ({exp_x:.2}x{exp_y:.2}) for {expected_rot_angle_deg:.1} deg"
                    )));
                }
            }
        }
        MultiModelPoseOp::FlatFace => {
            let rot_mag = (rep.part.rotate_deg[0].powi(2)
                + rep.part.rotate_deg[1].powi(2)
                + rep.part.rotate_deg[2].powi(2))
            .sqrt();
            if rot_mag < 45.0 {
                return Err(StepError::Assertion(format!(
                    "lay-flat on vertical side face did not reorient part (rotate_deg={:?})",
                    rep.part.rotate_deg
                )));
            }
            if let Some(pre) = pre_bounds {
                let pre_dims = [
                    pre.max_mm[0] - pre.min_mm[0],
                    pre.max_mm[1] - pre.min_mm[1],
                    pre.max_mm[2] - pre.min_mm[2],
                ];
                let matches_side = (ext_z - pre_dims[0]).abs() <= TOL_MM * 2.0
                    || (ext_z - pre_dims[1]).abs() <= TOL_MM * 2.0;
                if !matches_side {
                    return Err(StepError::Assertion(format!(
                        "laid-flat Z extent {ext_z:.3} did not become one of side dimensions ({:.1} or {:.1})",
                        pre_dims[0], pre_dims[1]
                    )));
                }
            }
        }
        MultiModelPoseOp::ZLevel => {
            if rep.part.min_mm[2].abs() > TOL_MM {
                return Err(StepError::Assertion(format!(
                    "expected drop_z0 to ground min_z to 0.0, got {:.3}",
                    rep.part.min_mm[2]
                )));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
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

fn then_verify_single_pose_op(world: &mut BddWorld, op: MultiModelPoseOp) -> Result<(), StepError> {
    let rep = world
        .p46
        .pose_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("pose report".into()))?;
    verify_single_pose_op(
        rep,
        &world.p46.setup2_initial_poses,
        op,
        world.p46.pose_rot_angle_deg,
        world.p46.pose_pre_bounds.as_ref(),
    )
}

fn when_attempt_single_arrange_fault(
    world: &mut BddWorld,
    fault: MultiModelArrangeFault,
) -> Result<(), StepError> {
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

    let req = match fault {
        MultiModelArrangeFault::NegativeSpacing => P46ArrangeReq {
            setup_id: "setup_1".into(),
            mode: P46ArrangeMode::LinearX,
            gap_mm: -5.0,
            ground_z: P46ZGroundMode::Zero,
            part_selectors: Vec::new(),
        },
        MultiModelArrangeFault::UnknownPartId => P46ArrangeReq {
            setup_id: "setup_1".into(),
            mode: P46ArrangeMode::LinearX,
            gap_mm: 5.0,
            ground_z: P46ZGroundMode::Zero,
            part_selectors: vec!["nonexistent_part_xyz".into()],
        },
    };
    let res = world.driver.p46_execute(
        project,
        &world.model_files,
        P46CoreRequest::ArrangeParts(req),
    );
    world.mark_driver_exercised();
    world.p46.error_msg = match res {
        Err(e) => Some(e.to_string()),
        Ok(_) => None,
    };
    Ok(())
}

/// Pure read-only verifier checking a specific arrangement fault error and unchanged placements.
pub fn verify_single_arrange_fault_rejected(
    err: Option<&str>,
    fault: MultiModelArrangeFault,
    pre_parts: &[P46PartBounds],
    post_parts: &[P46PartBounds],
) -> Result<(), StepError> {
    verify_invalid_arrange_rejected(err, pre_parts, post_parts)?;
    let lower = err.unwrap_or_default().to_ascii_lowercase();
    let matches_fault = match fault {
        MultiModelArrangeFault::NegativeSpacing => {
            lower.contains("gap")
                || lower.contains("spacing")
                || lower.contains("negative")
                || lower.contains(">= 0")
                || lower.contains("non-negative")
        }
        MultiModelArrangeFault::UnknownPartId => {
            lower.contains("unknown")
                || lower.contains("not found")
                || lower.contains("nonexistent_part_xyz")
                || lower.contains("no part")
                || lower.contains("selector")
        }
    };
    if !matches_fault {
        return Err(StepError::Assertion(format!(
            "arrangement rejection message did not identify {fault:?}: '{lower}'"
        )));
    }
    Ok(())
}

pub(crate) fn verify_invalid_arrange_rejected(
    err: Option<&str>,
    pre_parts: &[P46PartBounds],
    post_parts: &[P46PartBounds],
) -> Result<(), StepError> {
    let Some(msg) = err else {
        return Err(StepError::Assertion(
            "expected specific error for invalid arrangement / unknown part".into(),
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

fn then_verify_single_arrange_fault_rejected(
    world: &mut BddWorld,
    fault: MultiModelArrangeFault,
) -> Result<(), StepError> {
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
    verify_single_arrange_fault_rejected(
        world.p46.error_msg.as_deref(),
        fault,
        &world.p46.pre_error_parts,
        &post_parts,
    )
}
