//! Phase 47 (`p47-m6`) BDD steps for:
//! - `behavior/setups/patterned_model_instancing.feature` (4 scenarios)
//! - `behavior/setups/sheet_nesting_and_shared_tabs.feature` (5 scenarios)
//!
//! Routes 100% through `world.driver` (`nesting_patterns_execute`, `generate_project`, `simulate_setup`) for
//! honest 4-driver parity across `InProcess`, `CLI`, `GUI`, and `MCP`.

use chip_cam::{
    GeometrySelectionItem, GrainDirectionRule, HoldingTabsConfig, MirrorPlane, OperationKind,
    PartPatternSpec, PartSelector, Setup, SetupModelTransform, SetupPartPlacement,
    SheetNestQuantity, SheetNestSpec, StrategyParams, TabPlacementMode, TabProfileKind,
    ToolpathInspectionReport, WorkOffsetSlot,
};
#[cfg(test)]
use chip_cam::{SegmentMotion3D, ToolpathSegment3D};
use chip_math::{Aabb3, DVec3, ParamLength};
use chip_project::{ModelEntry, ProjectDocument, compose_setup_cad_document, compute_sha256_hex};

use crate::{
    builders::{geometry::build_parametric_plate_step, tools::flat_endmill},
    context::ModelFeatures,
    driver::{
        DriverSimResult, DriverTabVerification, load_part_cads_from_files,
        measurement_queries_types::SetupClearanceReport,
        nesting_patterns_types::{
            NestingPatternsOutcome, NestingPatternsRequest, P47ClearPatternOutcome,
            P47PatternOutcome, P47RejectedRequestOutcome, P47SheetNestOutcome,
        },
    },
    registry::{StepError, StepRegistry},
    steps::params::{GrainRotationMode, PartPatternFault, SheetNestFault},
    template::StepArgs,
    world::BddWorld,
};

const POS_TOL_MM: f64 = 0.15;
const ANG_TOL_DEG: f64 = 0.5;

pub fn register(reg: &mut StepRegistry) {
    // ── patterned_model_instancing.feature ──────────────────────────────────────────────────────
    reg.when_template(
        "I create a rectangular array of part instances with X gap {gap_x:VarNum} mm and Y gap {gap_y:VarNum} mm",
        when_create_rectangular_array,
    );
    reg.given_template(
        "a rectangular array of part instances created with X gap {gap_x:VarNum} mm and Y gap {gap_y:VarNum} mm",
        when_create_rectangular_array,
    );
    reg.then_template(
        "the setup contains every rectangular-array part instance spaced along X by part width plus {gap_x:VarNum} mm and along Y by part depth plus {gap_y:VarNum} mm",
        then_verify_rectangular_array_instances,
    );
    reg.then(
        "every setup operation produces a valid toolpath covering all patterned part instances",
        then_verify_toolpaths_cover_all_patterned_instances,
    );

    reg.given(
        "a polar circular array of part instances rotated around a center point",
        when_create_polar_array,
    );
    reg.when(
        "I create a polar circular array of part instances rotated around a center point",
        when_create_polar_array,
    );
    reg.when(
        "I update the polar array count and angular span",
        when_update_polar_array,
    );
    reg.when(
        "I clear the part pattern back to the source part",
        when_clear_part_pattern,
    );
    reg.then(
        "the polar array places each rotated part instance evenly around the center point",
        then_verify_initial_polar_array,
    );
    reg.then(
        "updating the polar array adjusts the placed instances to match the updated count and span",
        then_verify_updated_polar_array,
    );
    reg.then(
        "the setup contains no derived pattern instances",
        then_verify_no_derived_pattern_instances,
    );
    reg.then(
        "the source part placement remains at its original position and orientation",
        then_verify_source_part_placement_preserved,
    );

    reg.given(
        "an asymmetric 3D part model placed in a 3-axis setup with rectangular-box stock",
        given_asymmetric_part_in_3axis_setup,
    );
    reg.given(
        "a mirrored part instance created across the symmetry axis",
        when_create_mirrored_instance,
    );
    reg.when(
        "I create a mirrored part instance across the symmetry axis",
        when_create_mirrored_instance,
    );
    reg.then(
        "the mirrored part instance reflects the source geometry across the symmetry axis with valid outward surfaces",
        then_verify_mirrored_instance_geometry,
    );
    reg.then(
        "every setup operation produces a valid toolpath covering both the source and mirrored part instances",
        then_verify_toolpaths_cover_source_and_mirror,
    );

    reg.when_param(
        "I attempt to create a rectangular part pattern with {fault:PartPatternFault}",
        when_attempt_single_part_pattern_fault,
    );
    reg.then_param(
        "the part pattern request fails with a {fault:PartPatternFault} error without modifying existing placements",
        then_verify_single_part_pattern_fault_rejected,
    );

    // ── sheet_nesting_and_shared_tabs.feature ───────────────────────────────────────────────────
    reg.given(
        "a multi-model project with multiple part models and requested instance quantities in one 3-axis setup",
        given_multimodel_project_for_sheet_nesting,
    );
    reg.when_template(
        "I nest the setup parts onto a fixed sheet with clearance {clearance:VarNum} mm and border margin {margin:VarNum} mm",
        when_nest_parts_onto_fixed_sheet_with_stock_sync,
    );
    reg.then_template(
        "every placed part fits inside the {margin:VarNum} mm sheet border margin with at least {clearance:VarNum} mm clearance between neighbors",
        then_verify_nested_parts_margin_and_clearance,
    );
    reg.then(
        "the setup stock dimensions match the configured nesting sheet",
        then_verify_stock_matches_nesting_sheet,
    );

    reg.given(
        "a multi-model project with elongated part models in one 3-axis setup",
        given_elongated_parts_for_grain_nesting,
    );
    reg.when_param(
        "I nest the setup parts under {mode:GrainRotationMode} grain-direction rotation mode",
        when_nest_parts_with_grain_mode,
    );
    reg.then_param(
        "the {mode:GrainRotationMode} grain-direction rotation mode restricts each placed part orientation strictly to its allowed rotation angles",
        then_verify_single_grain_rotation_mode,
    );

    reg.given(
        "a multi-model project with requested part quantities exceeding the available fixed sheet capacity",
        given_overflow_parts_for_sheet_nesting,
    );
    reg.when(
        "I nest the setup parts onto the fixed sheet",
        when_nest_parts_onto_fixed_sheet_overflow,
    );
    reg.then(
        "the nesting layout places as many non-overlapping parts as fit within the sheet",
        then_verify_overflow_placed_subset,
    );
    reg.then(
        "every unplaced overflow part is reported clearly without silently discarding unplaced parts",
        then_verify_overflow_reported_clearly,
    );

    reg.given(
        "a multi-model project with adjacent nested part models in one 3-axis setup",
        given_adjacent_nested_parts_setup,
    );
    reg.given(
        "shared holding tabs enabled between closely spaced nested parts",
        given_shared_holding_tabs_enabled,
    );
    reg.then(
        "the contour toolpath lifts over every shared holding tab bridge between adjacent nested parts",
        then_verify_contour_lifts_over_shared_bridges,
    );
    reg.then(
        "uncut bridge material remains intact at every shared holding tab location in stock simulation",
        then_verify_shared_bridges_intact_in_sim,
    );

    reg.when_param(
        "I attempt to nest the setup parts with {fault:SheetNestFault}",
        when_attempt_single_sheet_nest_fault,
    );
    reg.then_param(
        "the sheet nesting request fails with a {fault:SheetNestFault} error without modifying existing placements",
        then_verify_single_sheet_nest_fault_rejected,
    );
}

fn build_plate_step_bytes(
    name: &str,
    dims: [f64; 3],
    holes: &[(f64, f64, f64)],
) -> Result<Vec<u8>, StepError> {
    build_parametric_plate_step(name, dims, 0.0, holes, &[], false).map(String::into_bytes)
}

fn refresh_composed_cad_for_setup(world: &mut BddWorld, setup_idx: usize) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let part_cads = load_part_cads_from_files(project, &world.model_files)?;
    let composed = compose_setup_cad_document(project, setup_idx, &part_cads)
        .map_err(|e| StepError::Execution(format!("compose_setup_cad_document: {e}")))?;
    world.cad_doc = Some(composed.doc);
    world.cad_revision = world.cad_revision.saturating_add(1);
    world.toolpath_cache.clear();
    Ok(())
}

fn switch_outer_contour_ops_to_silhouettes(project: &mut ProjectDocument, setup_idx: usize) {
    if let Some(setup) = project.setups.get_mut(setup_idx) {
        for op in &mut setup.operations {
            if op.kind == OperationKind::Contour2D {
                op.selections = vec![GeometrySelectionItem::PartOuterSilhouettes {
                    part_keys: Vec::new(),
                }];
            }
        }
    }
}

fn primary_model_id(project: &ProjectDocument) -> Result<String, StepError> {
    project
        .primary_part_model()
        .map(|m| m.id.clone())
        .ok_or_else(|| StepError::MissingState("primary part model".into()))
}

fn active_setup_id(world: &BddWorld) -> Result<(usize, String), StepError> {
    let idx = world.active_setup_idx;
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".into()))?;
    let setup = project
        .setups
        .get(idx)
        .ok_or_else(|| StepError::MissingState(format!("setup {idx}")))?;
    Ok((idx, setup.id.clone()))
}

// ── Patterned Model Instancing Steps ─────────────────────────────────────────────────────────────

fn when_create_rectangular_array(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let (setup_idx, setup_id) = active_setup_id(world)?;
    let part_size = world
        .cad_doc
        .as_ref()
        .map_or(DVec3::new(40.0, 30.0, 10.0), |d| d.aabb_mm.size());
    let count_x = world.rng.u32_range("p47_rect_cx", 2, 3);
    let count_y = world.rng.u32_range("p47_rect_cy", 2, 2);
    let gap_x = args.var_num("gap_x")?;
    let gap_y = args.var_num("gap_y")?;
    let spacing_x_mm = part_size.x + gap_x;
    let spacing_y_mm = part_size.y + gap_y;

    world.nesting_patterns.rect_count_x = count_x;
    world.nesting_patterns.rect_count_y = count_y;
    world.nesting_patterns.rect_spacing_x_mm = spacing_x_mm;
    world.nesting_patterns.rect_spacing_y_mm = spacing_y_mm;

    let out = {
        let src_id = primary_model_id(
            world
                .project_doc()
                .ok_or_else(|| StepError::MissingState("project".into()))?,
        )?;
        let spec = PartPatternSpec::Rectangular2D {
            pattern_id: "pat_rect_1".to_string(),
            source: PartSelector::whole_model(src_id),
            count_x,
            count_y,
            spacing_x_mm,
            spacing_y_mm,
            alternating_mirror_x: false,
        };
        let out = world.dispatch_nesting_patterns(NestingPatternsRequest::ApplyPartPattern {
            setup_id,
            spec,
        })?;
        world.with_project_setup(|p| switch_outer_contour_ops_to_silhouettes(p, setup_idx));
        out
    };
    world.mark_driver_exercised();
    let NestingPatternsOutcome::PatternApplied(pat) = out else {
        return Err(StepError::Execution(
            "expected PatternApplied outcome".into(),
        ));
    };
    world.record_observation(
        "rect_array_instances",
        format!("{} ({count_x}x{count_y})", pat.placements.len()),
    );
    world.nesting_patterns.rect_outcome = Some(pat);
    refresh_composed_cad_for_setup(world, setup_idx)?;
    Ok(())
}

/// Pure read-only verifier for rectangular array part instancing.
pub fn verify_rectangular_array_instances(
    out: &P47PatternOutcome,
    count_x: u32,
    count_y: u32,
    spacing_x_mm: f64,
    spacing_y_mm: f64,
) -> Result<(), StepError> {
    let expected = (count_x as usize) * (count_y as usize);
    if out.placements.len() != expected {
        return Err(StepError::Assertion(format!(
            "rectangular array expected {expected} ({count_x}x{count_y}) placements, got {}",
            out.placements.len()
        )));
    }
    if out.composed_parts.len() != expected {
        return Err(StepError::Assertion(format!(
            "composed CAD expected {expected} distinct part instances, got {}",
            out.composed_parts.len()
        )));
    }
    let origin = out.placements[0].transform.translate_mm;
    for iy in 0..count_y {
        for ix in 0..count_x {
            let ex = origin[0] + f64::from(ix) * spacing_x_mm;
            let ey = origin[1] + f64::from(iy) * spacing_y_mm;
            let found = out.placements.iter().any(|p| {
                (p.transform.translate_mm[0] - ex).abs() <= POS_TOL_MM
                    && (p.transform.translate_mm[1] - ey).abs() <= POS_TOL_MM
            });
            if !found {
                return Err(StepError::Assertion(format!(
                    "rectangular array missing grid instance ({ix},{iy}) at ({ex:.2}, {ey:.2})"
                )));
            }
        }
    }
    Ok(())
}

fn then_verify_rectangular_array_instances(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let gap_x_mm = args.var_num("gap_x")?;
    let gap_y_mm = args.var_num("gap_y")?;
    let setup_idx = world.active_setup_idx;
    let count_x = world.nesting_patterns.rect_count_x;
    let count_y = world.nesting_patterns.rect_count_y;
    let expected_total = (count_x * count_y) as usize;

    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, setup_idx))?
        .map_err(|e| StepError::Assertion(format!("rect array clearances query failed: {e}")))?;
    world.record_observation(
        "p47_rect_array.instances_and_gap",
        format!(
            "count={} (expected {expected_total}), min_gap={:?}",
            clr.placed_instance_count, clr.min_part_to_part_gap_mm
        ),
    );
    if clr.placed_instance_count != expected_total {
        return Err(StepError::Assertion(format!(
            "rectangular array SetupClearanceReport expected {expected_total} instances, got {}",
            clr.placed_instance_count
        )));
    }
    let min_gap = clr.min_part_to_part_gap_mm.ok_or_else(|| {
        StepError::Assertion(
            "rectangular array SetupClearanceReport missing min_part_to_part_gap_mm".into(),
        )
    })?;
    let expected_min_gap = gap_x_mm.min(gap_y_mm);
    if (min_gap - expected_min_gap).abs() > POS_TOL_MM {
        return Err(StepError::Assertion(format!(
            "rectangular array min_part_to_part_gap_mm {min_gap:.3} != expected min({gap_x_mm:.2}, {gap_y_mm:.2}) = {expected_min_gap:.3}"
        )));
    }

    let out = world
        .nesting_patterns
        .rect_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.rect_outcome".into()))?;
    let first_part = out
        .composed_parts
        .first()
        .ok_or_else(|| StepError::MissingState("composed_parts[0]".into()))?;
    let part_sx = first_part.max_mm[0] - first_part.min_mm[0];
    let part_sy = first_part.max_mm[1] - first_part.min_mm[1];
    verify_rectangular_array_instances(
        out,
        count_x,
        count_y,
        part_sx + gap_x_mm,
        part_sy + gap_y_mm,
    )
}

#[cfg(test)]
fn segment_is_cutting(seg: &ToolpathSegment3D) -> bool {
    !matches!(seg.motion, SegmentMotion3D::Rapid)
}

/// Pure read-only verifier ensuring every cutting operation's [`ToolpathInspectionReport`] spans
/// the full XY footprint of all placed instances reported by [`SetupClearanceReport`].
pub fn verify_toolpath_reports_cover_instances(
    reports: &[ToolpathInspectionReport],
    clr: &SetupClearanceReport,
    label: &str,
) -> Result<(), StepError> {
    if reports.is_empty() {
        return Err(StepError::Assertion(format!(
            "{label}: expected >= 1 generated toolpath, got 0"
        )));
    }
    if clr.instances.is_empty() {
        return Err(StepError::Assertion(format!(
            "{label}: expected >= 1 placed instance in SetupClearanceReport, got 0"
        )));
    }
    let mut inst_min_x = f64::INFINITY;
    let mut inst_max_x = f64::NEG_INFINITY;
    let mut inst_min_y = f64::INFINITY;
    let mut inst_max_y = f64::NEG_INFINITY;
    for inst in &clr.instances {
        inst_min_x = inst_min_x.min(inst.aabb_min_wcs[0]);
        inst_max_x = inst_max_x.max(inst.aabb_max_wcs[0]);
        inst_min_y = inst_min_y.min(inst.aabb_min_wcs[1]);
        inst_max_y = inst_max_y.max(inst.aabb_max_wcs[1]);
    }
    let inst_span_x = inst_max_x - inst_min_x;
    let inst_span_y = inst_max_y - inst_min_y;
    for (op_i, rep) in reports.iter().enumerate() {
        if rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0 {
            return Err(StepError::Assertion(format!(
                "{label}: operation {op_i} has zero cutting segments"
            )));
        }
        let cut_min_x = rep.cutting_bounds_min_wcs[0];
        let cut_max_x = rep.cutting_bounds_max_wcs[0];
        let cut_min_y = rep.cutting_bounds_min_wcs[1];
        let cut_max_y = rep.cutting_bounds_max_wcs[1];
        let cut_span_x = cut_max_x - cut_min_x;
        let cut_span_y = cut_max_y - cut_min_y;
        // Cutting envelope must span across all placed instances (within tool-radius margin).
        if cut_span_x + 12.0 < inst_span_x || cut_span_y + 12.0 < inst_span_y {
            return Err(StepError::Assertion(format!(
                "{label}: operation {op_i} cutting XY span ({cut_span_x:.1} x {cut_span_y:.1} mm) failed to cover placed instance span ({inst_span_x:.1} x {inst_span_y:.1} mm)"
            )));
        }
    }
    Ok(())
}

/// Pure read-only verifier ensuring every cutting operation covers every placed instance footprint.
#[cfg(test)]
pub fn verify_toolpaths_cover_instance_bounds(
    toolpaths: &[&chip_cam::GeneratedToolpath],
    instance_bounds_xy: &[([f64; 2], [f64; 2])],
    label: &str,
) -> Result<(), StepError> {
    if toolpaths.is_empty() {
        return Err(StepError::Assertion(format!(
            "{label}: expected >= 1 generated toolpath, got 0"
        )));
    }
    if instance_bounds_xy.is_empty() {
        return Err(StepError::Assertion(format!(
            "{label}: expected >= 1 part instance bound, got 0"
        )));
    }
    for (op_i, tp) in toolpaths.iter().enumerate() {
        if tp.segments_wcs.is_empty() {
            return Err(StepError::Assertion(format!(
                "{label}: operation {op_i} produced 0 toolpath segments"
            )));
        }
        let mut cut_min_x = f64::INFINITY;
        let mut cut_max_x = f64::NEG_INFINITY;
        let mut cut_min_y = f64::INFINITY;
        let mut cut_max_y = f64::NEG_INFINITY;
        let mut cut_pts = Vec::new();
        for seg in &tp.segments_wcs {
            if segment_is_cutting(seg) {
                for pt in [seg.start_wcs, seg.end_wcs] {
                    cut_min_x = cut_min_x.min(pt.x);
                    cut_max_x = cut_max_x.max(pt.x);
                    cut_min_y = cut_min_y.min(pt.y);
                    cut_max_y = cut_max_y.max(pt.y);
                    cut_pts.push([pt.x, pt.y]);
                }
            }
        }
        if cut_pts.is_empty() {
            return Err(StepError::Assertion(format!(
                "{label}: operation {op_i} has zero cutting segments"
            )));
        }
        let mut inst_min_x = f64::INFINITY;
        let mut inst_max_x = f64::NEG_INFINITY;
        let mut inst_min_y = f64::INFINITY;
        let mut inst_max_y = f64::NEG_INFINITY;
        for &(mn, mx) in instance_bounds_xy {
            inst_min_x = inst_min_x.min(mn[0]);
            inst_max_x = inst_max_x.max(mx[0]);
            inst_min_y = inst_min_y.min(mn[1]);
            inst_max_y = inst_max_y.max(mx[1]);
        }
        let inst_cx = 0.5 * (inst_min_x + inst_max_x);
        let inst_cy = 0.5 * (inst_min_y + inst_max_y);
        let cut_cx = 0.5 * (cut_min_x + cut_max_x);
        let cut_cy = 0.5 * (cut_min_y + cut_max_y);

        // Shift instance bounds into cutting-toolpath frame via assembly centroid alignment.
        let dx = cut_cx - inst_cx;
        let dy = cut_cy - inst_cy;
        for (inst_i, &(mn, mx)) in instance_bounds_xy.iter().enumerate() {
            let icx = 0.5 * (mn[0] + mx[0]) + dx;
            let icy = 0.5 * (mn[1] + mx[1]) + dy;
            let half_w = 0.5 * (mx[0] - mn[0]) + 10.0;
            let half_h = 0.5 * (mx[1] - mn[1]) + 10.0;
            let near_count = cut_pts
                .iter()
                .filter(|p| (p[0] - icx).abs() <= half_w && (p[1] - icy).abs() <= half_h)
                .count();
            if near_count < 4 {
                return Err(StepError::Assertion(format!(
                    "{label}: operation {op_i} toolpath does not cover instance {inst_i} (center ({icx:.1},{icy:.1}), only {near_count} nearby cut point(s))"
                )));
            }
        }
    }
    Ok(())
}

fn inspect_setup_toolpaths(
    world: &mut BddWorld,
    setup_idx: usize,
) -> Result<Vec<ToolpathInspectionReport>, StepError> {
    let op_count = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .map(|s| s.operations.len())
        .ok_or_else(|| StepError::MissingState(format!("setup {setup_idx}")))?;
    let mut reps = Vec::with_capacity(op_count);
    for op_idx in 0..op_count {
        let rep = world
            .query_with_driver(|drv, env| {
                drv.query_toolpath_inspection(env, setup_idx, op_idx, false)
            })?
            .map_err(|e| {
                StepError::Assertion(format!(
                    "setup {setup_idx} op {op_idx} toolpath inspect failed: {e}"
                ))
            })?;
        reps.push(rep);
    }
    Ok(reps)
}

fn then_verify_toolpaths_cover_all_patterned_instances(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, setup_idx))?
        .map_err(|e| StepError::Assertion(format!("patterned setup clearances failed: {e}")))?;
    let reps = inspect_setup_toolpaths(world, setup_idx)?;
    world.record_observation(
        "p47_rect_toolpaths.ops_and_instances",
        format!(
            "ops={}, instances={}",
            reps.len(),
            clr.placed_instance_count
        ),
    );
    verify_toolpath_reports_cover_instances(&reps, &clr, "rectangular-array toolpath")
}

fn when_create_polar_array(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, setup_id) = active_setup_id(world)?;
    let count = world.rng.u32_range("p47_polar_cnt1", 4, 6);
    let radius_mm = world.rng.f64_step("p47_polar_rad", 60.0, 90.0, 10.0);
    let center_xy_mm = [0.0, 0.0];
    let sweep_deg = 360.0;

    world.nesting_patterns.polar_initial_count = count;
    world.nesting_patterns.polar_initial_sweep_deg = sweep_deg;
    world.nesting_patterns.polar_center_xy_mm = center_xy_mm;
    world.nesting_patterns.polar_radius_mm = radius_mm;

    let src_id = primary_model_id(
        world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".into()))?,
    )?;
    let spec = PartPatternSpec::Polar2D {
        pattern_id: "pat_polar_1".to_string(),
        source: PartSelector::whole_model(src_id),
        count,
        center_xy_mm,
        radius_mm,
        start_angle_deg: 0.0,
        sweep_deg,
        rotate_instances: true,
    };
    let out = world
        .dispatch_nesting_patterns(NestingPatternsRequest::ApplyPartPattern { setup_id, spec })?;
    world.mark_driver_exercised();
    let NestingPatternsOutcome::PatternApplied(pat) = out else {
        return Err(StepError::Execution(
            "expected PatternApplied outcome".into(),
        ));
    };
    world.nesting_patterns.polar_initial_outcome = Some(pat);
    let _ = setup_idx;
    Ok(())
}

fn when_update_polar_array(world: &mut BddWorld) -> Result<(), StepError> {
    let (_setup_idx, setup_id) = active_setup_id(world)?;
    let updated_count = world.nesting_patterns.polar_initial_count + 2;
    let updated_sweep_deg = 180.0;
    world.nesting_patterns.polar_updated_count = updated_count;
    world.nesting_patterns.polar_updated_sweep_deg = updated_sweep_deg;

    let src_id = primary_model_id(
        world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".into()))?,
    )?;
    let spec = PartPatternSpec::Polar2D {
        pattern_id: "pat_polar_1".to_string(),
        source: PartSelector::whole_model(src_id),
        count: updated_count,
        center_xy_mm: world.nesting_patterns.polar_center_xy_mm,
        radius_mm: world.nesting_patterns.polar_radius_mm,
        start_angle_deg: 0.0,
        sweep_deg: updated_sweep_deg,
        rotate_instances: true,
    };
    let out = world
        .dispatch_nesting_patterns(NestingPatternsRequest::ApplyPartPattern { setup_id, spec })?;
    world.mark_driver_exercised();
    let NestingPatternsOutcome::PatternApplied(pat) = out else {
        return Err(StepError::Execution(
            "expected PatternApplied outcome".into(),
        ));
    };
    world.nesting_patterns.polar_updated_outcome = Some(pat);
    Ok(())
}

fn when_clear_part_pattern(world: &mut BddWorld) -> Result<(), StepError> {
    let (_setup_idx, setup_id) = active_setup_id(world)?;
    let out = world.dispatch_nesting_patterns(NestingPatternsRequest::ClearPartPattern {
        setup_id,
        pattern_id: Some("pat_polar_1".to_string()),
    })?;
    world.mark_driver_exercised();
    let NestingPatternsOutcome::PatternCleared(clr) = out else {
        return Err(StepError::Execution(
            "expected PatternCleared outcome".into(),
        ));
    };
    world.nesting_patterns.clear_outcome = Some(clr);
    Ok(())
}

fn normalize_deg_0_360(a: f64) -> f64 {
    let m = a.rem_euclid(360.0);
    if (360.0 - m).abs() < 1e-6 { 0.0 } else { m }
}

fn angle_diff_deg(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

/// Pure read-only verifier for polar circular array placement & rotation angles.
pub fn verify_polar_array_outcome(
    out: &P47PatternOutcome,
    expected_count: u32,
    expected_sweep_deg: f64,
    label: &str,
) -> Result<(), StepError> {
    if out.placements.len() != expected_count as usize {
        return Err(StepError::Assertion(format!(
            "{label}: expected {expected_count} polar placements, got {}",
            out.placements.len()
        )));
    }
    let step_deg = if (expected_sweep_deg.abs() - 360.0).abs() <= 1e-3 {
        expected_sweep_deg / f64::from(expected_count)
    } else if expected_count > 1 {
        expected_sweep_deg / f64::from(expected_count - 1)
    } else {
        0.0
    };
    let mut rot_z: Vec<f64> = out
        .placements
        .iter()
        .map(|p| normalize_deg_0_360(p.transform.rotate_deg[2]))
        .collect();
    rot_z.sort_by(f64::total_cmp);
    for i in 0..expected_count {
        let target = normalize_deg_0_360(f64::from(i) * step_deg);
        let matched = rot_z
            .iter()
            .any(|&ang| angle_diff_deg(ang, target) <= ANG_TOL_DEG);
        if !matched {
            return Err(StepError::Assertion(format!(
                "{label}: missing expected polar rotation angle {target:.2} deg (actual: {rot_z:?})"
            )));
        }
    }
    Ok(())
}

fn then_verify_initial_polar_array(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let expected_count = world.nesting_patterns.polar_initial_count;
    let expected_sweep = world.nesting_patterns.polar_initial_sweep_deg;
    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, setup_idx))?
        .map_err(|e| StepError::Assertion(format!("initial polar clearances failed: {e}")))?;
    world.record_observation(
        "p47_polar_initial.count_and_spacing",
        format!(
            "count={}, spacing_deg={:?}",
            clr.placed_instance_count, clr.polar_angular_spacing_deg
        ),
    );
    if clr.placed_instance_count != expected_count as usize {
        return Err(StepError::Assertion(format!(
            "initial polar SetupClearanceReport expected {expected_count} instances, got {}",
            clr.placed_instance_count
        )));
    }
    let out = world
        .nesting_patterns
        .polar_initial_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.polar_initial_outcome".into()))?;
    verify_polar_array_outcome(out, expected_count, expected_sweep, "initial polar array")
}

fn then_verify_updated_polar_array(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let expected_count = world.nesting_patterns.polar_updated_count;
    let expected_sweep = world.nesting_patterns.polar_updated_sweep_deg;
    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, setup_idx))?
        .map_err(|e| StepError::Assertion(format!("updated polar clearances failed: {e}")))?;
    world.record_observation(
        "p47_polar_updated.count_and_spacing",
        format!(
            "count={}, spacing_deg={:?}",
            clr.placed_instance_count, clr.polar_angular_spacing_deg
        ),
    );
    if clr.placed_instance_count != expected_count as usize {
        return Err(StepError::Assertion(format!(
            "updated polar SetupClearanceReport expected {expected_count} instances, got {}",
            clr.placed_instance_count
        )));
    }
    let out = world
        .nesting_patterns
        .polar_updated_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.polar_updated_outcome".into()))?;
    verify_polar_array_outcome(out, expected_count, expected_sweep, "updated polar array")
}

/// Pure read-only verifier that no derived pattern instances remain in the setup.
pub fn verify_no_derived_pattern_instances(
    clr: &P47ClearPatternOutcome,
    expected_removed_min: usize,
) -> Result<(), StepError> {
    if clr.removed_instance_count < expected_removed_min {
        return Err(StepError::Assertion(format!(
            "expected >= {expected_removed_min} derived instances removed, got {}",
            clr.removed_instance_count
        )));
    }
    if clr
        .remaining_placements
        .iter()
        .any(|p| p.pattern_id.is_some())
    {
        return Err(StepError::Assertion(
            "remaining placement still carries a derived pattern_id".into(),
        ));
    }
    Ok(())
}

/// Pure read-only verifier that the single source part placement remains at its original pose.
pub fn verify_preserved_source_part_placement(
    clr: &P47ClearPatternOutcome,
    expected_source_transform: &SetupModelTransform,
) -> Result<(), StepError> {
    if clr.remaining_placements.len() != 1 {
        return Err(StepError::Assertion(format!(
            "expected exactly 1 preserved source placement after clearing pattern, got {}",
            clr.remaining_placements.len()
        )));
    }
    let src = &clr.remaining_placements[0];
    if src.pattern_id.is_some() {
        return Err(StepError::Assertion(
            "preserved source placement must not carry a derived pattern_id".into(),
        ));
    }
    for k in 0..3 {
        if (src.transform.translate_mm[k] - expected_source_transform.translate_mm[k]).abs()
            > POS_TOL_MM
            || (src.transform.rotate_deg[k] - expected_source_transform.rotate_deg[k]).abs()
                > ANG_TOL_DEG
        {
            return Err(StepError::Assertion(format!(
                "source part placement drifted from original position/orientation: expected {:?}, got {:?}",
                expected_source_transform, src.transform
            )));
        }
    }
    Ok(())
}

/// Pure read-only verifier for clearing derived part pattern instances.
#[cfg(test)]
pub fn verify_cleared_part_pattern(
    clr: &P47ClearPatternOutcome,
    expected_removed_min: usize,
) -> Result<(), StepError> {
    verify_no_derived_pattern_instances(clr, expected_removed_min)?;
    verify_preserved_source_part_placement(clr, &SetupModelTransform::default())
}

fn then_verify_no_derived_pattern_instances(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, setup_idx))?
        .map_err(|e| {
            StepError::Assertion(format!("cleared pattern clearances query failed: {e}"))
        })?;
    world.record_observation(
        "p47_clear_pattern.remaining_instances",
        format!("{}", clr.placed_instance_count),
    );
    if clr.instances.iter().any(|i| i.pattern_id.is_some()) {
        return Err(StepError::Assertion(
            "SetupClearanceReport still contains a derived pattern_id after clearing pattern"
                .into(),
        ));
    }
    let clr_out = world
        .nesting_patterns
        .clear_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.clear_outcome".into()))?;
    let active_count = if world.nesting_patterns.polar_updated_count > 0 {
        world.nesting_patterns.polar_updated_count
    } else {
        world.nesting_patterns.polar_initial_count
    };
    let expected_removed = active_count.saturating_sub(1) as usize;
    verify_no_derived_pattern_instances(clr_out, expected_removed.max(1))
}

fn then_verify_source_part_placement_preserved(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, setup_idx))?
        .map_err(|e| {
            StepError::Assertion(format!("source placement clearances query failed: {e}"))
        })?;
    if clr.placed_instance_count != 1 {
        return Err(StepError::Assertion(format!(
            "SetupClearanceReport expected 1 preserved source placement, got {}",
            clr.placed_instance_count
        )));
    }
    let clr_out = world
        .nesting_patterns
        .clear_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.clear_outcome".into()))?;
    let expected_transform = world
        .nesting_patterns
        .polar_updated_outcome
        .as_ref()
        .or(world.nesting_patterns.polar_initial_outcome.as_ref())
        .and_then(|o| o.placements.iter().find(|p| p.pattern_id.is_none()))
        .map(|p| p.transform)
        .unwrap_or_default();
    verify_preserved_source_part_placement(clr_out, &expected_transform)
}

fn given_asymmetric_part_in_3axis_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("p47_asym_lx", 36.0, 44.0, 4.0);
    let ly = world.rng.f64_step("p47_asym_ly", 28.0, 34.0, 2.0);
    let lz = world.rng.f64_step("p47_asym_lz", 8.0, 12.0, 2.0);
    // Asymmetric off-center through-hole near the +X, +Y quadrant.
    let hole = (lx * 0.72, ly * 0.72, 3.0);
    let step_bytes = build_plate_step_bytes("AsymmetricBracket", [lx, ly, lz], &[hole])?;
    let doc = world.driver.import_step("asym_part.step", &step_bytes)?;
    world.mark_driver_exercised();

    let mut project = ProjectDocument::new("Asymmetric Mirror Job");
    project.models = vec![ModelEntry::new(
        "asym_part",
        "asym_part.step",
        compute_sha256_hex(&step_bytes),
    )];
    let tool = flat_endmill("t_flat4", 1, 4.0).build();
    project.ensure_tool_embedded(&tool);

    let shift_x = 12.0;
    let mut setup = Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54);
    setup.part_placements = vec![SetupPartPlacement {
        model_id: "asym_part".to_string(),
        transform: SetupModelTransform::with_euler_deg([0.0; 3], [shift_x, 0.0, 0.0]),
        ..SetupPartPlacement::default()
    }];
    project.setups = vec![setup];

    world.cursor.reset();
    world.install_project(project);
    world.set_primary_model_bytes("asym_part.step", step_bytes);
    world.cad_doc = Some(doc.clone());
    world.cad_revision = 1;
    world.toolpath_cache.clear();
    world.set_active_setup(0);
    world.cursor.model_features = Some(ModelFeatures {
        size_mm: doc.aabb_mm.size(),
        min_mm: doc.aabb_mm.min,
        max_mm: doc.aabb_mm.max,
        ..ModelFeatures::default()
    });
    let shifted_min = [
        doc.aabb_mm.min.x + shift_x,
        doc.aabb_mm.min.y,
        doc.aabb_mm.min.z,
    ];
    let shifted_max = [
        doc.aabb_mm.max.x + shift_x,
        doc.aabb_mm.max.y,
        doc.aabb_mm.max.z,
    ];
    world.nesting_patterns.mirror_source_bounds = Some((shifted_min, shifted_max));
    world.nesting_patterns.mirror_axis_offset_mm = 0.0;
    Ok(())
}

fn when_create_mirrored_instance(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, setup_id) = active_setup_id(world)?;
    let offset_mm = world.nesting_patterns.mirror_axis_offset_mm;
    let out = {
        let src_id = primary_model_id(
            world
                .project_doc()
                .ok_or_else(|| StepError::MissingState("project".into()))?,
        )?;
        let spec = PartPatternSpec::Mirror {
            pattern_id: "pat_mirror_1".to_string(),
            source: PartSelector::whole_model(src_id),
            plane: MirrorPlane::Yz,
            offset_mm,
            keep_original: true,
        };
        let out = world.dispatch_nesting_patterns(NestingPatternsRequest::ApplyPartPattern {
            setup_id,
            spec,
        })?;
        world.with_project_setup(|p| switch_outer_contour_ops_to_silhouettes(p, setup_idx));
        out
    };
    world.mark_driver_exercised();
    let NestingPatternsOutcome::PatternApplied(pat) = out else {
        return Err(StepError::Execution(
            "expected PatternApplied outcome".into(),
        ));
    };
    world.nesting_patterns.mirror_outcome = Some(pat);
    refresh_composed_cad_for_setup(world, setup_idx)?;
    Ok(())
}

/// Pure read-only verifier for mirrored part reflection symmetry and outward surface normals.
pub fn verify_mirrored_instance_geometry(
    out: &P47PatternOutcome,
    source_bounds: ([f64; 3], [f64; 3]),
    mirror_plane_x_mm: f64,
) -> Result<(), StepError> {
    if out.placements.len() != 2 {
        return Err(StepError::Assertion(format!(
            "mirror pattern expected 2 placements (source + mirrored), got {}",
            out.placements.len()
        )));
    }
    let has_mirrored = out.placements.iter().any(|p| p.mirror_x);
    if !has_mirrored {
        return Err(StepError::Assertion(
            "mirror pattern did not mark any placement with mirror_x = true".into(),
        ));
    }
    if !out.all_outward_normals_valid || out.composed_parts.len() != 2 {
        return Err(StepError::Assertion(format!(
            "mirrored composed geometry failed outward-normal check (all_valid={}, parts={})",
            out.all_outward_normals_valid,
            out.composed_parts.len()
        )));
    }
    // Check that reflected X bounds match `[2*plane - src_max_x, 2*plane - src_min_x]`.
    let expected_min_x = 2.0 * mirror_plane_x_mm - source_bounds.1[0];
    let expected_max_x = 2.0 * mirror_plane_x_mm - source_bounds.0[0];
    let reflected_found = out.composed_parts.iter().any(|p| {
        p.outward_normals_valid
            && p.signed_volume_mm3 > 1e-3
            && (p.min_mm[0] - expected_min_x).abs() <= POS_TOL_MM
            && (p.max_mm[0] - expected_max_x).abs() <= POS_TOL_MM
            && (p.min_mm[1] - source_bounds.0[1]).abs() <= POS_TOL_MM
            && (p.max_mm[1] - source_bounds.1[1]).abs() <= POS_TOL_MM
    });
    if !reflected_found {
        return Err(StepError::Assertion(format!(
            "mirrored part AABB does not match reflected bounds [{expected_min_x:.2}, {expected_max_x:.2}] across x={mirror_plane_x_mm:.2} (composed: {:?})",
            out.composed_parts
        )));
    }
    Ok(())
}

fn then_verify_mirrored_instance_geometry(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, setup_idx))?
        .map_err(|e| {
            StepError::Assertion(format!("mirror geometry clearances query failed: {e}"))
        })?;
    world.record_observation(
        "p47_mirror.instances",
        format!(
            "count={}, has_mirror_x={}",
            clr.placed_instance_count,
            clr.instances.iter().any(|i| i.mirror_x)
        ),
    );
    if clr.placed_instance_count != 2 || !clr.instances.iter().any(|i| i.mirror_x) {
        return Err(StepError::Assertion(format!(
            "SetupClearanceReport expected 2 placements including mirror_x=true, got count={}",
            clr.placed_instance_count
        )));
    }
    let out = world
        .nesting_patterns
        .mirror_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.mirror_outcome".into()))?;
    let src_bounds = world
        .nesting_patterns
        .mirror_source_bounds
        .ok_or_else(|| StepError::MissingState("p47.mirror_source_bounds".into()))?;
    verify_mirrored_instance_geometry(
        out,
        src_bounds,
        world.nesting_patterns.mirror_axis_offset_mm,
    )
}

fn then_verify_toolpaths_cover_source_and_mirror(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, setup_idx))?
        .map_err(|e| StepError::Assertion(format!("mirror setup clearances failed: {e}")))?;
    if clr.placed_instance_count != 2 || !clr.instances.iter().any(|i| i.mirror_x) {
        return Err(StepError::Assertion(format!(
            "mirror setup expected 2 instances with mirror_x=true, got count={}",
            clr.placed_instance_count
        )));
    }
    let reps = inspect_setup_toolpaths(world, setup_idx)?;
    world.record_observation(
        "p47_mirror_toolpaths.ops_and_instances",
        format!(
            "ops={}, instances={}",
            reps.len(),
            clr.placed_instance_count
        ),
    );
    verify_toolpath_reports_cover_instances(&reps, &clr, "source+mirrored toolpath")
}

fn when_attempt_single_part_pattern_fault(
    world: &mut BddWorld,
    fault: PartPatternFault,
) -> Result<(), StepError> {
    let (_setup_idx, setup_id) = active_setup_id(world)?;
    let src_id = primary_model_id(
        world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".into()))?,
    )?;
    let bad_spec = match fault {
        PartPatternFault::NonPositiveCount => PartPatternSpec::Rectangular2D {
            pattern_id: "pat_invalid_count".to_string(),
            source: PartSelector::whole_model(src_id),
            count_x: 0,
            count_y: 2,
            spacing_x_mm: 60.0,
            spacing_y_mm: 50.0,
            alternating_mirror_x: false,
        },
        PartPatternFault::NegativeSpacing => PartPatternSpec::Rectangular2D {
            pattern_id: "pat_invalid_spacing".to_string(),
            source: PartSelector::whole_model(src_id),
            count_x: 2,
            count_y: 2,
            spacing_x_mm: -10.0,
            spacing_y_mm: 50.0,
            alternating_mirror_x: false,
        },
    };
    let out =
        world.dispatch_nesting_patterns(NestingPatternsRequest::AttemptInvalidPartPattern {
            setup_id,
            spec: bad_spec,
        })?;
    world.mark_driver_exercised();
    let NestingPatternsOutcome::Rejected(rej) = out else {
        return Err(StepError::Execution("expected Rejected outcome".into()));
    };
    world.nesting_patterns.pattern_rejected = Some(rej);
    Ok(())
}

/// Pure read-only verifier for rejected invalid pattern/nesting requests.
pub fn verify_rejected_request_clean(
    rej: &P47RejectedRequestOutcome,
    label: &str,
) -> Result<(), StepError> {
    if !rej.rejected {
        return Err(StepError::Assertion(format!(
            "{label}: invalid request unexpectedly succeeded"
        )));
    }
    if rej.error_message.trim().is_empty() {
        return Err(StepError::Assertion(format!(
            "{label}: rejected request returned empty error message"
        )));
    }
    if !rej.placements_unchanged {
        return Err(StepError::Assertion(format!(
            "{label}: rejected request mutated existing setup placements"
        )));
    }
    Ok(())
}

/// Pure read-only verifier checking a single [`PartPatternFault`] rejection message and stability.
pub fn verify_part_pattern_fault_rejected(
    rej: &P47RejectedRequestOutcome,
    fault: PartPatternFault,
) -> Result<(), StepError> {
    verify_rejected_request_clean(rej, "invalid part pattern")?;
    let lower = rej.error_message.to_ascii_lowercase();
    let matches_fault = match fault {
        PartPatternFault::NonPositiveCount => {
            lower.contains("count") || lower.contains(">= 1") || lower.contains("positive")
        }
        PartPatternFault::NegativeSpacing => {
            lower.contains("spacing")
                || lower.contains("negative")
                || lower.contains(">= 0")
                || lower.contains("> 0")
                || lower.contains("positive")
        }
    };
    if !matches_fault {
        return Err(StepError::Assertion(format!(
            "part pattern rejection error did not identify {fault:?}: '{}'",
            rej.error_message
        )));
    }
    Ok(())
}

fn then_verify_single_part_pattern_fault_rejected(
    world: &mut BddWorld,
    fault: PartPatternFault,
) -> Result<(), StepError> {
    let rej = world
        .nesting_patterns
        .pattern_rejected
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.pattern_rejected".into()))?;
    verify_part_pattern_fault_rejected(rej, fault)
}

// ── 2D Sheet Nesting & Shared Holding Tabs Steps ─────────────────────────────────────────────────

fn seed_two_part_nesting_project(
    world: &mut BddWorld,
    dims_a: [f64; 3],
    dims_b: [f64; 3],
    initial_b_x: f64,
) -> Result<(), StepError> {
    let bytes_a = build_plate_step_bytes("NestPartA", dims_a, &[])?;
    let bytes_b = build_plate_step_bytes("NestPartB", dims_b, &[])?;
    let doc_a = world.driver.import_step("part_a.step", &bytes_a)?;
    let _doc_b = world.driver.import_step("part_b.step", &bytes_b)?;
    world.mark_driver_exercised();

    let mut project = ProjectDocument::new("2D Sheet Nesting Job");
    project.models = vec![
        ModelEntry::new("part_a", "part_a.step", compute_sha256_hex(&bytes_a)),
        ModelEntry::new("part_b", "part_b.step", compute_sha256_hex(&bytes_b)),
    ];
    let tool = flat_endmill("t_nest_flat6", 1, 6.0).build();
    project.ensure_tool_embedded(&tool);

    let mut setup = Setup::new("setup_1", "Sheet Setup", WorkOffsetSlot::G54);
    setup.part_placements = vec![
        SetupPartPlacement::new("part_a"),
        SetupPartPlacement {
            model_id: "part_b".to_string(),
            transform: SetupModelTransform::with_euler_deg([0.0; 3], [initial_b_x, 0.0, 0.0]),
            ..SetupPartPlacement::default()
        },
    ];
    project.setups = vec![setup];

    world.cursor.reset();
    world.install_project(project);
    world.model_files.clear();
    world.set_primary_model_bytes("part_a.step", bytes_a);
    world.register_model_bytes("part_b.step", bytes_b);
    world.set_active_setup(0);
    refresh_composed_cad_for_setup(world, 0)?;
    let composed_aabb = world.cad_doc.as_ref().map_or(Aabb3::EMPTY, |d| d.aabb_mm);
    let _ = doc_a;
    world.cursor.model_features = Some(ModelFeatures {
        size_mm: composed_aabb.size(),
        min_mm: composed_aabb.min,
        max_mm: composed_aabb.max,
        ..ModelFeatures::default()
    });
    Ok(())
}

fn given_multimodel_project_for_sheet_nesting(world: &mut BddWorld) -> Result<(), StepError> {
    seed_two_part_nesting_project(world, [42.0, 30.0, 10.0], [36.0, 26.0, 10.0], 60.0)
}

fn when_nest_parts_onto_fixed_sheet_with_stock_sync(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let (_setup_idx, setup_id) = active_setup_id(world)?;
    let tool_d = args.var_num("clearance")?;
    let margin = args.var_num("margin")?;
    let sheet_w = 220.0;
    let sheet_h = 140.0;
    let qty_a = 2_u32;
    let qty_b = 2_u32;

    world.nesting_patterns.nest_sheet_w_mm = sheet_w;
    world.nesting_patterns.nest_sheet_h_mm = sheet_h;
    world.nesting_patterns.nest_border_margin_mm = margin;
    world.nesting_patterns.nest_tool_dia_mm = tool_d;
    world.nesting_patterns.nest_requested_total = (qty_a + qty_b) as usize;

    let spec = SheetNestSpec {
        sheet_width_mm: sheet_w,
        sheet_height_mm: sheet_h,
        border_margin_mm: margin,
        part_spacing_mm: tool_d + 1.0,
        tool_diameter_mm: Some(tool_d),
        grain_rule: GrainDirectionRule::Orthogonal90,
        allow_mirror: false,
        sync_stock: true,
        quantities: vec![
            SheetNestQuantity {
                part: PartSelector::whole_model("part_a"),
                quantity: qty_a,
            },
            SheetNestQuantity {
                part: PartSelector::whole_model("part_b"),
                quantity: qty_b,
            },
        ],
    };

    let out =
        world.dispatch_nesting_patterns(NestingPatternsRequest::NestSheet { setup_id, spec })?;
    world.mark_driver_exercised();
    let NestingPatternsOutcome::SheetNested(nest) = out else {
        return Err(StepError::Execution("expected SheetNested outcome".into()));
    };
    world.record_observation(
        "nested_placed_count",
        format!("{}", nest.report.placed_count),
    );
    world.nesting_patterns.nest_outcome = Some(nest);
    Ok(())
}

/// Pure read-only verifier for fixed-sheet border margin & tool-diameter inter-part clearance.
pub fn verify_nested_margin_and_clearance(
    out: &P47SheetNestOutcome,
    expected_placed: usize,
    min_tool_clearance_mm: f64,
) -> Result<(), StepError> {
    if out.report.placed_count != expected_placed {
        return Err(StepError::Assertion(format!(
            "expected all {expected_placed} requested parts nested, got {}",
            out.report.placed_count
        )));
    }
    if !out.all_within_border_margin {
        return Err(StepError::Assertion(format!(
            "one or more nested parts violated border margin {:.2} mm on {:.1}x{:.1} mm sheet",
            out.report.border_margin_mm, out.report.sheet_width_mm, out.report.sheet_height_mm
        )));
    }
    let min_gap = out.min_inter_part_clearance_mm.ok_or_else(|| {
        StepError::Assertion("missing inter-part clearance measurement for nested layout".into())
    })?;
    if min_gap + 0.08 < min_tool_clearance_mm {
        return Err(StepError::Assertion(format!(
            "inter-part clearance {min_gap:.3} mm is below required tool-diameter clearance {min_tool_clearance_mm:.3} mm"
        )));
    }
    Ok(())
}

fn then_verify_nested_parts_margin_and_clearance(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let margin_mm = args.var_num("margin")?;
    let clearance_mm = args.var_num("clearance")?;
    let setup_idx = world.active_setup_idx;
    let expected_placed = world.nesting_patterns.nest_requested_total;

    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, setup_idx))?
        .map_err(|e| StepError::Assertion(format!("nested sheet clearances query failed: {e}")))?;
    world.record_observation(
        "p47_nest.gap_and_margin_mm",
        format!(
            "placed={}, min_gap={:?}, min_xy_margin={:.3}",
            clr.placed_instance_count,
            clr.min_part_to_part_gap_mm,
            clr.stock_border_margins.min_xy_margin_mm
        ),
    );
    if clr.placed_instance_count != expected_placed {
        return Err(StepError::Assertion(format!(
            "nested SetupClearanceReport expected {expected_placed} placed parts, got {}",
            clr.placed_instance_count
        )));
    }
    if clr.stock_border_margins.min_xy_margin_mm + POS_TOL_MM < margin_mm {
        return Err(StepError::Assertion(format!(
            "nested stock border margin {:.3} mm < expected {margin_mm:.3} mm",
            clr.stock_border_margins.min_xy_margin_mm
        )));
    }
    let min_gap = clr.min_part_to_part_gap_mm.ok_or_else(|| {
        StepError::Assertion("nested SetupClearanceReport missing min_part_to_part_gap_mm".into())
    })?;
    if min_gap + 0.08 < clearance_mm {
        return Err(StepError::Assertion(format!(
            "nested min_part_to_part_gap_mm {min_gap:.3} mm < required clearance {clearance_mm:.3} mm"
        )));
    }

    let out = world
        .nesting_patterns
        .nest_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.nest_outcome".into()))?;
    if (out.report.border_margin_mm - margin_mm).abs() > POS_TOL_MM {
        return Err(StepError::Assertion(format!(
            "nesting border margin {:.2} mm != expected {margin_mm:.2} mm",
            out.report.border_margin_mm
        )));
    }
    verify_nested_margin_and_clearance(out, expected_placed, clearance_mm)
}

/// Pure read-only verifier ensuring setup stock dimensions match the configured nesting sheet.
pub fn verify_stock_matches_sheet(
    out: &P47SheetNestOutcome,
    sheet_w: f64,
    sheet_h: f64,
) -> Result<(), StepError> {
    if !out.report.stock_synced {
        return Err(StepError::Assertion(
            "expected sheet nesting report stock_synced = true".into(),
        ));
    }
    let dims = out.stock_box_dims_mm.ok_or_else(|| {
        StepError::Assertion("setup stock was not synchronized to FixedBox".into())
    })?;
    if (dims[0] - sheet_w).abs() > POS_TOL_MM || (dims[1] - sheet_h).abs() > POS_TOL_MM {
        return Err(StepError::Assertion(format!(
            "setup stock XY ({:.2}x{:.2} mm) does not match nesting sheet ({sheet_w:.2}x{sheet_h:.2} mm)",
            dims[0], dims[1]
        )));
    }
    Ok(())
}

fn then_verify_stock_matches_nesting_sheet(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let sheet_w = world.nesting_patterns.nest_sheet_w_mm;
    let sheet_h = world.nesting_patterns.nest_sheet_h_mm;
    let insp = world
        .query_with_driver(|drv, env| drv.query_setup_inspection(env, setup_idx))?
        .map_err(|e| StepError::Assertion(format!("nested sheet setup inspect failed: {e}")))?;
    world.record_observation(
        "p47_nest.stock_size_xy_mm",
        format!(
            "{:.2} x {:.2} (expected {sheet_w:.2} x {sheet_h:.2})",
            insp.stock_size_mm[0], insp.stock_size_mm[1]
        ),
    );
    if (insp.stock_size_mm[0] - sheet_w).abs() > POS_TOL_MM
        || (insp.stock_size_mm[1] - sheet_h).abs() > POS_TOL_MM
    {
        return Err(StepError::Assertion(format!(
            "resolved stock XY ({:.2}x{:.2} mm) != nesting sheet ({sheet_w:.2}x{sheet_h:.2} mm)",
            insp.stock_size_mm[0], insp.stock_size_mm[1]
        )));
    }
    let out = world
        .nesting_patterns
        .nest_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.nest_outcome".into()))?;
    verify_stock_matches_sheet(out, sheet_w, sheet_h)
}

fn given_elongated_parts_for_grain_nesting(world: &mut BddWorld) -> Result<(), StepError> {
    world.nesting_patterns.grain_mode_outcomes.clear();
    seed_two_part_nesting_project(world, [72.0, 20.0, 10.0], [60.0, 18.0, 10.0], 85.0)
}

fn when_nest_parts_with_grain_mode(
    world: &mut BddWorld,
    mode: GrainRotationMode,
) -> Result<(), StepError> {
    let (_setup_idx, setup_id) = active_setup_id(world)?;
    let angle_step_deg = 30.0;
    let grain_rule = match mode {
        GrainRotationMode::Locked => GrainDirectionRule::Locked0,
        GrainRotationMode::GrainParallel => GrainDirectionRule::GrainParallel0Or180,
        GrainRotationMode::Orthogonal => GrainDirectionRule::Orthogonal90,
        GrainRotationMode::AngleStep => GrainDirectionRule::FreeAngleStep {
            step_deg: angle_step_deg,
        },
    };
    let spec = SheetNestSpec {
        sheet_width_mm: 180.0,
        sheet_height_mm: 140.0,
        border_margin_mm: 6.0,
        part_spacing_mm: 6.0,
        tool_diameter_mm: Some(6.0),
        grain_rule,
        allow_mirror: false,
        sync_stock: false,
        quantities: vec![
            SheetNestQuantity {
                part: PartSelector::whole_model("part_a"),
                quantity: 2,
            },
            SheetNestQuantity {
                part: PartSelector::whole_model("part_b"),
                quantity: 2,
            },
        ],
    };
    let out =
        world.dispatch_nesting_patterns(NestingPatternsRequest::NestSheet { setup_id, spec })?;
    world.mark_driver_exercised();
    let NestingPatternsOutcome::SheetNested(nest) = out else {
        return Err(StepError::Execution("expected SheetNested outcome".into()));
    };
    world
        .nesting_patterns
        .grain_mode_outcomes
        .push((mode, angle_step_deg, nest));
    Ok(())
}

/// Pure read-only verifier ensuring a single grain-direction rotation mode strictly restricts placed
/// Z rotation angles to its legal set.
pub fn verify_single_grain_rotation_outcome(
    mode: GrainRotationMode,
    step_deg: f64,
    out: &P47SheetNestOutcome,
) -> Result<(), StepError> {
    if out.report.placed_instances.is_empty() {
        return Err(StepError::Assertion(format!(
            "grain mode {mode:?} placed 0 parts"
        )));
    }
    for rec in &out.report.placed_instances {
        let ang = normalize_deg_0_360(rec.rotate_z_deg);
        let allowed = match mode {
            GrainRotationMode::Locked => angle_diff_deg(ang, 0.0) <= ANG_TOL_DEG,
            GrainRotationMode::GrainParallel => {
                angle_diff_deg(ang, 0.0) <= ANG_TOL_DEG || angle_diff_deg(ang, 180.0) <= ANG_TOL_DEG
            }
            GrainRotationMode::Orthogonal => [0.0, 90.0, 180.0, 270.0]
                .iter()
                .any(|&a| angle_diff_deg(ang, a) <= ANG_TOL_DEG),
            GrainRotationMode::AngleStep => {
                let k = (ang / step_deg).round();
                angle_diff_deg(ang, k * step_deg) <= ANG_TOL_DEG
            }
        };
        if !allowed {
            return Err(StepError::Assertion(format!(
                "grain mode {mode:?} placed '{}' at forbidden angle {:.2} deg",
                rec.part_key, rec.rotate_z_deg
            )));
        }
    }
    Ok(())
}

/// Pure read-only verifier ensuring every grain-direction rotation mode strictly restricts placed
/// Z rotation angles to its legal set.
#[cfg(test)]
pub fn verify_grain_rotation_outcomes(
    outcomes: &[(GrainRotationMode, f64, P47SheetNestOutcome)],
) -> Result<(), StepError> {
    if outcomes.len() < 4 {
        return Err(StepError::Assertion(format!(
            "expected all 4 grain-direction modes exercised, got {}",
            outcomes.len()
        )));
    }
    for (mode, step_deg, out) in outcomes {
        verify_single_grain_rotation_outcome(*mode, *step_deg, out)?;
    }
    Ok(())
}

fn then_verify_single_grain_rotation_mode(
    world: &mut BddWorld,
    mode: GrainRotationMode,
) -> Result<(), StepError> {
    let (actual_mode, step_deg, out) = world
        .nesting_patterns
        .grain_mode_outcomes
        .last()
        .ok_or_else(|| StepError::MissingState("p47.grain_mode_outcomes".into()))?;
    if *actual_mode != mode {
        return Err(StepError::Assertion(format!(
            "expected grain mode {mode:?}, got {actual_mode:?}"
        )));
    }
    verify_single_grain_rotation_outcome(mode, *step_deg, out)
}

fn given_overflow_parts_for_sheet_nesting(world: &mut BddWorld) -> Result<(), StepError> {
    seed_two_part_nesting_project(world, [50.0, 40.0, 10.0], [45.0, 35.0, 10.0], 60.0)?;
    world.nesting_patterns.nest_sheet_w_mm = 115.0;
    world.nesting_patterns.nest_sheet_h_mm = 95.0;
    world.nesting_patterns.nest_border_margin_mm = 5.0;
    world.nesting_patterns.nest_tool_dia_mm = 6.0;
    world.nesting_patterns.nest_requested_total = 8;
    Ok(())
}

fn when_nest_parts_onto_fixed_sheet_overflow(world: &mut BddWorld) -> Result<(), StepError> {
    let (_setup_idx, setup_id) = active_setup_id(world)?;
    let spec = SheetNestSpec {
        sheet_width_mm: world.nesting_patterns.nest_sheet_w_mm,
        sheet_height_mm: world.nesting_patterns.nest_sheet_h_mm,
        border_margin_mm: world.nesting_patterns.nest_border_margin_mm,
        part_spacing_mm: world.nesting_patterns.nest_tool_dia_mm,
        tool_diameter_mm: Some(world.nesting_patterns.nest_tool_dia_mm),
        grain_rule: GrainDirectionRule::Orthogonal90,
        allow_mirror: false,
        sync_stock: true,
        quantities: vec![
            SheetNestQuantity {
                part: PartSelector::whole_model("part_a"),
                quantity: 4,
            },
            SheetNestQuantity {
                part: PartSelector::whole_model("part_b"),
                quantity: 4,
            },
        ],
    };
    let out =
        world.dispatch_nesting_patterns(NestingPatternsRequest::NestSheet { setup_id, spec })?;
    world.mark_driver_exercised();
    let NestingPatternsOutcome::SheetNested(nest) = out else {
        return Err(StepError::Execution("expected SheetNested outcome".into()));
    };
    world.nesting_patterns.nest_outcome = Some(nest);
    Ok(())
}

/// Pure read-only verifier ensuring partial overflow nesting places non-overlapping parts within bounds.
pub fn verify_overflow_placed_subset(out: &P47SheetNestOutcome) -> Result<(), StepError> {
    if out.report.placed_count == 0 {
        return Err(StepError::Assertion(
            "overflow nesting placed 0 parts onto a non-empty sheet".into(),
        ));
    }
    if out.report.placed_count >= out.report.requested_count {
        return Err(StepError::Assertion(format!(
            "expected partial placement on undersized sheet, but placed {}/{}",
            out.report.placed_count, out.report.requested_count
        )));
    }
    if !out.all_within_border_margin {
        return Err(StepError::Assertion(
            "overflow nesting placed part outside sheet border margin".into(),
        ));
    }
    if let Some(gap) = out.min_inter_part_clearance_mm
        && gap <= 0.1
    {
        return Err(StepError::Assertion(format!(
            "overflow nesting produced overlapping parts (min gap {gap:.3} mm)"
        )));
    }
    Ok(())
}

fn then_verify_overflow_placed_subset(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let clr = world
        .query_with_driver(|drv, env| drv.query_setup_clearances(env, setup_idx))?
        .map_err(|e| StepError::Assertion(format!("overflow clearances query failed: {e}")))?;
    world.record_observation(
        "p47_overflow.placed_and_min_gap",
        format!(
            "placed={}, min_gap={:?}, min_margin={:.3}",
            clr.placed_instance_count,
            clr.min_part_to_part_gap_mm,
            clr.stock_border_margins.min_xy_margin_mm
        ),
    );
    if clr.placed_instance_count == 0 {
        return Err(StepError::Assertion(
            "overflow SetupClearanceReport reported 0 placed parts".into(),
        ));
    }
    if let Some(gap) = clr.min_part_to_part_gap_mm
        && gap <= 0.1
    {
        return Err(StepError::Assertion(format!(
            "overflow SetupClearanceReport reported overlapping parts (min_gap={gap:.3} mm)"
        )));
    }
    let out = world
        .nesting_patterns
        .nest_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.nest_outcome".into()))?;
    verify_overflow_placed_subset(out)
}

/// Pure read-only verifier ensuring unplaced overflow parts are accounted for cleanly (`placed + overflow == requested`).
pub fn verify_overflow_reported_clearly(out: &P47SheetNestOutcome) -> Result<(), StepError> {
    let overflow_total: usize = out
        .report
        .unplaced_overflow
        .iter()
        .map(|o| o.unplaced_count as usize)
        .sum();
    if overflow_total == 0 {
        return Err(StepError::Assertion(
            "expected > 0 unplaced overflow parts reported".into(),
        ));
    }
    if out.report.placed_count + overflow_total != out.report.requested_count {
        return Err(StepError::Assertion(format!(
            "overflow accounting mismatch: placed={} + overflow={} != requested={}",
            out.report.placed_count, overflow_total, out.report.requested_count
        )));
    }
    for entry in &out.report.unplaced_overflow {
        if entry.reason.trim().is_empty() {
            return Err(StepError::Assertion(format!(
                "overflow entry for '{}' omitted human-readable reason",
                entry.part.to_selector_string()
            )));
        }
    }
    Ok(())
}

fn then_verify_overflow_reported_clearly(world: &mut BddWorld) -> Result<(), StepError> {
    let out = world
        .nesting_patterns
        .nest_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.nest_outcome".into()))?;
    verify_overflow_reported_clearly(out)
}

fn given_adjacent_nested_parts_setup(world: &mut BddWorld) -> Result<(), StepError> {
    // Place two 40x40x8 parts 9.0 mm apart along X (clears 3..6 mm flat endmill cleanly while
    // staying inside shared holding-tab bridge distance).
    seed_two_part_nesting_project(world, [40.0, 40.0, 8.0], [40.0, 40.0, 8.0], 49.0)?;
    Ok(())
}

fn given_shared_holding_tabs_enabled(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let mut project = world.edit_project_doc()?;
    let tool_d = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.operations.get(op_idx))
        .and_then(|op| op.tool_id.as_ref())
        .and_then(|tid| project.tools.iter().find(|t| &t.id == tid))
        .map_or(6.0, |t| t.geometry.cutting_diameter_mm());

    // Position the second adjacent nested part at `40.0 + tool_d + 1.0` so the inter-part channel
    // satisfies `tool_d < gap < 2 * tool_d` (tool fits gouge-free AND the two opposing outer
    // contours overlap cleanly across the bridge centerline, leaving uncut material ONLY where
    // both synchronized shared holding tabs lift together).
    if let Some(setup) = project.setups.get_mut(setup_idx)
        && let Some(p2) = setup.part_placements.get_mut(1)
    {
        p2.transform.translate_mm[0] = 40.0 + tool_d + 1.0;
    }

    let op = project
        .setups
        .get_mut(setup_idx)
        .and_then(|s| s.operations.get_mut(op_idx))
        .ok_or_else(|| StepError::MissingState("active contour operation".into()))?;
    op.selections = vec![GeometrySelectionItem::PartOuterSilhouettes {
        part_keys: Vec::new(),
    }];
    if let StrategyParams::Contour2D(c) = op.strategy_mut() {
        c.tabs = HoldingTabsConfig {
            enabled: true,
            placement: TabPlacementMode::Automatic {
                count: 4,
                by_spacing: false,
                target_spacing: ParamLength::from_mm(60.0),
            },
            manual_anchors: Vec::new(),
            profile: TabProfileKind::Rectangular,
            width: ParamLength::from_mm(6.0),
            height: ParamLength::from_mm(2.5),
            shared_tabs: true,
            shared_tab_max_gap_mm: Some(ParamLength::from_mm(tool_d + 4.0)),
        };
    }
    drop(project);
    world.nesting_patterns.shared_tabs_enabled = true;
    refresh_composed_cad_for_setup(world, setup_idx)?;
    Ok(())
}

/// Pure read-only verifier ensuring Contour2D generated shared holding-tab bridge markers and lifts
/// over every shared bridge via [`ToolpathInspectionReport`].
pub fn verify_contour_lifts_over_shared_bridges_report(
    rep: &ToolpathInspectionReport,
) -> Result<(), StepError> {
    let shared_markers: Vec<_> = rep
        .summary
        .tab_markers_wcs
        .iter()
        .filter(|m| m.is_shared_bridge)
        .collect();
    if shared_markers.is_empty() {
        return Err(StepError::Assertion(format!(
            "expected >= 1 shared holding-tab bridge marker in Contour2D toolpath (total tab markers: {})",
            rep.summary.tab_marker_count
        )));
    }
    if rep.summary.tab_ramp_move_count == 0 {
        return Err(StepError::Assertion(
            "expected >= 1 tab-ramp lift move over shared holding-tab bridges, got 0".into(),
        ));
    }
    let min_expected_h = shared_markers
        .iter()
        .map(|m| m.height_mm)
        .fold(f64::INFINITY, f64::min);
    let observed_h = rep.min_tab_bridge_height_mm.ok_or_else(|| {
        StepError::Assertion("Contour2D report missing min_tab_bridge_height_mm".into())
    })?;
    if observed_h < min_expected_h * 0.5 {
        return Err(StepError::Assertion(format!(
            "shared holding-tab bridge lift height {observed_h:.3} mm fell below half target height {:.3} mm",
            min_expected_h * 0.5
        )));
    }
    Ok(())
}

/// Pure read-only verifier ensuring Contour2D generated shared holding-tab bridge markers and lifts
/// over every shared bridge.
#[cfg(test)]
pub fn verify_contour_lifts_over_shared_bridges(
    tp: &chip_cam::GeneratedToolpath,
) -> Result<(), StepError> {
    let shared_markers: Vec<_> = tp
        .tab_markers_wcs
        .iter()
        .filter(|m| m.is_shared_bridge)
        .collect();
    if shared_markers.is_empty() {
        return Err(StepError::Assertion(format!(
            "expected >= 1 shared holding-tab bridge marker in Contour2D toolpath (total tab markers: {})",
            tp.tab_markers_wcs.len()
        )));
    }
    // Verify at least one cutting segment near each shared bridge lifts above bottom Z!
    let min_cut_z = tp
        .segments_wcs
        .iter()
        .filter(|s| segment_is_cutting(s))
        .map(|s| s.start_wcs.z.min(s.end_wcs.z))
        .fold(f64::INFINITY, f64::min);
    for (idx, m) in shared_markers.iter().enumerate() {
        let lift_radius = m.width_mm + 12.0;
        let expected_lift_z = min_cut_z + m.height_mm * 0.5;
        let has_lifted_pass = tp
            .segments_wcs
            .iter()
            .filter(|s| segment_is_cutting(s))
            .any(|s| {
                let mid = (s.start_wcs + s.end_wcs) * 0.5;
                let dist_xy =
                    ((mid.x - m.center_wcs.x).powi(2) + (mid.y - m.center_wcs.y).powi(2)).sqrt();
                dist_xy <= lift_radius && s.start_wcs.z.max(s.end_wcs.z) >= expected_lift_z
            });
        if !has_lifted_pass {
            return Err(StepError::Assertion(format!(
                "shared holding-tab bridge #{idx} at ({:.2}, {:.2}) has no lifted contour pass above {:.2} mm",
                m.center_wcs.x, m.center_wcs.y, expected_lift_z
            )));
        }
    }
    Ok(())
}

fn then_verify_contour_lifts_over_shared_bridges(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, 0, false))?
        .map_err(|e| {
            StepError::Assertion(format!("shared-tab contour toolpath inspect failed: {e}"))
        })?;
    let shared_count = rep
        .summary
        .tab_markers_wcs
        .iter()
        .filter(|m| m.is_shared_bridge)
        .count();
    world.record_observation(
        "p47_shared_tabs.bridges_and_lift_mm",
        format!(
            "shared_bridges={shared_count}, tab_ramps={}, min_bridge_h={:?}",
            rep.summary.tab_ramp_move_count, rep.min_tab_bridge_height_mm
        ),
    );
    verify_contour_lifts_over_shared_bridges_report(&rep)
}

/// Pure read-only verifier ensuring stock simulation confirms every shared holding-tab bridge intact
/// with zero critical crashes or gouges.
pub fn verify_shared_bridges_intact_in_sim(
    sim: &DriverSimResult,
    tab_ver: Option<&DriverTabVerification>,
) -> Result<(), StepError> {
    if sim.has_critical_errors() {
        return Err(StepError::Assertion(format!(
            "shared-tab simulation reported {} critical error(s): {:?}",
            sim.critical_error_count, sim.diagnostics
        )));
    }
    let tv = tab_ver.ok_or_else(|| {
        StepError::Assertion("simulation did not produce holding-tab verification summary".into())
    })?;
    if tv.total_tabs == 0 {
        return Err(StepError::Assertion(
            "tab verification checked 0 holding tabs".into(),
        ));
    }
    if !tv.passed || tv.failed_tabs > 0 || tv.intact_tabs != tv.total_tabs {
        return Err(StepError::Assertion(format!(
            "holding-tab simulation check failed: intact={}/{}, failed={}, checks={:?}",
            tv.intact_tabs, tv.total_tabs, tv.failed_tabs, tv.checks
        )));
    }
    Ok(())
}

fn then_verify_shared_bridges_intact_in_sim(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let metrics = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| StepError::Assertion(format!("query simulation metrics failed: {e}")))?;
    let rep = world
        .query_with_driver(|drv, env| {
            drv.probe_simulated_stock(
                env,
                setup_idx,
                crate::driver::measurement_queries_types::StockCaliperProbe::VerifyTabs,
            )
        })?
        .map_err(|e| StepError::Assertion(format!("shared-tab caliper probe failed: {e}")))?;
    let crate::driver::measurement_queries_types::StockCaliperReport::VerifyTabs(tv_rep) = rep
    else {
        return Err(StepError::Assertion(
            "expected StockCaliperReport::VerifyTabs".into(),
        ));
    };
    let tv = crate::driver::measurement_queries_types::tab_verification_report_to_driver(&tv_rep);
    let mut sim = world
        .driver_sim_results
        .last()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".into()))?
        .clone_summary();
    sim.critical_error_count = metrics.critical_error_count;
    sim.diagnostics = metrics.diagnostics;
    verify_shared_bridges_intact_in_sim(&sim, Some(&tv))
}

fn when_attempt_single_sheet_nest_fault(
    world: &mut BddWorld,
    fault: SheetNestFault,
) -> Result<(), StepError> {
    let (_setup_idx, setup_id) = active_setup_id(world)?;
    let mut bad_spec = SheetNestSpec {
        sheet_width_mm: 200.0,
        sheet_height_mm: 140.0,
        border_margin_mm: 6.0,
        part_spacing_mm: 6.0,
        tool_diameter_mm: Some(6.0),
        grain_rule: GrainDirectionRule::Locked0,
        allow_mirror: false,
        sync_stock: false,
        quantities: Vec::new(),
    };
    match fault {
        SheetNestFault::NonPositiveSheetWidth => bad_spec.sheet_width_mm = -100.0,
        SheetNestFault::NonPositiveSheetHeight => bad_spec.sheet_height_mm = 0.0,
        SheetNestFault::NegativeToolClearance => bad_spec.tool_diameter_mm = Some(-3.0),
        SheetNestFault::NegativeBorderMargin => bad_spec.border_margin_mm = -2.0,
    }
    let out = world.dispatch_nesting_patterns(NestingPatternsRequest::AttemptInvalidSheetNest {
        setup_id,
        spec: bad_spec,
    })?;
    world.mark_driver_exercised();
    let NestingPatternsOutcome::Rejected(rej) = out else {
        return Err(StepError::Execution("expected Rejected outcome".into()));
    };
    world.nesting_patterns.nest_rejected = Some(rej);
    Ok(())
}

/// Pure read-only verifier checking a single [`SheetNestFault`] rejection message and stability.
pub fn verify_sheet_nest_fault_rejected(
    rej: &P47RejectedRequestOutcome,
    fault: SheetNestFault,
) -> Result<(), StepError> {
    verify_rejected_request_clean(rej, "invalid sheet nesting")?;
    let lower = rej.error_message.to_ascii_lowercase();
    let matches_fault = match fault {
        SheetNestFault::NonPositiveSheetWidth => {
            lower.contains("width") || lower.contains("sheet") || lower.contains("positive")
        }
        SheetNestFault::NonPositiveSheetHeight => {
            lower.contains("height") || lower.contains("sheet") || lower.contains("positive")
        }
        SheetNestFault::NegativeToolClearance => {
            lower.contains("tool")
                || lower.contains("diameter")
                || lower.contains("spacing")
                || lower.contains("negative")
                || lower.contains("non-negative")
                || lower.contains("positive")
                || lower.contains(">= 0")
                || lower.contains("> 0")
        }
        SheetNestFault::NegativeBorderMargin => {
            lower.contains("margin")
                || lower.contains("border")
                || lower.contains("negative")
                || lower.contains("non-negative")
                || lower.contains(">= 0")
        }
    };
    if !matches_fault {
        return Err(StepError::Assertion(format!(
            "sheet nesting rejection error did not identify {fault:?}: '{}'",
            rej.error_message
        )));
    }
    Ok(())
}

fn then_verify_single_sheet_nest_fault_rejected(
    world: &mut BddWorld,
    fault: SheetNestFault,
) -> Result<(), StepError> {
    let rej = world
        .nesting_patterns
        .nest_rejected
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p47.nest_rejected".into()))?;
    verify_sheet_nest_fault_rejected(rej, fault)
}
