//! D4 Workholding Fixtures, Modular Fixture-Plate Hardware, & Workholding Wizard command handlers:
//! `AddFixture`, `UpdateFixture`, `ReplaceSetupFixtures`, `RemoveFixture`, `DuplicateFixture`,
//! `ReorderFixture`, `SetSetupAutoAvoidFixtures`, `AddPlateDowelPin`, `UpdatePlateDowelPin`,
//! `AddPlateClamp`, `UpdatePlateClamp`, `RemovePlateHardware`, `ApplyFlipJigWizard`,
//! `ApplySoftJawWizard`, and `ApplyFixturePlateWizard`.

use std::{borrow::Cow, collections::BTreeSet};

use chip_cad::CadDocument;
use chip_cam::{
    FixtureBody, FixtureGridHoleKind, FixtureKind, FixturePlateClamp, FixturePlatePin,
    WcsOriginMode, validate_fixture_plate_slots,
};
use chip_math::DVec2;

use crate::{
    bundle::compose_setup_cad_document,
    commands::{
        CommandError, CommandOutcome, validate_finite, validate_setup_idx, validate_slot,
        validate_trimmed_id, validate_trimmed_name,
        workholding_helpers::{
            apply_fixture_plate_workflow_plan, apply_flip_jig_plan, apply_soft_jaw_plan,
            fixture_id_prefix_for_kind, move_fixture_to_slot_in_project, next_unique_fixture_id,
            next_unique_plate_hw_id, snap_plate_coord_if_needed,
        },
    },
    document::{ModelEntry, ProjectDocument},
    history::UndoHistory,
    mutations::{
        mark_ops_dirty_with_rest_returning_ids, next_unique_setup_id_with_base,
        next_work_offset_slot, pick_flat_endmill_id, pick_pin_tool,
    },
    query::QueryContext,
    wizards::{
        FixturePlateWorkflowConfig, FlipJigConfig, SoftJawConfig, build_fixture_plate_workflow,
        build_soft_jaw_plan, build_two_sided_flip_jig,
    },
};

fn validate_fixture_idx(
    doc: &ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
) -> Result<usize, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    let fixture_count = doc.setups[setup_idx].fixtures.len();
    if fixture_idx >= fixture_count {
        return Err(CommandError::FixtureOutOfRange {
            setup_idx,
            fixture_idx,
            fixture_count,
        });
    }
    Ok(fixture_count)
}

fn validate_positive_fixture_dim(val: f64, field: &'static str) -> Result<(), CommandError> {
    validate_finite(val, field)?;
    if val <= 0.0 {
        return Err(CommandError::InvalidFixtureConfig {
            reason: format!("{field} must be > 0.0 (got {val})"),
        });
    }
    Ok(())
}

fn validate_non_negative_fixture_dim(val: f64, field: &'static str) -> Result<(), CommandError> {
    validate_finite(val, field)?;
    if val < 0.0 {
        return Err(CommandError::InvalidFixtureConfig {
            reason: format!("{field} must be >= 0.0 (got {val})"),
        });
    }
    Ok(())
}

fn validate_plate_pin_fields(pin: &FixturePlatePin) -> Result<(), CommandError> {
    let _ = validate_trimmed_name(&pin.name, "plate dowel pin")?;
    validate_positive_fixture_dim(pin.diameter.value_mm, "pin.diameter_mm")?;
    validate_positive_fixture_dim(pin.protrusion.value_mm, "pin.protrusion_mm")?;
    Ok(())
}

fn validate_plate_clamp_fields(clamp: &FixturePlateClamp) -> Result<(), CommandError> {
    let _ = validate_trimmed_name(&clamp.name, "plate clamp")?;
    validate_finite(clamp.yaw_deg, "clamp.yaw_deg")?;
    validate_finite(clamp.z_offset.value_mm, "clamp.z_offset_mm")?;
    validate_positive_fixture_dim(clamp.strap_length.value_mm, "clamp.strap_length_mm")?;
    validate_positive_fixture_dim(clamp.strap_width.value_mm, "clamp.strap_width_mm")?;
    validate_positive_fixture_dim(clamp.strap_height.value_mm, "clamp.strap_height_mm")?;
    validate_non_negative_fixture_dim(clamp.nose_overhang.value_mm, "clamp.nose_overhang_mm")?;
    validate_positive_fixture_dim(clamp.bolt_diameter.value_mm, "clamp.bolt_diameter_mm")?;
    validate_positive_fixture_dim(clamp.bolt_head_height.value_mm, "clamp.bolt_head_height_mm")?;
    Ok(())
}

fn validate_fixture_body(fixture: &FixtureBody) -> Result<(), CommandError> {
    let _ = validate_trimmed_name(&fixture.name, "fixture")?;
    validate_non_negative_fixture_dim(
        fixture.clearance_margin.value_mm,
        "fixture.clearance_margin_mm",
    )?;
    validate_non_negative_fixture_dim(
        fixture.allowed_overcut.value_mm,
        "fixture.allowed_overcut_mm",
    )?;
    if let Some(rgba) = fixture.color_rgba {
        for ch in rgba {
            if !ch.is_finite() {
                return Err(CommandError::NonFiniteCoordinate {
                    field: "fixture.color_rgba",
                });
            }
        }
    }
    match &fixture.kind {
        FixtureKind::ViseJaws {
            jaw_width,
            jaw_thickness,
            jaw_height,
            grip_depth,
            step_shelf_depth,
            step_shelf_height,
            parallel_thickness,
            center_offset_along_jaw,
            body_length,
            body_height,
            max_jaw_opening,
            ..
        } => {
            validate_positive_fixture_dim(jaw_width.value_mm, "vise.jaw_width_mm")?;
            validate_positive_fixture_dim(jaw_thickness.value_mm, "vise.jaw_thickness_mm")?;
            validate_positive_fixture_dim(jaw_height.value_mm, "vise.jaw_height_mm")?;
            validate_non_negative_fixture_dim(grip_depth.value_mm, "vise.grip_depth_mm")?;
            validate_non_negative_fixture_dim(
                step_shelf_depth.value_mm,
                "vise.step_shelf_depth_mm",
            )?;
            validate_non_negative_fixture_dim(
                step_shelf_height.value_mm,
                "vise.step_shelf_height_mm",
            )?;
            validate_non_negative_fixture_dim(
                parallel_thickness.value_mm,
                "vise.parallel_thickness_mm",
            )?;
            validate_finite(
                center_offset_along_jaw.value_mm,
                "vise.center_offset_along_jaw_mm",
            )?;
            validate_non_negative_fixture_dim(body_length.value_mm, "vise.body_length_mm")?;
            validate_non_negative_fixture_dim(body_height.value_mm, "vise.body_height_mm")?;
            validate_non_negative_fixture_dim(max_jaw_opening.value_mm, "vise.max_jaw_opening_mm")?;
        }
        FixtureKind::ToeClamp {
            anchor_xy,
            z_offset,
            yaw_deg,
            strap_length,
            strap_width,
            strap_height,
            nose_overhang,
            stud_diameter,
            stud_height_above_strap,
            ..
        } => {
            validate_finite(anchor_xy[0].value_mm, "clamp.anchor_xy[0]")?;
            validate_finite(anchor_xy[1].value_mm, "clamp.anchor_xy[1]")?;
            validate_finite(z_offset.value_mm, "clamp.z_offset_mm")?;
            validate_finite(*yaw_deg, "clamp.yaw_deg")?;
            validate_positive_fixture_dim(strap_length.value_mm, "clamp.strap_length_mm")?;
            validate_positive_fixture_dim(strap_width.value_mm, "clamp.strap_width_mm")?;
            validate_positive_fixture_dim(strap_height.value_mm, "clamp.strap_height_mm")?;
            validate_non_negative_fixture_dim(nose_overhang.value_mm, "clamp.nose_overhang_mm")?;
            validate_non_negative_fixture_dim(stud_diameter.value_mm, "clamp.stud_diameter_mm")?;
            validate_non_negative_fixture_dim(
                stud_height_above_strap.value_mm,
                "clamp.stud_height_above_strap_mm",
            )?;
        }
        FixtureKind::Spoilboard {
            z_offset,
            thickness,
            margin_xy,
            ..
        } => {
            validate_finite(z_offset.value_mm, "spoilboard.z_offset_mm")?;
            validate_positive_fixture_dim(thickness.value_mm, "spoilboard.thickness_mm")?;
            validate_non_negative_fixture_dim(margin_xy.value_mm, "spoilboard.margin_xy_mm")?;
        }
        FixtureKind::BoxKeepOut {
            center_wcs,
            size_wcs,
            yaw_deg,
        } => {
            for (field, val) in [
                ("box_keepout.center_wcs[0]", center_wcs[0].value_mm),
                ("box_keepout.center_wcs[1]", center_wcs[1].value_mm),
                ("box_keepout.center_wcs[2]", center_wcs[2].value_mm),
                ("box_keepout.yaw_deg", *yaw_deg),
            ] {
                validate_finite(val, field)?;
            }
            validate_positive_fixture_dim(size_wcs[0].value_mm, "box_keepout.size_wcs[0]")?;
            validate_positive_fixture_dim(size_wcs[1].value_mm, "box_keepout.size_wcs[1]")?;
            validate_positive_fixture_dim(size_wcs[2].value_mm, "box_keepout.size_wcs[2]")?;
        }
        FixtureKind::CylinderKeepOut {
            center_xy_wcs,
            z_bottom,
            z_top,
            diameter,
        } => {
            validate_finite(center_xy_wcs[0].value_mm, "cylinder_keepout.center_xy[0]")?;
            validate_finite(center_xy_wcs[1].value_mm, "cylinder_keepout.center_xy[1]")?;
            validate_finite(z_bottom.value_mm, "cylinder_keepout.z_bottom_mm")?;
            validate_finite(z_top.value_mm, "cylinder_keepout.z_top_mm")?;
            validate_positive_fixture_dim(diameter.value_mm, "cylinder_keepout.diameter_mm")?;
        }
        FixtureKind::ImportedModel {
            model_id,
            offset_wcs,
            rotate_deg,
        } => {
            let _ = validate_trimmed_id(model_id, "fixture model")?;
            for (field, val) in [
                ("imported_model.offset_wcs[0]", offset_wcs[0].value_mm),
                ("imported_model.offset_wcs[1]", offset_wcs[1].value_mm),
                ("imported_model.offset_wcs[2]", offset_wcs[2].value_mm),
                ("imported_model.rotate_deg[0]", rotate_deg[0]),
                ("imported_model.rotate_deg[1]", rotate_deg[1]),
                ("imported_model.rotate_deg[2]", rotate_deg[2]),
            ] {
                validate_finite(val, field)?;
            }
        }
        FixtureKind::FixturePlate {
            grid_pitch,
            origin_xy_wcs,
            z_offset,
            plate_width_x,
            plate_depth_y,
            plate_thickness,
            threaded_hole_dia,
            dowel_hole_dia,
            pins,
            clamps,
            ..
        } => {
            validate_positive_fixture_dim(grid_pitch.value_mm, "plate.grid_pitch_mm")?;
            validate_finite(origin_xy_wcs[0].value_mm, "plate.origin_xy_wcs[0]")?;
            validate_finite(origin_xy_wcs[1].value_mm, "plate.origin_xy_wcs[1]")?;
            validate_finite(z_offset.value_mm, "plate.z_offset_mm")?;
            validate_positive_fixture_dim(plate_width_x.value_mm, "plate.plate_width_x_mm")?;
            validate_positive_fixture_dim(plate_depth_y.value_mm, "plate.plate_depth_y_mm")?;
            validate_positive_fixture_dim(plate_thickness.value_mm, "plate.plate_thickness_mm")?;
            validate_positive_fixture_dim(
                threaded_hole_dia.value_mm,
                "plate.threaded_hole_dia_mm",
            )?;
            validate_positive_fixture_dim(dowel_hole_dia.value_mm, "plate.dowel_hole_dia_mm")?;
            for pin in pins {
                validate_plate_pin_fields(pin)?;
            }
            for clamp in clamps {
                validate_plate_clamp_fields(clamp)?;
            }
        }
        FixtureKind::RotaryModule(spec) => {
            validate_positive_fixture_dim(
                spec.chuck_diameter.value_mm,
                "rotary.chuck_diameter_mm",
            )?;
            validate_positive_fixture_dim(spec.chuck_length.value_mm, "rotary.chuck_length_mm")?;
            validate_finite(
                spec.center_offset_wcs[0].value_mm,
                "rotary.center_offset_wcs[0]",
            )?;
            validate_finite(
                spec.center_offset_wcs[1].value_mm,
                "rotary.center_offset_wcs[1]",
            )?;
            validate_finite(spec.stock_grip_depth.value_mm, "rotary.stock_grip_depth_mm")?;
            validate_finite(
                spec.chuck_axial_offset.value_mm,
                "rotary.chuck_axial_offset_mm",
            )?;
            validate_finite(
                spec.tailstock_axial_offset.value_mm,
                "rotary.tailstock_axial_offset_mm",
            )?;
        }
        FixtureKind::VBlock(spec) => {
            validate_positive_fixture_dim(spec.block_width.value_mm, "vblock.block_width_mm")?;
            validate_positive_fixture_dim(spec.block_length.value_mm, "vblock.block_length_mm")?;
            validate_positive_fixture_dim(spec.block_height.value_mm, "vblock.block_height_mm")?;
            validate_positive_fixture_dim(spec.groove_depth.value_mm, "vblock.groove_depth_mm")?;
            validate_positive_fixture_dim(spec.v_angle_deg, "vblock.v_angle_deg")?;
            validate_finite(
                spec.center_offset_xy[0].value_mm,
                "vblock.center_offset_xy[0]",
            )?;
            validate_finite(
                spec.center_offset_xy[1].value_mm,
                "vblock.center_offset_xy[1]",
            )?;
            validate_finite(spec.z_offset.value_mm, "vblock.z_offset_mm")?;
            validate_non_negative_fixture_dim(
                spec.pair_spacing.value_mm,
                "vblock.pair_spacing_mm",
            )?;
        }
        FixtureKind::ParallelsPair(spec) => {
            validate_positive_fixture_dim(
                spec.parallel_width.value_mm,
                "parallels.parallel_width_mm",
            )?;
            validate_positive_fixture_dim(
                spec.parallel_height.value_mm,
                "parallels.parallel_height_mm",
            )?;
            validate_positive_fixture_dim(
                spec.parallel_length.value_mm,
                "parallels.parallel_length_mm",
            )?;
            validate_non_negative_fixture_dim(
                spec.explicit_spacing.value_mm,
                "parallels.explicit_spacing_mm",
            )?;
            validate_finite(spec.z_offset.value_mm, "parallels.z_offset_mm")?;
        }
        FixtureKind::SetupBlock123(spec) => {
            validate_finite(spec.anchor_xy[0].value_mm, "block123.anchor_xy[0]")?;
            validate_finite(spec.anchor_xy[1].value_mm, "block123.anchor_xy[1]")?;
            validate_finite(spec.yaw_deg, "block123.yaw_deg")?;
            validate_finite(spec.z_offset.value_mm, "block123.z_offset_mm")?;
            validate_non_negative_fixture_dim(
                spec.pair_spacing.value_mm,
                "block123.pair_spacing_mm",
            )?;
        }
    }
    Ok(())
}

fn sync_rotary_chuck_from_fixture(
    doc: &mut ProjectDocument,
    setup_idx: usize,
    fixture: &FixtureBody,
) {
    if let FixtureKind::RotaryModule(rot) = &fixture.kind {
        doc.setups[setup_idx].rotary.chuck_diameter = rot.chuck_diameter.clone();
        doc.setups[setup_idx].rotary.chuck_length = rot.chuck_length.clone();
    }
}

fn cleanup_removed_fixture_refs(
    doc: &mut ProjectDocument,
    setup_idx: usize,
    removed_ids: &BTreeSet<String>,
) -> (bool, Vec<String>) {
    if removed_ids.is_empty() {
        return (false, Vec::new());
    }

    for op in &mut doc.setups[setup_idx].operations {
        op.avoid.fixture_ids.retain(|id| !removed_ids.contains(id));
    }

    let mut touched_region_ids: Vec<String> = Vec::new();
    for ar in &mut doc.avoid_regions {
        let before = ar.fixture_ids.len();
        ar.fixture_ids.retain(|id| !removed_ids.contains(id));
        if ar.fixture_ids.len() != before {
            touched_region_ids.push(ar.id.clone());
        }
    }

    let mut cross_setup_dirty_op_ids: Vec<String> = Vec::new();
    if !touched_region_ids.is_empty() {
        for setup in &mut doc.setups {
            let affected: Vec<usize> = setup
                .operations
                .iter()
                .enumerate()
                .filter(|(_, op)| {
                    op.avoid
                        .shared_region_ids
                        .iter()
                        .any(|rid| touched_region_ids.iter().any(|t| t == rid))
                })
                .map(|(idx, _)| idx)
                .collect();
            for op_id in mark_ops_dirty_with_rest_returning_ids(setup, &affected) {
                if !cross_setup_dirty_op_ids.contains(&op_id) {
                    cross_setup_dirty_op_ids.push(op_id);
                }
            }
        }
    }

    let mut cleared_wcs_pin_datum = false;
    if let WcsOriginMode::FixtureDatumPin { ref fixture_id, .. } = doc.setups[setup_idx].wcs.origin
        && removed_ids.contains(fixture_id)
    {
        doc.setups[setup_idx].wcs.origin = WcsOriginMode::default();
        cleared_wcs_pin_datum = true;
    }

    (cleared_wcs_pin_datum, cross_setup_dirty_op_ids)
}

fn merge_unique_ids(mut base: Vec<String>, extra: Vec<String>) -> Vec<String> {
    for id in extra {
        if !base.contains(&id) {
            base.push(id);
        }
    }
    base
}

// ── D4 Command Handlers (1..7: Fixtures & Auto-Avoid) ──────────────────────────────────────────

pub(crate) fn handle_add_fixture(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    mut fixture: FixtureBody,
    register_fixture_model: Option<ModelEntry>,
    undo_label: Option<String>,
) -> Result<CommandOutcome, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    fixture.name = validate_trimmed_name(&fixture.name, "fixture")?;
    validate_fixture_body(&fixture)?;

    let trimmed_id = fixture.id.trim().to_string();
    if trimmed_id.is_empty() {
        let prefix = fixture_id_prefix_for_kind(&fixture.kind);
        fixture.id = next_unique_fixture_id(&doc.setups[setup_idx], prefix);
    } else {
        if doc.setups[setup_idx]
            .fixtures
            .iter()
            .any(|f| f.id == trimmed_id)
        {
            return Err(CommandError::DuplicateId {
                entity: "fixture",
                id: trimmed_id,
            });
        }
        fixture.id = trimmed_id;
    }

    if let Some(ref model_entry) = register_fixture_model {
        let _ = validate_trimmed_id(&model_entry.id, "fixture model")?;
    }

    let label = undo_label.as_deref().unwrap_or("Add Workholding Fixture");
    history.record_before_edit(label, None, doc);

    if let Some(model_entry) = register_fixture_model {
        if let Some(existing) = doc.models.iter_mut().find(|m| m.id == model_entry.id) {
            *existing = model_entry;
        } else {
            doc.models.push(model_entry);
        }
    }

    sync_rotary_chuck_from_fixture(doc, setup_idx, &fixture);
    let fixture_id = fixture.id.clone();
    let name = fixture.name.clone();
    doc.setups[setup_idx].fixtures.push(fixture);
    let fixture_idx = doc.setups[setup_idx].fixtures.len() - 1;
    let setup_id = doc.setups[setup_idx].id.clone();
    let (invalidated_setup_ids, invalidated_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);

    Ok(CommandOutcome::FixtureAdded {
        setup_idx,
        setup_id,
        fixture_idx,
        fixture_id,
        name,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_update_fixture(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    fixture_idx: usize,
    mut fixture: FixtureBody,
    undo_label: Option<String>,
) -> Result<CommandOutcome, CommandError> {
    validate_fixture_idx(doc, setup_idx, fixture_idx)?;
    fixture.id = validate_trimmed_id(&fixture.id, "fixture")?;
    fixture.name = validate_trimmed_name(&fixture.name, "fixture")?;
    validate_fixture_body(&fixture)?;

    if doc.setups[setup_idx]
        .fixtures
        .iter()
        .enumerate()
        .any(|(i, f)| i != fixture_idx && f.id == fixture.id)
    {
        return Err(CommandError::DuplicateId {
            entity: "fixture",
            id: fixture.id,
        });
    }

    let setup_id = doc.setups[setup_idx].id.clone();
    let fixture_id = fixture.id.clone();
    if doc.setups[setup_idx].fixtures[fixture_idx] == fixture {
        return Ok(CommandOutcome::FixtureUpdated {
            setup_idx,
            setup_id,
            fixture_idx,
            fixture_id,
            changed: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    let label = undo_label.as_deref().unwrap_or("Update Fixture");
    history.record_before_edit(label, None, doc);

    let old_id = doc.setups[setup_idx].fixtures[fixture_idx].id.clone();
    doc.setups[setup_idx].fixtures[fixture_idx] = fixture;
    if old_id != fixture_id {
        for op in &mut doc.setups[setup_idx].operations {
            for fid in &mut op.avoid.fixture_ids {
                if *fid == old_id {
                    *fid = fixture_id.clone();
                }
            }
        }
        for ar in &mut doc.avoid_regions {
            for fid in &mut ar.fixture_ids {
                if *fid == old_id {
                    *fid = fixture_id.clone();
                }
            }
        }
        if let WcsOriginMode::FixtureDatumPin {
            fixture_id: ref mut wcs_fid,
            ..
        } = doc.setups[setup_idx].wcs.origin
            && *wcs_fid == old_id
        {
            *wcs_fid = fixture_id.clone();
        }
    }

    let updated_clone = doc.setups[setup_idx].fixtures[fixture_idx].clone();
    sync_rotary_chuck_from_fixture(doc, setup_idx, &updated_clone);
    let (invalidated_setup_ids, invalidated_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);

    Ok(CommandOutcome::FixtureUpdated {
        setup_idx,
        setup_id,
        fixture_idx,
        fixture_id,
        changed: true,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_replace_setup_fixtures(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    mut fixtures: Vec<FixtureBody>,
    undo_label: Option<String>,
) -> Result<CommandOutcome, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    let mut seen_ids: BTreeSet<String> = BTreeSet::new();
    for f in &mut fixtures {
        f.id = validate_trimmed_id(&f.id, "fixture")?;
        f.name = validate_trimmed_name(&f.name, "fixture")?;
        validate_fixture_body(f)?;
        if !seen_ids.insert(f.id.clone()) {
            return Err(CommandError::DuplicateId {
                entity: "fixture",
                id: f.id.clone(),
            });
        }
    }

    let setup_id = doc.setups[setup_idx].id.clone();
    if doc.setups[setup_idx].fixtures == fixtures {
        return Ok(CommandOutcome::SetupFixturesReplaced {
            setup_idx,
            setup_id,
            fixture_count: fixtures.len(),
            changed: false,
            cleared_wcs_pin_datum: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    let label = undo_label.as_deref().unwrap_or("Update Setup Fixtures");
    history.record_before_edit(label, None, doc);

    let removed_ids: BTreeSet<String> = doc.setups[setup_idx]
        .fixtures
        .iter()
        .map(|f| f.id.clone())
        .filter(|id| !seen_ids.contains(id))
        .collect();

    doc.setups[setup_idx].fixtures = fixtures;
    let (mut cleared_wcs_pin_datum, cross_op_ids) =
        cleanup_removed_fixture_refs(doc, setup_idx, &removed_ids);

    // Also verify any surviving FixtureDatumPin still points to an existing pin on a kept plate.
    if !cleared_wcs_pin_datum
        && let WcsOriginMode::FixtureDatumPin {
            ref fixture_id,
            ref pin_id,
            ..
        } = doc.setups[setup_idx].wcs.origin
    {
        let pin_still_exists = doc.setups[setup_idx].fixtures.iter().any(|f| {
            f.id == *fixture_id
                && matches!(
                    &f.kind,
                    FixtureKind::FixturePlate { pins, .. } if pins.iter().any(|p| p.id == *pin_id)
                )
        });
        if !pin_still_exists {
            doc.setups[setup_idx].wcs.origin = WcsOriginMode::default();
            cleared_wcs_pin_datum = true;
        }
    }

    if let Some(last_rotary) = doc.setups[setup_idx]
        .fixtures
        .iter()
        .rev()
        .find(|f| matches!(f.kind, FixtureKind::RotaryModule(_)))
        .cloned()
    {
        sync_rotary_chuck_from_fixture(doc, setup_idx, &last_rotary);
    }

    let fixture_count = doc.setups[setup_idx].fixtures.len();
    let (invalidated_setup_ids, base_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);
    let invalidated_op_ids = merge_unique_ids(base_op_ids, cross_op_ids);

    Ok(CommandOutcome::SetupFixturesReplaced {
        setup_idx,
        setup_id,
        fixture_count,
        changed: true,
        cleared_wcs_pin_datum,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_remove_fixture(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    fixture_idx: usize,
) -> Result<CommandOutcome, CommandError> {
    validate_fixture_idx(doc, setup_idx, fixture_idx)?;

    history.record_before_edit("Remove Fixture", None, doc);
    let removed = doc.setups[setup_idx].fixtures.remove(fixture_idx);
    let mut removed_ids = BTreeSet::new();
    removed_ids.insert(removed.id.clone());

    let (cleared_wcs_pin_datum, cross_op_ids) =
        cleanup_removed_fixture_refs(doc, setup_idx, &removed_ids);
    let setup_id = doc.setups[setup_idx].id.clone();
    let remaining_fixtures = doc.setups[setup_idx].fixtures.len();
    let (invalidated_setup_ids, base_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);
    let invalidated_op_ids = merge_unique_ids(base_op_ids, cross_op_ids);

    Ok(CommandOutcome::FixtureRemoved {
        setup_idx,
        setup_id,
        removed_fixture_id: removed.id,
        removed_name: removed.name,
        remaining_fixtures,
        cleared_wcs_pin_datum,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_duplicate_fixture(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    fixture_idx: usize,
) -> Result<CommandOutcome, CommandError> {
    validate_fixture_idx(doc, setup_idx, fixture_idx)?;

    history.record_before_edit("Duplicate Fixture", None, doc);
    let mut copy = doc.setups[setup_idx].fixtures[fixture_idx].clone();
    copy.id = next_unique_fixture_id(&doc.setups[setup_idx], "fixture");
    copy.name = format!("{} (Copy)", copy.name);
    copy.offset_for_duplicate();
    let new_idx = fixture_idx + 1;
    let new_fixture_id = copy.id.clone();
    let new_name = copy.name.clone();
    doc.setups[setup_idx].fixtures.insert(new_idx, copy);
    let setup_id = doc.setups[setup_idx].id.clone();
    let (invalidated_setup_ids, invalidated_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);

    Ok(CommandOutcome::FixtureDuplicated {
        setup_idx,
        setup_id,
        source_idx: fixture_idx,
        new_idx,
        new_fixture_id,
        new_name,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_reorder_fixture(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    from_idx: usize,
    to_slot: usize,
) -> Result<CommandOutcome, CommandError> {
    let fixture_count = validate_fixture_idx(doc, setup_idx, from_idx)?;
    validate_slot(to_slot, fixture_count)?;
    let setup_id = doc.setups[setup_idx].id.clone();

    if to_slot == from_idx || to_slot == from_idx + 1 {
        return Ok(CommandOutcome::FixtureReordered {
            setup_idx,
            setup_id,
            from_idx,
            to_idx: from_idx,
            changed: false,
        });
    }

    history.record_before_edit("Reorder Fixture", None, doc);
    let to_idx =
        move_fixture_to_slot_in_project(doc, setup_idx, from_idx, to_slot).unwrap_or(from_idx);

    Ok(CommandOutcome::FixtureReordered {
        setup_idx,
        setup_id,
        from_idx,
        to_idx,
        changed: true,
    })
}

pub(crate) fn handle_set_setup_auto_avoid_fixtures(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    enabled: bool,
) -> Result<CommandOutcome, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    let setup_id = doc.setups[setup_idx].id.clone();
    if doc.setups[setup_idx].auto_avoid_fixtures_on_rapids == enabled {
        return Ok(CommandOutcome::SetupAutoAvoidFixturesUpdated {
            setup_idx,
            setup_id,
            enabled,
            changed: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    history.record_before_edit("Toggle Auto-Avoid Fixtures", None, doc);
    doc.setups[setup_idx].auto_avoid_fixtures_on_rapids = enabled;
    let (invalidated_setup_ids, invalidated_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);

    Ok(CommandOutcome::SetupAutoAvoidFixturesUpdated {
        setup_idx,
        setup_id,
        enabled,
        changed: true,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

// ── D4 Command Handlers (8..12: Modular Fixture Plate Hardware) ────────────────────────────────

struct PlateSlotCheck<'a> {
    pitch_mm: f64,
    pattern: chip_cam::FixtureGridPattern,
    plate_width_x: f64,
    plate_depth_y: f64,
    threaded_hole_dia: f64,
    dowel_hole_dia: f64,
    pins: &'a [FixturePlatePin],
    clamps: &'a [FixturePlateClamp],
}

fn validate_plate_slots_or_err(check: PlateSlotCheck<'_>) -> Result<(), CommandError> {
    let issues = validate_fixture_plate_slots(
        check.pitch_mm,
        check.pattern,
        check.plate_width_x,
        check.plate_depth_y,
        check.threaded_hole_dia,
        check.dowel_hole_dia,
        check.pins,
        check.clamps,
    );
    if let Some(err_issue) = issues.into_iter().find(|i| i.is_error()) {
        return Err(CommandError::InvalidPlateSlot {
            reason: err_issue.message,
        });
    }
    Ok(())
}

pub(crate) fn handle_add_plate_dowel_pin(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    fixture_idx: usize,
    mut pin: FixturePlatePin,
    snap_to_nearest_valid: bool,
) -> Result<CommandOutcome, CommandError> {
    validate_fixture_idx(doc, setup_idx, fixture_idx)?;
    pin.name = validate_trimmed_name(&pin.name, "plate dowel pin")?;
    validate_plate_pin_fields(&pin)?;

    let fixture = &doc.setups[setup_idx].fixtures[fixture_idx];
    let fixture_id = fixture.id.clone();
    let FixtureKind::FixturePlate {
        hole_pattern,
        grid_pitch,
        origin_xy_wcs,
        plate_width_x,
        plate_depth_y,
        threaded_hole_dia,
        dowel_hole_dia,
        pins,
        clamps,
        ..
    } = &fixture.kind
    else {
        return Err(CommandError::NotAFixturePlate {
            setup_idx,
            fixture_idx,
            fixture_id,
        });
    };

    let trimmed_id = pin.id.trim().to_string();
    if trimmed_id.is_empty() {
        pin.id = next_unique_plate_hw_id(pins, clamps, "pin");
    } else {
        if pins.iter().any(|p| p.id == trimmed_id) || clamps.iter().any(|c| c.id == trimmed_id) {
            return Err(CommandError::DuplicateId {
                entity: "plate_hardware",
                id: trimmed_id,
            });
        }
        pin.id = trimmed_id;
    }

    if snap_to_nearest_valid {
        let origin = DVec2::new(origin_xy_wcs[0].value_mm, origin_xy_wcs[1].value_mm);
        pin.grid = snap_plate_coord_if_needed(
            origin,
            grid_pitch.value_mm,
            *hole_pattern,
            DVec2::new(plate_width_x.value_mm, plate_depth_y.value_mm),
            dowel_hole_dia.value_mm.max(pin.diameter.value_mm),
            pin.grid,
            FixtureGridHoleKind::ReamedDowel,
        );
    }

    let mut pins_cand = pins.clone();
    if pin.is_reference_datum {
        for existing in &mut pins_cand {
            existing.is_reference_datum = false;
        }
    }
    let pin_id = pin.id.clone();
    let col = pin.grid.col;
    let row = pin.grid.row;
    pins_cand.push(pin);

    validate_plate_slots_or_err(PlateSlotCheck {
        pitch_mm: grid_pitch.value_mm,
        pattern: *hole_pattern,
        plate_width_x: plate_width_x.value_mm,
        plate_depth_y: plate_depth_y.value_mm,
        threaded_hole_dia: threaded_hole_dia.value_mm,
        dowel_hole_dia: dowel_hole_dia.value_mm,
        pins: &pins_cand,
        clamps,
    })?;

    history.record_before_edit("Add Plate Dowel Pin", None, doc);
    let pin_idx = pins_cand.len() - 1;
    if let FixtureKind::FixturePlate { pins, .. } =
        &mut doc.setups[setup_idx].fixtures[fixture_idx].kind
    {
        *pins = pins_cand;
    }
    let setup_id = doc.setups[setup_idx].id.clone();
    let (invalidated_setup_ids, invalidated_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);

    Ok(CommandOutcome::PlateDowelPinAdded {
        setup_idx,
        setup_id,
        fixture_idx,
        fixture_id,
        pin_idx,
        pin_id,
        col,
        row,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_update_plate_dowel_pin(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    fixture_idx: usize,
    pin_idx: usize,
    mut pin: FixturePlatePin,
    snap_to_nearest_valid: bool,
) -> Result<CommandOutcome, CommandError> {
    validate_fixture_idx(doc, setup_idx, fixture_idx)?;
    pin.id = validate_trimmed_id(&pin.id, "plate_hardware")?;
    pin.name = validate_trimmed_name(&pin.name, "plate dowel pin")?;
    validate_plate_pin_fields(&pin)?;

    let fixture = &doc.setups[setup_idx].fixtures[fixture_idx];
    let fixture_id = fixture.id.clone();
    let FixtureKind::FixturePlate {
        hole_pattern,
        grid_pitch,
        origin_xy_wcs,
        plate_width_x,
        plate_depth_y,
        threaded_hole_dia,
        dowel_hole_dia,
        pins,
        clamps,
        ..
    } = &fixture.kind
    else {
        return Err(CommandError::NotAFixturePlate {
            setup_idx,
            fixture_idx,
            fixture_id,
        });
    };

    if pin_idx >= pins.len() {
        return Err(CommandError::PlateHardwareNotFound {
            setup_idx,
            fixture_idx,
            hardware_id: format!("pin_idx:{pin_idx}"),
        });
    }

    if pins
        .iter()
        .enumerate()
        .any(|(i, p)| i != pin_idx && p.id == pin.id)
        || clamps.iter().any(|c| c.id == pin.id)
    {
        return Err(CommandError::DuplicateId {
            entity: "plate_hardware",
            id: pin.id,
        });
    }

    if snap_to_nearest_valid {
        let origin = DVec2::new(origin_xy_wcs[0].value_mm, origin_xy_wcs[1].value_mm);
        pin.grid = snap_plate_coord_if_needed(
            origin,
            grid_pitch.value_mm,
            *hole_pattern,
            DVec2::new(plate_width_x.value_mm, plate_depth_y.value_mm),
            dowel_hole_dia.value_mm.max(pin.diameter.value_mm),
            pin.grid,
            FixtureGridHoleKind::ReamedDowel,
        );
    }

    let mut pins_cand = pins.clone();
    if pin.is_reference_datum {
        for (i, existing) in pins_cand.iter_mut().enumerate() {
            if i != pin_idx {
                existing.is_reference_datum = false;
            }
        }
    }
    let old_pin_id = pins[pin_idx].id.clone();
    let pin_id = pin.id.clone();
    let col = pin.grid.col;
    let row = pin.grid.row;
    pins_cand[pin_idx] = pin;

    validate_plate_slots_or_err(PlateSlotCheck {
        pitch_mm: grid_pitch.value_mm,
        pattern: *hole_pattern,
        plate_width_x: plate_width_x.value_mm,
        plate_depth_y: plate_depth_y.value_mm,
        threaded_hole_dia: threaded_hole_dia.value_mm,
        dowel_hole_dia: dowel_hole_dia.value_mm,
        pins: &pins_cand,
        clamps,
    })?;

    let setup_id = doc.setups[setup_idx].id.clone();
    if pins_cand == *pins {
        return Ok(CommandOutcome::PlateDowelPinUpdated {
            setup_idx,
            setup_id,
            fixture_idx,
            fixture_id,
            pin_idx,
            pin_id,
            col,
            row,
            changed: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    history.record_before_edit("Update Plate Dowel Pin", None, doc);
    if let FixtureKind::FixturePlate { pins, .. } =
        &mut doc.setups[setup_idx].fixtures[fixture_idx].kind
    {
        *pins = pins_cand;
    }
    if old_pin_id != pin_id
        && let WcsOriginMode::FixtureDatumPin {
            fixture_id: ref wcs_fid,
            pin_id: ref mut wcs_pid,
            ..
        } = doc.setups[setup_idx].wcs.origin
        && *wcs_fid == fixture_id
        && *wcs_pid == old_pin_id
    {
        *wcs_pid = pin_id.clone();
    }
    let (invalidated_setup_ids, invalidated_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);

    Ok(CommandOutcome::PlateDowelPinUpdated {
        setup_idx,
        setup_id,
        fixture_idx,
        fixture_id,
        pin_idx,
        pin_id,
        col,
        row,
        changed: true,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_add_plate_clamp(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    fixture_idx: usize,
    mut clamp: FixturePlateClamp,
    snap_to_nearest_valid: bool,
) -> Result<CommandOutcome, CommandError> {
    validate_fixture_idx(doc, setup_idx, fixture_idx)?;
    clamp.name = validate_trimmed_name(&clamp.name, "plate clamp")?;
    validate_plate_clamp_fields(&clamp)?;

    let fixture = &doc.setups[setup_idx].fixtures[fixture_idx];
    let fixture_id = fixture.id.clone();
    let FixtureKind::FixturePlate {
        hole_pattern,
        grid_pitch,
        origin_xy_wcs,
        plate_width_x,
        plate_depth_y,
        threaded_hole_dia,
        dowel_hole_dia,
        pins,
        clamps,
        ..
    } = &fixture.kind
    else {
        return Err(CommandError::NotAFixturePlate {
            setup_idx,
            fixture_idx,
            fixture_id,
        });
    };

    let trimmed_id = clamp.id.trim().to_string();
    if trimmed_id.is_empty() {
        clamp.id = next_unique_plate_hw_id(pins, clamps, "clamp");
    } else {
        if pins.iter().any(|p| p.id == trimmed_id) || clamps.iter().any(|c| c.id == trimmed_id) {
            return Err(CommandError::DuplicateId {
                entity: "plate_hardware",
                id: trimmed_id,
            });
        }
        clamp.id = trimmed_id;
    }

    if snap_to_nearest_valid {
        let origin = DVec2::new(origin_xy_wcs[0].value_mm, origin_xy_wcs[1].value_mm);
        clamp.bolt_grid = snap_plate_coord_if_needed(
            origin,
            grid_pitch.value_mm,
            *hole_pattern,
            DVec2::new(plate_width_x.value_mm, plate_depth_y.value_mm),
            threaded_hole_dia.value_mm,
            clamp.bolt_grid,
            FixtureGridHoleKind::Threaded,
        );
    }

    let mut clamps_cand = clamps.clone();
    let clamp_id = clamp.id.clone();
    let col = clamp.bolt_grid.col;
    let row = clamp.bolt_grid.row;
    clamps_cand.push(clamp);

    validate_plate_slots_or_err(PlateSlotCheck {
        pitch_mm: grid_pitch.value_mm,
        pattern: *hole_pattern,
        plate_width_x: plate_width_x.value_mm,
        plate_depth_y: plate_depth_y.value_mm,
        threaded_hole_dia: threaded_hole_dia.value_mm,
        dowel_hole_dia: dowel_hole_dia.value_mm,
        pins,
        clamps: &clamps_cand,
    })?;

    history.record_before_edit("Add Plate Bolt-Down Clamp", None, doc);
    let clamp_idx = clamps_cand.len() - 1;
    if let FixtureKind::FixturePlate { clamps, .. } =
        &mut doc.setups[setup_idx].fixtures[fixture_idx].kind
    {
        *clamps = clamps_cand;
    }
    let setup_id = doc.setups[setup_idx].id.clone();
    let (invalidated_setup_ids, invalidated_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);

    Ok(CommandOutcome::PlateClampAdded {
        setup_idx,
        setup_id,
        fixture_idx,
        fixture_id,
        clamp_idx,
        clamp_id,
        col,
        row,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_update_plate_clamp(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    fixture_idx: usize,
    clamp_idx: usize,
    mut clamp: FixturePlateClamp,
    snap_to_nearest_valid: bool,
) -> Result<CommandOutcome, CommandError> {
    validate_fixture_idx(doc, setup_idx, fixture_idx)?;
    clamp.id = validate_trimmed_id(&clamp.id, "plate_hardware")?;
    clamp.name = validate_trimmed_name(&clamp.name, "plate clamp")?;
    validate_plate_clamp_fields(&clamp)?;

    let fixture = &doc.setups[setup_idx].fixtures[fixture_idx];
    let fixture_id = fixture.id.clone();
    let FixtureKind::FixturePlate {
        hole_pattern,
        grid_pitch,
        origin_xy_wcs,
        plate_width_x,
        plate_depth_y,
        threaded_hole_dia,
        dowel_hole_dia,
        pins,
        clamps,
        ..
    } = &fixture.kind
    else {
        return Err(CommandError::NotAFixturePlate {
            setup_idx,
            fixture_idx,
            fixture_id,
        });
    };

    if clamp_idx >= clamps.len() {
        return Err(CommandError::PlateHardwareNotFound {
            setup_idx,
            fixture_idx,
            hardware_id: format!("clamp_idx:{clamp_idx}"),
        });
    }

    if clamps
        .iter()
        .enumerate()
        .any(|(i, c)| i != clamp_idx && c.id == clamp.id)
        || pins.iter().any(|p| p.id == clamp.id)
    {
        return Err(CommandError::DuplicateId {
            entity: "plate_hardware",
            id: clamp.id,
        });
    }

    if snap_to_nearest_valid {
        let origin = DVec2::new(origin_xy_wcs[0].value_mm, origin_xy_wcs[1].value_mm);
        clamp.bolt_grid = snap_plate_coord_if_needed(
            origin,
            grid_pitch.value_mm,
            *hole_pattern,
            DVec2::new(plate_width_x.value_mm, plate_depth_y.value_mm),
            threaded_hole_dia.value_mm,
            clamp.bolt_grid,
            FixtureGridHoleKind::Threaded,
        );
    }

    let mut clamps_cand = clamps.clone();
    let clamp_id = clamp.id.clone();
    let col = clamp.bolt_grid.col;
    let row = clamp.bolt_grid.row;
    clamps_cand[clamp_idx] = clamp;

    validate_plate_slots_or_err(PlateSlotCheck {
        pitch_mm: grid_pitch.value_mm,
        pattern: *hole_pattern,
        plate_width_x: plate_width_x.value_mm,
        plate_depth_y: plate_depth_y.value_mm,
        threaded_hole_dia: threaded_hole_dia.value_mm,
        dowel_hole_dia: dowel_hole_dia.value_mm,
        pins,
        clamps: &clamps_cand,
    })?;

    let setup_id = doc.setups[setup_idx].id.clone();
    if clamps_cand == *clamps {
        return Ok(CommandOutcome::PlateClampUpdated {
            setup_idx,
            setup_id,
            fixture_idx,
            fixture_id,
            clamp_idx,
            clamp_id,
            col,
            row,
            changed: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    history.record_before_edit("Update Plate Bolt-Down Clamp", None, doc);
    if let FixtureKind::FixturePlate { clamps, .. } =
        &mut doc.setups[setup_idx].fixtures[fixture_idx].kind
    {
        *clamps = clamps_cand;
    }
    let (invalidated_setup_ids, invalidated_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);

    Ok(CommandOutcome::PlateClampUpdated {
        setup_idx,
        setup_id,
        fixture_idx,
        fixture_id,
        clamp_idx,
        clamp_id,
        col,
        row,
        changed: true,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_remove_plate_hardware(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    fixture_idx: usize,
    hardware_id: String,
) -> Result<CommandOutcome, CommandError> {
    validate_fixture_idx(doc, setup_idx, fixture_idx)?;
    let hw_id = validate_trimmed_id(&hardware_id, "plate_hardware")?;

    let fixture = &doc.setups[setup_idx].fixtures[fixture_idx];
    let fixture_id = fixture.id.clone();
    let FixtureKind::FixturePlate { pins, clamps, .. } = &fixture.kind else {
        return Err(CommandError::NotAFixturePlate {
            setup_idx,
            fixture_idx,
            fixture_id,
        });
    };

    let exists = pins.iter().any(|p| p.id == hw_id) || clamps.iter().any(|c| c.id == hw_id);
    if !exists {
        return Err(CommandError::PlateHardwareNotFound {
            setup_idx,
            fixture_idx,
            hardware_id: hw_id,
        });
    }

    history.record_before_edit("Remove Plate Hardware", None, doc);
    if let FixtureKind::FixturePlate { pins, clamps, .. } =
        &mut doc.setups[setup_idx].fixtures[fixture_idx].kind
    {
        pins.retain(|p| p.id != hw_id);
        clamps.retain(|c| c.id != hw_id);
    }

    let mut cleared_wcs_pin_datum = false;
    if let WcsOriginMode::FixtureDatumPin {
        fixture_id: ref wcs_fid,
        pin_id: ref wcs_pid,
        ..
    } = doc.setups[setup_idx].wcs.origin
        && *wcs_fid == fixture_id
        && *wcs_pid == hw_id
    {
        doc.setups[setup_idx].wcs.origin = WcsOriginMode::default();
        cleared_wcs_pin_datum = true;
    }

    let setup_id = doc.setups[setup_idx].id.clone();
    let (invalidated_setup_ids, invalidated_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);

    Ok(CommandOutcome::PlateHardwareRemoved {
        setup_idx,
        setup_id,
        fixture_idx,
        fixture_id,
        hardware_id: hw_id,
        cleared_wcs_pin_datum,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

// ── D4 Command Handlers (13..15: Workholding Wizards) ──────────────────────────────────────────

fn resolve_wizard_cad<'a>(
    doc: &ProjectDocument,
    setup_idx: usize,
    ctx: &'a QueryContext<'a>,
    command: &'static str,
) -> Result<Cow<'a, CadDocument>, CommandError> {
    if let Some(cad_docs) = ctx.cad_docs
        && !cad_docs.is_empty()
    {
        if let Ok(composed) = compose_setup_cad_document(doc, setup_idx, cad_docs)
            && composed.doc.has_3d_geometry()
        {
            return Ok(Cow::Owned(composed.doc));
        }
        if let Some(first_part) = doc
            .models
            .iter()
            .find(|m| m.role.is_part())
            .and_then(|m| cad_docs.get(&m.id))
            && first_part.has_3d_geometry()
        {
            return Ok(Cow::Borrowed(first_part));
        }
        if let Some(any) = cad_docs.values().find(|d| d.has_3d_geometry()) {
            return Ok(Cow::Borrowed(any));
        }
    }
    if let Some(primary) = ctx.primary_cad
        && primary.has_3d_geometry()
    {
        return Ok(Cow::Borrowed(primary));
    }
    Err(CommandError::MissingCadContext { command })
}

pub(crate) fn handle_apply_flip_jig_wizard(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    mut config: FlipJigConfig,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    let cad_doc = resolve_wizard_cad(doc, setup_idx, ctx, "ApplyFlipJigWizard")?;

    // Auto-pick compatible dowel-pin cutter when unset, or fill missing diameter from doc.tools.
    if config.pin_tool_id.is_none() {
        let hole_dia = config.pin_diameter_mm + config.pin_fit_clearance_mm;
        let (tid, dia) = pick_pin_tool(&doc.tools, hole_dia);
        config.pin_tool_id = tid;
        config.pin_tool_diameter_mm = dia;
    } else if config.pin_tool_diameter_mm.is_none()
        && let Some(ref tid) = config.pin_tool_id
        && let Some(tool) = doc.tool(tid)
    {
        config.pin_tool_diameter_mm = Some(tool.geometry.cutting_diameter_mm());
    }

    // Allocate globally unique Setup IDs & next unused secondary WCS slot when colliding.
    let s2_base = config
        .setup2_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("setup_2_flip")
        .to_string();
    config.setup2_id = Some(next_unique_setup_id_with_base(doc, &s2_base));
    if doc
        .setups
        .iter()
        .any(|s| s.wcs_slot == config.setup2_wcs_slot)
    {
        config.setup2_wcs_slot = next_work_offset_slot(doc);
    }

    let sb_base = config
        .spoilboard_setup_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("setup_spoilboard_pins")
        .to_string();
    config.spoilboard_setup_id = Some(next_unique_setup_id_with_base(doc, &sb_base));

    let plan = build_two_sided_flip_jig(
        &cad_doc,
        &doc.setups[setup_idx],
        &doc.sketches,
        doc.display_units,
        &config,
    )
    .map_err(|e| CommandError::WizardFailed {
        wizard: "flip_jig",
        reason: e.to_string(),
    })?;

    let flip_axis = plan.flip_axis;
    let flip_centerline_mm = plan.flip_centerline_mm;
    let hole_diameter_mm = plan.hole_diameter_mm;
    let pin_centers_setup1_wcs: Vec<[f64; 2]> = plan
        .pin_centers_setup1_wcs
        .iter()
        .map(|p| [p.x, p.y])
        .collect();
    let pin_centers_setup2_wcs: Vec<[f64; 2]> = plan
        .pin_centers_setup2_wcs
        .iter()
        .map(|p| [p.x, p.y])
        .collect();
    let max_symmetry_error_mm = plan.max_symmetry_error_mm;
    let min_part_clearance_mm = plan.min_part_clearance_mm;
    let pin_sketch_entity_count = plan.pin_sketch.entities.len();
    let has_spoilboard = plan.spoilboard_setup.is_some();

    history.record_before_edit("Apply Flip-Jig Wizard", None, doc);
    let sketch_count_before = doc.sketches.len();
    let flip_setup_idx =
        apply_flip_jig_plan(doc, setup_idx, plan).ok_or_else(|| CommandError::WizardFailed {
            wizard: "flip_jig",
            reason: "failed to apply flip-jig plan".to_string(),
        })?;

    let pin_sketch_id = doc
        .sketches
        .get(sketch_count_before)
        .map(|s| s.id.clone())
        .unwrap_or_default();
    let flip_setup_id = doc.setups[flip_setup_idx].id.clone();
    let flip_setup_name = doc.setups[flip_setup_idx].name.clone();
    let (spoilboard_setup_idx, spoilboard_setup_id) =
        if has_spoilboard && let Some(sb) = doc.setups.get(flip_setup_idx + 1) {
            (Some(flip_setup_idx + 1), Some(sb.id.clone()))
        } else {
            (None, None)
        };

    let mut created_op_ids = Vec::new();
    if let Some(op) = doc.setups[setup_idx].operations.first() {
        created_op_ids.push(op.id.clone());
    }
    for op in &doc.setups[flip_setup_idx].operations {
        created_op_ids.push(op.id.clone());
    }
    if let Some(sb_idx) = spoilboard_setup_idx {
        for op in &doc.setups[sb_idx].operations {
            created_op_ids.push(op.id.clone());
        }
    }

    let (invalidated_setup_ids, _) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);

    Ok(CommandOutcome::FlipJigWizardApplied {
        setup_idx,
        flip_setup_idx,
        flip_setup_id,
        flip_setup_name,
        spoilboard_setup_idx,
        spoilboard_setup_id,
        pin_sketch_id,
        pin_sketch_entity_count,
        flip_axis,
        flip_centerline_mm,
        hole_diameter_mm,
        pin_centers_setup1_wcs,
        pin_centers_setup2_wcs,
        max_symmetry_error_mm,
        min_part_clearance_mm,
        created_op_ids,
        invalidated_setup_ids,
    })
}

pub(crate) fn handle_apply_soft_jaw_wizard(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    mut config: SoftJawConfig,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    let cad_doc = resolve_wizard_cad(doc, setup_idx, ctx, "ApplySoftJawWizard")?;

    let default_em = pick_flat_endmill_id(&doc.tools);
    if config.roughing_tool_id.is_none() {
        config.roughing_tool_id = default_em.clone();
    }
    if config.finishing_tool_id.is_none() {
        config.finishing_tool_id = default_em;
    }

    let setup_base = config
        .setup_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("setup_soft_jaws")
        .to_string();
    config.setup_id = Some(next_unique_setup_id_with_base(doc, &setup_base));
    if doc.setups.iter().any(|s| s.wcs_slot == config.wcs_slot) {
        config.wcs_slot = next_work_offset_slot(doc);
    }

    let mut plan = build_soft_jaw_plan(
        &cad_doc,
        &doc.setups[setup_idx],
        &doc.sketches,
        doc.display_units,
        &config,
    )
    .map_err(|e| CommandError::WizardFailed {
        wizard: "soft_jaws",
        reason: e.to_string(),
    })?;

    let jaw_width_mm = plan.jaw_width_mm;
    let jaw_depth_mm = plan.jaw_depth_mm;
    let jaw_height_mm = plan.jaw_height_mm;
    let grip_depth_mm = plan.grip_depth_mm;
    let part_clearance_mm = plan.part_clearance_mm;
    let corner_relief_count = plan.corner_relief_count;
    let has_both_pockets =
        !plan.fixed_pocket_2d.regions.is_empty() && !plan.movable_pocket_2d.regions.is_empty();
    let fixed_jaw_triangle_count = plan.fixed_jaw_triangle_count;
    let movable_jaw_triangle_count = plan.movable_jaw_triangle_count;
    let fixed_jaw_stl = plan.fixed_jaw_stl.take();
    let movable_jaw_stl = plan.movable_jaw_stl.take();

    let (jaw_setup_idx, jaw_setup_id, jaw_setup_name, sketch_id, created_op_ids) =
        if plan.machining_setup.is_some() {
            history.record_before_edit("Apply Soft-Jaw Wizard", None, doc);
            let sketch_count_before = doc.sketches.len();
            let new_idx = apply_soft_jaw_plan(doc, plan);
            let sk_id = (doc.sketches.len() > sketch_count_before)
                .then(|| doc.sketches[sketch_count_before].id.clone());
            if let Some(idx) = new_idx {
                let s = &doc.setups[idx];
                let op_ids = s.operations.iter().map(|o| o.id.clone()).collect();
                (
                    Some(idx),
                    Some(s.id.clone()),
                    Some(s.name.clone()),
                    sk_id,
                    op_ids,
                )
            } else {
                (None, None, None, sk_id, Vec::new())
            }
        } else {
            (None, None, None, None, Vec::new())
        };

    let invalidated_setup_ids = if jaw_setup_idx.is_some() {
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx)
            .0
    } else {
        Vec::new()
    };

    Ok(CommandOutcome::SoftJawWizardApplied {
        setup_idx,
        jaw_setup_idx,
        jaw_setup_id,
        jaw_setup_name,
        sketch_id,
        jaw_width_mm,
        jaw_depth_mm,
        jaw_height_mm,
        grip_depth_mm,
        part_clearance_mm,
        corner_relief_count,
        has_both_pockets,
        fixed_jaw_triangle_count,
        movable_jaw_triangle_count,
        fixed_jaw_stl,
        movable_jaw_stl,
        created_op_ids,
        invalidated_setup_ids,
    })
}

pub(crate) fn handle_apply_fixture_plate_wizard(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    mut config: FixturePlateWorkflowConfig,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    let cad_doc = resolve_wizard_cad(doc, setup_idx, ctx, "ApplyFixturePlateWizard")?;

    // Auto-pick compatible pin & milling tools when unset.
    if config.pin_tool_id.is_none() {
        let hole_dia = config.pin_diameter_mm + config.pin_fit_clearance_mm;
        let (tid, dia) = pick_pin_tool(&doc.tools, hole_dia);
        config.pin_tool_id = tid;
        config.pin_tool_diameter_mm = dia;
    } else if config.pin_tool_diameter_mm.is_none()
        && let Some(ref tid) = config.pin_tool_id
        && let Some(tool) = doc.tool(tid)
    {
        config.pin_tool_diameter_mm = Some(tool.geometry.cutting_diameter_mm());
    }

    if config.milling_tool_id.is_none() {
        if let Some(tid) = pick_flat_endmill_id(&doc.tools) {
            config.milling_tool_diameter_mm =
                doc.tool(&tid).map(|t| t.geometry.cutting_diameter_mm());
            config.milling_tool_id = Some(tid);
        }
    } else if config.milling_tool_diameter_mm.is_none()
        && let Some(ref tid) = config.milling_tool_id
        && let Some(tool) = doc.tool(tid)
    {
        config.milling_tool_diameter_mm = Some(tool.geometry.cutting_diameter_mm());
    }

    let vise_base = config
        .vise_prep_setup_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("setup_0_vise_dowel_prep")
        .to_string();
    config.vise_prep_setup_id = Some(next_unique_setup_id_with_base(doc, &vise_base));

    let s2_base = config
        .setup2_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("setup_2_plate_flip")
        .to_string();
    config.setup2_id = Some(next_unique_setup_id_with_base(doc, &s2_base));
    if doc
        .setups
        .iter()
        .any(|s| s.wcs_slot == config.setup2_wcs_slot)
    {
        config.setup2_wcs_slot = next_work_offset_slot(doc);
    }

    let plan = build_fixture_plate_workflow(
        &cad_doc,
        &doc.setups[setup_idx],
        &doc.sketches,
        &doc.tools,
        doc.display_units,
        &config,
    )
    .map_err(|e| CommandError::WizardFailed {
        wizard: "fixture_plate",
        reason: e.to_string(),
    })?;

    let grid_pitch_mm = plan.grid_pitch_mm;
    let pin_spacing_mm = plan.pin_spacing_mm;
    let max_flip_alignment_error_mm = plan.max_flip_alignment_error_mm;
    let pin_grid_coords: Vec<[i32; 2]> = plan
        .pin_grid_coords
        .iter()
        .map(|g| [g.col, g.row])
        .collect();
    let setup2_pin_grid_coords: Vec<[i32; 2]> = plan
        .setup2_pin_grid_coords
        .iter()
        .map(|g| [g.col, g.row])
        .collect();
    let clamp_grid_coords: Vec<[i32; 2]> = plan
        .clamp_grid_coords
        .iter()
        .map(|g| [g.col, g.row])
        .collect();
    let pin_count = pin_grid_coords.len();
    let clamp_count = clamp_grid_coords.len();

    let mut candidate = doc.clone();
    let report =
        apply_fixture_plate_workflow_plan(&mut candidate, setup_idx, plan).map_err(|e| {
            CommandError::WizardFailed {
                wizard: "fixture_plate",
                reason: e.to_string(),
            }
        })?;

    history.record_before_edit("Apply Fixture-Plate Flip Wizard", None, doc);
    *doc = candidate;

    let setup1_idx = report.setup1_idx;
    let flip_setup_idx = report.setup2_idx;
    let flip_setup_id = doc.setups[flip_setup_idx].id.clone();
    let fixture_id = report.setup1_plate_fixture_id.clone();
    let (invalidated_setup_ids, _) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup1_idx);

    Ok(CommandOutcome::FixturePlateWizardApplied {
        setup_idx: setup1_idx,
        report,
        fixture_id,
        flip_setup_idx,
        flip_setup_id,
        grid_pitch_mm,
        pin_spacing_mm,
        max_flip_alignment_error_mm,
        pin_grid_coords,
        setup2_pin_grid_coords,
        clamp_grid_coords,
        pin_count,
        clamp_count,
        invalidated_setup_ids,
    })
}
