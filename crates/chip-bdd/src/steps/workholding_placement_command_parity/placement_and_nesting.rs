//! D5 Part Placement, Model Pose, Arrange/Align, Pattern, and Sheet Nesting command parity BDD
//! steps (`behavior/setups/part_placement_and_nesting_command_parity.feature`).

use std::collections::{BTreeMap, HashSet};

use chip_cad::{CadDocument, ModelTransform};
use chip_cam::{
    FixedBoxXyAlign, FixedBoxZAlign, GrainDirectionRule, PartSelector, SheetNestQuantity,
    SheetNestSpec, StockConfig,
};
use chip_math::{Aabb3, ParamLength};
use chip_project::{ModelEntry, ProjectCommand, ProjectDocument, compute_sha256_hex};

use crate::{
    builders::{
        geometry::build_parametric_plate_step,
        world_context::{ContextSetupKind, ContextStockPreset, add_contextual_setup},
    },
    context::SetupTag,
    driver::{
        load_part_cads_from_files,
        workholding_placement_commands_types::{
            P56PlacementFaultObs, WorkholdingPlacementCommandOutcome,
            WorkholdingPlacementCommandRequest,
        },
    },
    registry::{StepError, StepRegistry},
    steps::params::PlacementFault,
    template::StepArgs,
    world::BddWorld,
};

const TOL_MM: f64 = 1e-3;

/// Registers all D5 Part Placement, Pose, Pattern, & Sheet Nesting parity steps.
pub fn register(reg: &mut StepRegistry) {
    // Given
    reg.given(
        "a multi-part project with 2 prismatic-block 3D models",
        given_multipart_2_blocks,
    );
    reg.given(
        "a multi-part project with 2 prismatic-block 3D models at staggered Y offsets",
        given_multipart_2_blocks_staggered_y,
    );
    reg.given(
        "the setup parts have been nested onto a sheet",
        given_setup_parts_nested_onto_sheet,
    );
    reg.given_template(
        "a 3-axis setup with sheet stock large enough for {copy_count:VarInt} nested copies",
        given_sheet_stock_for_nested_copies,
    );
    reg.given(
        "a 4-quadrant XY mirror pattern has been applied to the active setup",
        given_mirror_xy_pattern_applied,
    );

    // When
    reg.when_template(
        "I set the upstream part placement to X-mirrored with {shift_x:VarNum} mm X shift and {shift_y:VarNum} mm Y shift",
        when_set_upstream_part_mirrored,
    );
    reg.when_template(
        "I update the upstream setup model pose translation by {pose_x:VarNum} mm in X and {pose_y:VarNum} mm in Y",
        when_update_upstream_model_pose,
    );
    reg.when_template(
        "I arrange the setup parts in a grid with {part_gap:VarNum} mm inter-part spacing",
        when_arrange_parts_grid,
    );
    reg.when(
        "I align the setup parts to their shared minimum Y edge",
        when_align_parts_min_y,
    );
    reg.when_template(
        "I apply a 4-quadrant XY mirror pattern with {mirror_gap:VarNum} mm mirror spacing",
        when_apply_mirror_xy_pattern,
    );
    reg.when(
        "I clear all part patterns and sheet nesting metadata from the active setup",
        when_clear_patterns_and_sheet_nest,
    );
    reg.when_template(
        "I nest {copy_count:VarInt} copies of the part onto the sheet with {nest_gap:VarNum} mm inter-part spacing",
        when_nest_copies_onto_sheet,
    );
    reg.when_param(
        "I submit an invalid {fault:PlacementFault} part placement or nesting request",
        when_submit_invalid_placement_fault,
    );

    // Then
    reg.then_template(
        "the upstream part placement has X mirroring enabled with {shift_x:VarNum} mm X shift and {shift_y:VarNum} mm Y shift",
        then_upstream_part_mirrored_shift,
    );
    reg.then(
        "the mirrored part bounds reflect the mirrored placement",
        then_mirrored_part_bounds_match,
    );
    reg.then_template(
        "the upstream setup model pose translation equals {pose_x:VarNum} mm in X and {pose_y:VarNum} mm in Y",
        then_upstream_model_pose_equals,
    );
    reg.then_template(
        "the arranged parts have non-overlapping footprints separated by at least {part_gap:VarNum} mm",
        then_arranged_parts_non_overlapping_gap,
    );
    reg.then(
        "every included part shares the same minimum Y boundary coordinate",
        then_all_parts_share_min_y,
    );
    reg.then(
        "the active setup contains 4 part placement instances with mirrored orientations",
        then_4_mirrored_quadrant_instances,
    );
    reg.then_template(
        "the active setup contains {count:usize} part pattern(s)",
        then_active_setup_pattern_count,
    );
    reg.then(
        "the active setup has no recorded sheet nesting summary",
        then_no_sheet_nesting_summary,
    );
    reg.then_template(
        "the active setup contains {copy_count:VarInt} nested part placements inside the sheet boundary",
        then_nested_placements_inside_sheet,
    );
    reg.then(
        "the active setup records a sheet nesting summary",
        then_has_sheet_nesting_summary,
    );
    reg.then_param(
        "the part placement request is rejected with a {fault:PlacementFault} error",
        then_placement_fault_rejected,
    );
    reg.then(
        "the active setup part placements remain unchanged",
        then_active_setup_placements_unchanged,
    );
    reg.then_template(
        "the active setup contains {count:usize} part placement instance(s)",
        then_active_setup_placement_count,
    );
}

// ── Given ────────────────────────────────────────────────────────────────────────────────────────

fn build_two_block_project(world: &mut BddWorld, stagger_y_mm: f64) -> Result<(), StepError> {
    world.reset_contextual_project();
    let lx = world.rng.f64_step("p56_part_lx_mm", 32.0, 44.0, 2.0);
    let ly = world.rng.f64_step("p56_part_ly_mm", 22.0, 30.0, 2.0);
    let lz = world.rng.f64_step("p56_part_lz_mm", 10.0, 14.0, 2.0);
    let step_a = build_parametric_plate_step("part_a.step", [lx, ly, lz], 0.0, &[], &[], false)?;
    let step_b = build_parametric_plate_step("part_b.step", [lx, ly, lz], 0.0, &[], &[], false)?;
    let bytes_a = step_a.into_bytes();
    let bytes_b = step_b.into_bytes();
    let doc_a = chip_cad::load_model_bytes_cad_doc("part_a.step", &bytes_a, None)
        .map_err(|e| StepError::Execution(format!("load part_a.step: {e}")))?;
    let sha_a = compute_sha256_hex(&bytes_a);
    let sha_b = compute_sha256_hex(&bytes_b);

    let mut project = ProjectDocument::new("P56 Multi-Part Project");
    project.setups.clear();
    let entry_a = ModelEntry::new("model_1", "part_a.step", &sha_a);
    let mut entry_b = ModelEntry::new("model_2", "part_b.step", &sha_b);
    entry_b.transform = ModelTransform {
        translate_mm: [lx + 16.0, stagger_y_mm, 0.0],
        ..ModelTransform::IDENTITY
    };
    project.models = vec![entry_a, entry_b];

    world.install_project(project);
    world.cad_doc = Some(doc_a);
    world.model_files.clear();
    world.set_primary_model_bytes("part_a.step", bytes_a);
    world.register_model_bytes("part_b.step", bytes_b);
    world
        .workholding_placement_commands
        .expected_part_size_xy_mm = Some([lx, ly]);
    Ok(())
}

fn given_multipart_2_blocks(world: &mut BddWorld) -> Result<(), StepError> {
    build_two_block_project(world, 0.0)
}

fn given_multipart_2_blocks_staggered_y(world: &mut BddWorld) -> Result<(), StepError> {
    let stagger = world.rng.f64_step("p56_stagger_y_mm", 12.0, 28.0, 2.0);
    build_two_block_project(world, stagger)
}

fn given_setup_parts_nested_onto_sheet(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let model_id = primary_part_model_id(world)?;
    let (pw, ph) = part_xy_size_mm(world);
    let sheet_w = (pw * 2.0 + 40.0).max(200.0);
    let sheet_h = (ph + 40.0).max(120.0);
    let spec = SheetNestSpec {
        sheet_width_mm: sheet_w,
        sheet_height_mm: sheet_h,
        border_margin_mm: 5.0,
        part_spacing_mm: 6.0,
        tool_diameter_mm: None,
        grain_rule: GrainDirectionRule::Locked0,
        allow_mirror: false,
        sync_stock: true,
        quantities: vec![SheetNestQuantity {
            part: PartSelector::whole_model(model_id),
            quantity: 2,
        }],
    };
    let _ = world.execute_project_command_with_context(ProjectCommand::NestSetupSheet {
        setup_idx,
        spec: Box::new(spec),
    })?;
    world.workholding_placement_commands.sheet_width_mm = Some(sheet_w);
    world.workholding_placement_commands.sheet_height_mm = Some(sheet_h);
    Ok(())
}

fn given_sheet_stock_for_nested_copies(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let copies = args.var_int("copy_count")? as usize;
    let setup_idx = add_contextual_setup(
        world,
        ContextSetupKind::ThreeAxis,
        ContextStockPreset::RectangularBox,
        Some(SetupTag::Primary),
    )?;
    let (pw, ph) = part_xy_size_mm(world);
    let sheet_w = ((pw + 15.0) * (copies as f64) + 30.0).ceil();
    let sheet_h = (ph * 2.0 + 40.0).ceil();
    let stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(sheet_w),
        depth_y: ParamLength::from_mm(sheet_h),
        height_z: ParamLength::from_mm(20.0),
        xy_align: FixedBoxXyAlign::OffsetFromFrontLeft {
            dx: ParamLength::from_mm(0.0),
            dy: ParamLength::from_mm(0.0),
        },
        z_align: FixedBoxZAlign::OffsetFromBottom {
            bottom_allowance: ParamLength::from_mm(0.0),
        },
    };
    let _ = world.execute_project_command(ProjectCommand::ConfigureSetupStock {
        setup_idx,
        stock: Some(stock),
        stock_transform: None,
    })?;
    world.set_active_setup(setup_idx);
    world.workholding_placement_commands.sheet_width_mm = Some(sheet_w);
    world.workholding_placement_commands.sheet_height_mm = Some(sheet_h);
    world.record_observation("sheet_size_mm", format!("{sheet_w:.1}x{sheet_h:.1}"));
    Ok(())
}

fn given_mirror_xy_pattern_applied(world: &mut BddWorld) -> Result<(), StepError> {
    world.prefix_cache_eligible = false;
    let setup_idx = world.active_setup_idx;
    let model_id = primary_part_model_id(world)?;
    let _ = world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::ApplyMirrorXyPattern {
            setup_idx,
            model_id,
            mirror_gap_mm: 6.0,
        },
    )?;
    world.workholding_placement_commands.has_pending_undo = true;
    Ok(())
}

fn primary_part_model_id(world: &BddWorld) -> Result<String, StepError> {
    world
        .project_doc()
        .and_then(|p| p.primary_part_model())
        .map(|m| m.id.clone())
        .ok_or_else(|| StepError::MissingState("primary part model".to_string()))
}

fn part_xy_size_mm(world: &BddWorld) -> (f64, f64) {
    if let Some([lx, ly]) = world
        .workholding_placement_commands
        .expected_part_size_xy_mm
    {
        return (lx, ly);
    }
    if let Some(ref doc) = world.cad_doc {
        let bb = doc.aabb_mm;
        if bb.is_valid() {
            let sz = bb.size();
            return (sz.x.max(20.0), sz.y.max(20.0));
        }
    }
    (60.0, 40.0)
}

fn load_world_part_cads(world: &BddWorld) -> Result<BTreeMap<String, CadDocument>, StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    if !world.model_files.is_empty()
        && let Ok(map) = load_part_cads_from_files(project, &world.model_files)
        && !map.is_empty()
    {
        return Ok(map);
    }
    let mut map = BTreeMap::new();
    if let Some(ref doc) = world.cad_doc {
        let mid = primary_part_model_id(world)?;
        map.insert(mid, doc.clone());
    }
    Ok(map)
}

// ── When ─────────────────────────────────────────────────────────────────────────────────────────

fn when_set_upstream_part_mirrored(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let shift_x = args.var_num("shift_x")?;
    let shift_y = args.var_num("shift_y")?;
    let model_id = primary_part_model_id(world)?;
    match world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::SetMirroredPartPlacement {
            setup_idx: 0,
            model_id,
            shift_x_mm: shift_x,
            shift_y_mm: shift_y,
        },
    )? {
        WorkholdingPlacementCommandOutcome::MirroredPartPlaced {
            posed_aabb_min_mm,
            posed_aabb_max_mm,
        } => {
            world.workholding_placement_commands.mirrored_aabb_min_mm = posed_aabb_min_mm;
            world.workholding_placement_commands.mirrored_aabb_max_mm = posed_aabb_max_mm;
            world.record_observation(
                "mirrored_part_pose",
                format!("shift=({shift_x:.3}, {shift_y:.3})"),
            );
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected SetMirroredPartPlacement outcome: {other:?}"
        ))),
    }
}

fn when_update_upstream_model_pose(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let pose_x = args.var_num("pose_x")?;
    let pose_y = args.var_num("pose_y")?;
    let _ = world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::SetSetupModelPoseTranslation {
            setup_idx: 0,
            pose_x_mm: pose_x,
            pose_y_mm: pose_y,
        },
    )?;
    world.record_observation("model_pose", format!("({pose_x:.3}, {pose_y:.3})"));
    Ok(())
}

fn when_arrange_parts_grid(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let gap = args.var_num("part_gap")?;
    let (pw, _ph) = part_xy_size_mm(world);
    let max_row_width_mm = pw * 3.0 + gap * 3.0 + 20.0;
    let setup_idx = world.active_setup_idx;
    let _ = world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::ArrangePartsInGrid {
            setup_idx,
            gap_mm: gap,
            max_row_width_mm,
        },
    )?;
    world.record_observation("arranged_gap_mm", format!("{gap:.3}"));
    Ok(())
}

fn when_align_parts_min_y(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let _ = world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::AlignPartsMinY { setup_idx },
    )?;
    Ok(())
}

fn when_apply_mirror_xy_pattern(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let gap = args.var_num("mirror_gap")?;
    let setup_idx = world.active_setup_idx;
    let model_id = primary_part_model_id(world)?;
    let _ = world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::ApplyMirrorXyPattern {
            setup_idx,
            model_id,
            mirror_gap_mm: gap,
        },
    )?;
    world.record_observation("mirror_xy_gap_mm", format!("{gap:.3}"));
    Ok(())
}

fn when_clear_patterns_and_sheet_nest(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let _ = world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::ClearPatternsAndSheetNest { setup_idx },
    )?;
    Ok(())
}

fn when_nest_copies_onto_sheet(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let copy_count = args.var_int("copy_count")? as u32;
    let nest_gap = args.var_num("nest_gap")?;
    let setup_idx = world.active_setup_idx;
    let model_id = primary_part_model_id(world)?;
    let sheet_width_mm = world
        .workholding_placement_commands
        .sheet_width_mm
        .unwrap_or(400.0);
    let sheet_height_mm = world
        .workholding_placement_commands
        .sheet_height_mm
        .unwrap_or(200.0);
    let _ = world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::NestSheetCopies {
            setup_idx,
            model_id,
            copy_count,
            gap_mm: nest_gap,
            sheet_width_mm,
            sheet_height_mm,
        },
    )?;
    world.record_observation(
        "nested_sheet",
        format!("copies={copy_count} gap={nest_gap:.3}mm"),
    );
    Ok(())
}

fn when_submit_invalid_placement_fault(
    world: &mut BddWorld,
    fault: PlacementFault,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let model_id = primary_part_model_id(world)?;
    match world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::SubmitInvalidPlacementFault {
            setup_idx,
            model_id,
            fault,
        },
    )? {
        WorkholdingPlacementCommandOutcome::PlacementFault(obs) => {
            world.record_observation(
                "placement_fault",
                format!(
                    "fault={fault:?} rejected={} msg={}",
                    obs.rejected, obs.error_message
                ),
            );
            world.workholding_placement_commands.last_placement_fault = Some(obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected SubmitInvalidPlacementFault outcome: {other:?}"
        ))),
    }
}

// ── Then ─────────────────────────────────────────────────────────────────────────────────────────

fn then_upstream_part_mirrored_shift(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let shift_x = args.var_num("shift_x")?;
    let shift_y = args.var_num("shift_y")?;
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_part_mirrored_shift(project, 0, shift_x, shift_y)
}

fn then_mirrored_part_bounds_match(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let part_cads = load_world_part_cads(world)?;
    verify_mirrored_part_bounds(
        project,
        0,
        &part_cads,
        world.workholding_placement_commands.mirrored_aabb_min_mm,
        world.workholding_placement_commands.mirrored_aabb_max_mm,
    )
}

fn then_upstream_model_pose_equals(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let pose_x = args.var_num("pose_x")?;
    let pose_y = args.var_num("pose_y")?;
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_setup_model_pose_xy(project, 0, pose_x, pose_y)
}

fn then_arranged_parts_non_overlapping_gap(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let min_gap = args.var_num("part_gap")?;
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let part_cads = load_world_part_cads(world)?;
    verify_arranged_parts_gap(project, world.active_setup_idx, &part_cads, min_gap)
}

fn then_all_parts_share_min_y(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let part_cads = load_world_part_cads(world)?;
    verify_parts_share_min_y(project, world.active_setup_idx, &part_cads)
}

fn then_4_mirrored_quadrant_instances(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_4_mirrored_quadrant_instances(project, world.active_setup_idx)
}

fn then_active_setup_pattern_count(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let expected = args.usize("count")?;
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_setup_pattern_count(project, world.active_setup_idx, expected)
}

fn then_no_sheet_nesting_summary(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_sheet_nest_summary_presence(project, world.active_setup_idx, false)
}

fn then_nested_placements_inside_sheet(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let copy_count = args.var_int("copy_count")? as usize;
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let part_cads = load_world_part_cads(world)?;
    let sheet_w = world
        .workholding_placement_commands
        .sheet_width_mm
        .unwrap_or(400.0);
    let sheet_h = world
        .workholding_placement_commands
        .sheet_height_mm
        .unwrap_or(200.0);
    verify_nested_placements_inside_sheet(
        project,
        world.active_setup_idx,
        &part_cads,
        copy_count,
        sheet_w,
        sheet_h,
    )
}

fn then_has_sheet_nesting_summary(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_sheet_nest_summary_presence(project, world.active_setup_idx, true)
}

fn then_placement_fault_rejected(
    world: &mut BddWorld,
    expected: PlacementFault,
) -> Result<(), StepError> {
    let obs = world
        .workholding_placement_commands
        .last_placement_fault
        .as_ref()
        .ok_or_else(|| StepError::MissingState("last_placement_fault".to_string()))?;
    verify_placement_fault_rejected(obs, expected)
}

fn then_active_setup_placements_unchanged(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .workholding_placement_commands
        .last_placement_fault
        .as_ref()
        .ok_or_else(|| StepError::MissingState("last_placement_fault".to_string()))?;
    verify_placements_unchanged(obs)
}

fn then_active_setup_placement_count(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected = args.usize("count")?;
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_setup_placement_count(project, world.active_setup_idx, expected)
}

// ── Public Falsifiable Verifiers (tested by `p56_negative_tests.rs`) ─────────────────────────────

pub fn verify_part_mirrored_shift(
    project: &ProjectDocument,
    setup_idx: usize,
    expected_x: f64,
    expected_y: f64,
) -> Result<(), StepError> {
    let pl = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.part_placements.first())
        .ok_or_else(|| StepError::Assertion("missing part placement".to_string()))?;
    if !pl.mirror_x {
        return Err(StepError::Assertion(format!(
            "part placement '{}' expected mirror_x=true, got false",
            pl.model_id
        )));
    }
    let tx = pl.transform.translate_mm[0];
    let ty = pl.transform.translate_mm[1];
    if (tx - expected_x).abs() > TOL_MM || (ty - expected_y).abs() > TOL_MM {
        return Err(StepError::Assertion(format!(
            "part placement translation ({tx:.4}, {ty:.4}) != expected ({expected_x:.4}, {expected_y:.4})"
        )));
    }
    Ok(())
}

pub fn verify_mirrored_part_bounds(
    project: &ProjectDocument,
    setup_idx: usize,
    part_cads: &BTreeMap<String, CadDocument>,
    observed_min: Option<[f64; 3]>,
    observed_max: Option<[f64; 3]>,
) -> Result<(), StepError> {
    let pl = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.part_placements.first())
        .ok_or_else(|| StepError::Assertion("missing part placement".to_string()))?;
    if !pl.mirror_x {
        return Err(StepError::Assertion(
            "expected mirrored placement when verifying mirrored bounds".to_string(),
        ));
    }
    let doc = part_cads
        .get(&pl.model_id)
        .ok_or_else(|| StepError::Assertion(format!("missing CAD doc '{}'", pl.model_id)))?;
    let expected_bb = pl.posed_aabb_for_doc(doc, &[]);
    if !expected_bb.is_valid() {
        return Err(StepError::Assertion(
            "computed mirrored AABB is invalid".to_string(),
        ));
    }
    let obs_min = observed_min
        .ok_or_else(|| StepError::Assertion("missing observed mirrored AABB min".to_string()))?;
    let obs_max = observed_max
        .ok_or_else(|| StepError::Assertion("missing observed mirrored AABB max".to_string()))?;
    for axis in 0..3 {
        let exp_lo = [expected_bb.min.x, expected_bb.min.y, expected_bb.min.z][axis];
        let exp_hi = [expected_bb.max.x, expected_bb.max.y, expected_bb.max.z][axis];
        if (obs_min[axis] - exp_lo).abs() > TOL_MM || (obs_max[axis] - exp_hi).abs() > TOL_MM {
            return Err(StepError::Assertion(format!(
                "mirrored AABB mismatch on axis {axis}: observed [{:.4}, {:.4}] != expected [{:.4}, {:.4}]",
                obs_min[axis], obs_max[axis], exp_lo, exp_hi
            )));
        }
    }
    Ok(())
}

pub fn verify_setup_model_pose_xy(
    project: &ProjectDocument,
    setup_idx: usize,
    expected_x: f64,
    expected_y: f64,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    let [tx, ty, _] = setup.model_transform.translate_mm;
    if (tx - expected_x).abs() > TOL_MM || (ty - expected_y).abs() > TOL_MM {
        return Err(StepError::Assertion(format!(
            "setup '{}' model_transform translation ({tx:.4}, {ty:.4}) != expected ({expected_x:.4}, {expected_y:.4})",
            setup.id
        )));
    }
    Ok(())
}

fn collect_included_aabbs(
    project: &ProjectDocument,
    setup_idx: usize,
    part_cads: &BTreeMap<String, CadDocument>,
) -> Result<Vec<Aabb3>, StepError> {
    let placements = project.effective_setup_part_placements(setup_idx, part_cads);
    let mut out = Vec::new();
    for pl in placements.iter().filter(|p| p.included) {
        let doc = part_cads
            .get(&pl.model_id)
            .ok_or_else(|| StepError::Assertion(format!("missing CAD doc '{}'", pl.model_id)))?;
        let bb = pl.posed_aabb_for_doc(doc, &[]);
        if !bb.is_valid() {
            return Err(StepError::Assertion(format!(
                "invalid posed AABB for part '{}'",
                pl.model_id
            )));
        }
        out.push(bb);
    }
    Ok(out)
}

pub fn verify_arranged_parts_gap(
    project: &ProjectDocument,
    setup_idx: usize,
    part_cads: &BTreeMap<String, CadDocument>,
    min_gap_mm: f64,
) -> Result<(), StepError> {
    let aabbs = collect_included_aabbs(project, setup_idx, part_cads)?;
    if aabbs.len() < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 arranged parts, found {}",
            aabbs.len()
        )));
    }
    for i in 0..aabbs.len() {
        for j in (i + 1)..aabbs.len() {
            let gap_x = (aabbs[i].min.x - aabbs[j].max.x).max(aabbs[j].min.x - aabbs[i].max.x);
            let gap_y = (aabbs[i].min.y - aabbs[j].max.y).max(aabbs[j].min.y - aabbs[i].max.y);
            let sep = gap_x.max(gap_y);
            if sep + 0.05 < min_gap_mm {
                return Err(StepError::Assertion(format!(
                    "arranged parts {i} and {j} separated by {sep:.4} mm < required {min_gap_mm:.4} mm"
                )));
            }
        }
    }
    Ok(())
}

pub fn verify_parts_share_min_y(
    project: &ProjectDocument,
    setup_idx: usize,
    part_cads: &BTreeMap<String, CadDocument>,
) -> Result<(), StepError> {
    let aabbs = collect_included_aabbs(project, setup_idx, part_cads)?;
    if aabbs.len() < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 aligned parts, found {}",
            aabbs.len()
        )));
    }
    let ref_y = aabbs[0].min.y;
    for (idx, bb) in aabbs.iter().enumerate().skip(1) {
        if (bb.min.y - ref_y).abs() > 0.05 {
            return Err(StepError::Assertion(format!(
                "part #{idx} min_y={:.4} mm != reference min_y={ref_y:.4} mm",
                bb.min.y
            )));
        }
    }
    Ok(())
}

pub fn verify_4_mirrored_quadrant_instances(
    project: &ProjectDocument,
    setup_idx: usize,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    let included: Vec<_> = setup
        .part_placements
        .iter()
        .filter(|p| p.included)
        .collect();
    if included.len() != 4 {
        return Err(StepError::Assertion(format!(
            "expected 4 included mirrored quadrant instances, found {}",
            included.len()
        )));
    }
    let orientations: HashSet<(bool, bool)> =
        included.iter().map(|p| (p.mirror_x, p.mirror_y)).collect();
    for expected in [(false, false), (true, false), (false, true), (true, true)] {
        if !orientations.contains(&expected) {
            return Err(StepError::Assertion(format!(
                "missing mirrored quadrant orientation {expected:?}; got {orientations:?}"
            )));
        }
    }
    Ok(())
}

pub fn verify_setup_pattern_count(
    project: &ProjectDocument,
    setup_idx: usize,
    expected: usize,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    if setup.part_patterns.len() != expected {
        return Err(StepError::Assertion(format!(
            "setup '{}' has {} part pattern(s), expected {expected}",
            setup.id,
            setup.part_patterns.len()
        )));
    }
    Ok(())
}

pub fn verify_sheet_nest_summary_presence(
    project: &ProjectDocument,
    setup_idx: usize,
    expected_present: bool,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    let actual = setup.sheet_nest.is_some();
    if actual != expected_present {
        return Err(StepError::Assertion(format!(
            "setup '{}' sheet_nest present={actual}, expected {expected_present}",
            setup.id
        )));
    }
    Ok(())
}

pub fn verify_nested_placements_inside_sheet(
    project: &ProjectDocument,
    setup_idx: usize,
    part_cads: &BTreeMap<String, CadDocument>,
    expected_copies: usize,
    sheet_width_mm: f64,
    sheet_height_mm: f64,
) -> Result<(), StepError> {
    let aabbs = collect_included_aabbs(project, setup_idx, part_cads)?;
    if aabbs.len() != expected_copies {
        return Err(StepError::Assertion(format!(
            "expected {expected_copies} nested part placement(s), found {}",
            aabbs.len()
        )));
    }
    for (idx, bb) in aabbs.iter().enumerate() {
        if bb.min.x < -0.1
            || bb.min.y < -0.1
            || bb.max.x > sheet_width_mm + 0.1
            || bb.max.y > sheet_height_mm + 0.1
        {
            return Err(StepError::Assertion(format!(
                "nested placement #{idx} bounds [{:.2}, {:.2}]..[{:.2}, {:.2}] exceed sheet [0, 0]..[{sheet_width_mm:.2}, {sheet_height_mm:.2}]",
                bb.min.x, bb.min.y, bb.max.x, bb.max.y
            )));
        }
    }
    Ok(())
}

pub fn verify_placement_fault_rejected(
    obs: &P56PlacementFaultObs,
    expected: PlacementFault,
) -> Result<(), StepError> {
    if !obs.rejected {
        return Err(StepError::Assertion(format!(
            "expected placement fault {expected:?} to be rejected, but it succeeded"
        )));
    }
    let msg = obs.error_message.to_ascii_lowercase();
    let matched = match expected {
        PlacementFault::NonFinitePartPose => {
            msg.contains("finite") || msg.contains("nan") || msg.contains("invalid")
        }
        PlacementFault::NegativeArrangeSpacing => {
            msg.contains("gap")
                || msg.contains("negative")
                || msg.contains("non-negative")
                || msg.contains("invalid")
        }
        PlacementFault::UnknownPatternId => {
            msg.contains("pattern") && (msg.contains("not found") || msg.contains("unknown"))
        }
        PlacementFault::OversizedSheetNestPart => {
            msg.contains("fit")
                || msg.contains("sheet")
                || msg.contains("overflow")
                || msg.contains("exceed")
                || msg.contains("nest")
        }
    };
    if !matched {
        return Err(StepError::Assertion(format!(
            "placement fault {expected:?} error message did not match expected reason: '{}'",
            obs.error_message
        )));
    }
    Ok(())
}

pub fn verify_placements_unchanged(obs: &P56PlacementFaultObs) -> Result<(), StepError> {
    if obs.before != obs.after {
        return Err(StepError::Assertion(format!(
            "rejected placement request mutated part placements (before {} != after {})",
            obs.before.len(),
            obs.after.len()
        )));
    }
    Ok(())
}

pub fn verify_setup_placement_count(
    project: &ProjectDocument,
    setup_idx: usize,
    expected: usize,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    let count = if setup.part_placements.is_empty() {
        project.models.iter().filter(|m| m.role.is_part()).count()
    } else {
        setup.part_placements.iter().filter(|p| p.included).count()
    };
    if count != expected {
        return Err(StepError::Assertion(format!(
            "setup '{}' has {count} included part placement(s), expected {expected}",
            setup.id
        )));
    }
    Ok(())
}
