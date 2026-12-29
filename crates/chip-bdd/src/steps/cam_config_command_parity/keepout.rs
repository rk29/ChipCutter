//! D3 Keep-Out / Shared Avoid Region command parity BDD steps
//! (`behavior/setups/keepout_region_command_parity.feature`).

use chip_cam::{
    GeometrySelectionItem, OperationKind, OperationStatus, RestMachiningMode, WorkOffsetSlot,
};
use chip_math::ParamLength;
use chip_project::{
    CommandOutcome, ProjectCommand, ProjectDocument, SelectionEditMode, SelectionTarget,
};

use crate::{
    builders::{
        geometry::make_rect_sketch,
        world_context::{
            ContextCutterClass, ContextSetupKind, ContextStockPreset, add_contextual_setup,
            append_contextual_operation,
        },
    },
    context::SetupTag,
    driver::cam_config_commands_types::{
        CamConfigCommandOutcome, CamConfigCommandRequest, P55KeepOutFaultObs,
    },
    registry::{StepError, StepRegistry},
    steps::params::{KeepOutChange, KeepOutFault},
    template::StepArgs,
    world::BddWorld,
};

const TOL_MM: f64 = 1e-4;

/// Registers all D3 Keep-Out Region parity steps.
pub fn register(reg: &mut StepRegistry) {
    // Given
    reg.given(
        "a sketched keep-out boundary on the part",
        given_sketched_keepout_boundary,
    );
    reg.given(
        "a shared keep-out region linked to the roughing operation",
        given_shared_keepout_linked_to_roughing,
    );
    reg.given(
        "an independent second 3-axis setup with a facing operation",
        given_independent_second_setup_with_facing,
    );
    reg.given(
        "an unlinked shared keep-out region in the project",
        given_unlinked_shared_keepout,
    );
    reg.given(
        "a local keep-out region configured on the contour operation",
        given_local_keepout_on_contour,
    );
    reg.given(
        "a shared keep-out region linked to the contour operation",
        given_shared_keepout_linked_to_contour,
    );
    reg.given(
        "a shared keep-out region in the project",
        given_unlinked_shared_keepout,
    );
    reg.given(
        "a shared keep-out region linked to the facing operation",
        given_shared_keepout_linked_to_facing,
    );
    reg.given(
        "the shared keep-out region has been removed from the project",
        given_shared_keepout_removed,
    );

    // When
    reg.when_template(
        "I create a shared keep-out region with {radial:VarNum} mm radial clearance and {axial:VarNum} mm axial clearance",
        when_create_shared_keepout,
    );
    reg.when_param(
        "I apply the {change:KeepOutChange} shared keep-out action",
        when_apply_shared_keepout_change,
    );
    reg.when(
        "I apply the shared keep-out region to all operations in the active setup",
        when_apply_shared_keepout_to_all_ops,
    );
    reg.when(
        "I promote the contour operation local keep-out to a shared keep-out region",
        when_promote_contour_local_keepout,
    );
    reg.when(
        "I detach the shared keep-out region into a local keep-out on the contour operation",
        when_detach_shared_keepout_to_contour,
    );
    reg.when_param(
        "I submit an invalid {fault:KeepOutFault} shared keep-out request",
        when_submit_invalid_keepout_fault,
    );

    // Then
    reg.then_template(
        "the project contains {count:usize} shared keep-out region(s)",
        then_project_contains_n_keepouts,
    );
    reg.then_template(
        "the shared keep-out region has {radial:VarNum} mm radial clearance",
        then_keepout_has_radial_clearance,
    );
    reg.then_template(
        "the shared keep-out region has {axial:VarNum} mm axial clearance",
        then_keepout_has_axial_clearance,
    );
    reg.then(
        "the linked roughing operation is flagged out of date",
        then_linked_roughing_op_out_of_date,
    );
    reg.then(
        "the operation in the unrelated setup remains up to date",
        then_unrelated_setup_op_clean,
    );
    reg.then(
        "every operation in the active setup links the shared keep-out region",
        then_every_active_setup_op_links_keepout,
    );
    reg.then(
        "every operation in the active setup is flagged out of date",
        then_every_active_setup_op_out_of_date,
    );
    reg.then(
        "the contour operation links the promoted shared keep-out region",
        then_contour_links_promoted_keepout,
    );
    reg.then(
        "the contour operation has no remaining local keep-out geometry",
        then_contour_has_no_local_keepout,
    );
    reg.then(
        "the contour operation no longer links the shared keep-out region",
        then_contour_no_longer_links_keepout,
    );
    reg.then(
        "the contour operation holds the copied local keep-out geometry",
        then_contour_holds_copied_local_keepout,
    );
    reg.then_param(
        "the shared keep-out request is rejected with a {fault:KeepOutFault} error",
        then_keepout_rejected_with_fault,
    );
    reg.then(
        "the project shared keep-out list remains unchanged",
        then_project_keepout_list_unchanged,
    );
    reg.then(
        "the facing operation links the restored shared keep-out region",
        then_facing_links_restored_keepout,
    );
}

// ── Shared Setup Helpers ─────────────────────────────────────────────────────────────────────────

fn ensure_keepout_sketch(world: &mut BddWorld) -> Result<String, StepError> {
    if let Some(existing) = world.cam_config_commands.keepout_sketch_id.clone() {
        return Ok(existing);
    }
    let mut project = world.edit_project_doc()?;
    let setup_id = project
        .setups
        .first()
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("primary setup".to_string()))?;
    let sketch_id = "sk_keepout_zone".to_string();
    let layer = make_rect_sketch(
        &sketch_id,
        "Keep-Out Boundary",
        &setup_id,
        11.0,
        8.0,
        4.0,
        4.0,
    );
    project.sketches.push(layer);
    drop(project);
    world.cam_config_commands.keepout_sketch_id = Some(sketch_id.clone());
    Ok(sketch_id)
}

fn find_op_idx_by_kind(
    project: &ProjectDocument,
    setup_idx: usize,
    kind: OperationKind,
) -> Result<usize, StepError> {
    project
        .setups
        .get(setup_idx)
        .and_then(|s| s.operations.iter().position(|o| o.kind == kind))
        .ok_or_else(|| StepError::MissingState(format!("{kind:?} operation in setup #{setup_idx}")))
}

// ── Given ────────────────────────────────────────────────────────────────────────────────────────

fn given_sketched_keepout_boundary(world: &mut BddWorld) -> Result<(), StepError> {
    let sk_id = ensure_keepout_sketch(world)?;
    world.record_observation("keepout_sketch_id", sk_id);
    Ok(())
}

fn given_shared_keepout_linked_to_roughing(world: &mut BddWorld) -> Result<(), StepError> {
    let sk_id = ensure_keepout_sketch(world)?;
    let setup_idx = world.active_setup_idx;
    let (rough_idx, rest_id) = {
        let proj = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup = &proj.setups[setup_idx];
        let rough_idx = setup
            .operations
            .iter()
            .position(|o| {
                o.kind == OperationKind::Pocket2D
                    && !matches!(
                        o.passes.rest_machining.mode,
                        RestMachiningMode::FromPrecedingOperations { .. }
                    )
            })
            .unwrap_or(0);
        let rest_id = setup
            .operations
            .iter()
            .find(|o| {
                matches!(
                    o.passes.rest_machining.mode,
                    RestMachiningMode::FromPrecedingOperations { .. }
                )
            })
            .map(|o| o.id.clone());
        (rough_idx, rest_id)
    };
    let out = world.execute_project_command(ProjectCommand::AddSharedKeepOut {
        id: Some("ko_clamp".to_string()),
        name: Some("Clamp Keep-Out".to_string()),
        selections: vec![GeometrySelectionItem::SketchLayerAll {
            sketch_id: sk_id,
            sub_layer: None,
            reverse: false,
            side_flip: false,
        }],
        fixture_ids: Vec::new(),
        radial_clearance: Some(ParamLength::from_mm(2.0)),
        axial_clearance: Some(ParamLength::from_mm(1.0)),
        suppressed: false,
        insert_at: None,
        link_to_op: Some((setup_idx, rough_idx)),
    })?;
    let CommandOutcome::SharedKeepOutAdded { region_id, .. } = out else {
        return Err(StepError::Execution(
            "unexpected AddSharedKeepOut outcome".to_string(),
        ));
    };
    world.cam_config_commands.keepout_region_id = Some(region_id);
    world.cam_config_commands.rough_op_idx = Some(rough_idx);
    if let Some(rid) = rest_id {
        world.lifecycle_commands.rest_op_id = Some(rid);
    }
    Ok(())
}

fn given_independent_second_setup_with_facing(world: &mut BddWorld) -> Result<(), StepError> {
    let second_idx = add_contextual_setup(
        world,
        ContextSetupKind::ThreeAxis,
        ContextStockPreset::RectangularBox,
        Some(SetupTag::Secondary),
    )?;
    world.execute_project_command(chip_project::ProjectCommand::ConfigureSetupWcs {
        setup_idx: second_idx,
        wcs_slot: Some(WorkOffsetSlot::G55),
        wcs: None,
        heights: None,
        emit_probe_datum_macro: None,
    })?;
    let _ = append_contextual_operation(
        world,
        OperationKind::Facing,
        "Unrelated Setup Facing",
        Some(ContextCutterClass::FlatEndmill),
        None,
    )?;
    world.cam_config_commands.unrelated_setup_idx = Some(second_idx);
    // Keep active setup pointing to Setup 0 so downstream assertions inspect Setup 0 cleanly.
    world.set_active_setup(0);
    Ok(())
}

fn given_unlinked_shared_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    let sk_id = ensure_keepout_sketch(world)?;
    let out = world.execute_project_command(ProjectCommand::AddSharedKeepOut {
        id: Some("ko_shared_1".to_string()),
        name: Some("Shared Clamp Keep-Out".to_string()),
        selections: vec![GeometrySelectionItem::SketchLayerAll {
            sketch_id: sk_id,
            sub_layer: None,
            reverse: false,
            side_flip: false,
        }],
        fixture_ids: Vec::new(),
        radial_clearance: Some(ParamLength::from_mm(2.0)),
        axial_clearance: Some(ParamLength::from_mm(1.0)),
        suppressed: false,
        insert_at: None,
        link_to_op: None,
    })?;
    let CommandOutcome::SharedKeepOutAdded { region_id, .. } = out else {
        return Err(StepError::Execution(
            "unexpected AddSharedKeepOut outcome".to_string(),
        ));
    };
    world.cam_config_commands.keepout_region_id = Some(region_id);
    Ok(())
}

fn given_local_keepout_on_contour(world: &mut BddWorld) -> Result<(), StepError> {
    let sk_id = ensure_keepout_sketch(world)?;
    let setup_idx = world.active_setup_idx;
    let op_idx = {
        let proj = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        find_op_idx_by_kind(proj, setup_idx, OperationKind::Contour2D)?
    };
    let _ = world.execute_project_command(ProjectCommand::SetOperationSelections {
        setup_idx,
        op_idx,
        target: SelectionTarget::LocalAvoid,
        mode: SelectionEditMode::Replace,
        items: vec![GeometrySelectionItem::SketchLayerAll {
            sketch_id: sk_id,
            sub_layer: None,
            reverse: false,
            side_flip: false,
        }],
    })?;
    world.cam_config_commands.contour_op_idx = Some(op_idx);
    Ok(())
}

fn given_shared_keepout_linked_to_contour(world: &mut BddWorld) -> Result<(), StepError> {
    let sk_id = ensure_keepout_sketch(world)?;
    let setup_idx = world.active_setup_idx;
    let op_idx = {
        let proj = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        find_op_idx_by_kind(proj, setup_idx, OperationKind::Contour2D)?
    };
    let item = GeometrySelectionItem::SketchLayerAll {
        sketch_id: sk_id,
        sub_layer: None,
        reverse: false,
        side_flip: false,
    };
    let out = world.execute_project_command(ProjectCommand::AddSharedKeepOut {
        id: Some("ko_contour".to_string()),
        name: Some("Contour Keep-Out".to_string()),
        selections: vec![item.clone()],
        fixture_ids: Vec::new(),
        radial_clearance: Some(ParamLength::from_mm(2.0)),
        axial_clearance: Some(ParamLength::from_mm(1.0)),
        suppressed: false,
        insert_at: None,
        link_to_op: Some((setup_idx, op_idx)),
    })?;
    let CommandOutcome::SharedKeepOutAdded { region_id, .. } = out else {
        return Err(StepError::Execution(
            "unexpected AddSharedKeepOut outcome".to_string(),
        ));
    };
    world.cam_config_commands.keepout_region_id = Some(region_id);
    world.cam_config_commands.contour_op_idx = Some(op_idx);
    world.cam_config_commands.detached_expected_selections = vec![item];
    Ok(())
}

fn given_shared_keepout_linked_to_facing(world: &mut BddWorld) -> Result<(), StepError> {
    let sk_id = ensure_keepout_sketch(world)?;
    let setup_idx = world.active_setup_idx;
    let op_idx = {
        let proj = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        find_op_idx_by_kind(proj, setup_idx, OperationKind::Facing)?
    };
    let out = world.execute_project_command(ProjectCommand::AddSharedKeepOut {
        id: Some("ko_facing".to_string()),
        name: Some("Facing Keep-Out".to_string()),
        selections: vec![GeometrySelectionItem::SketchLayerAll {
            sketch_id: sk_id,
            sub_layer: None,
            reverse: false,
            side_flip: false,
        }],
        fixture_ids: Vec::new(),
        radial_clearance: Some(ParamLength::from_mm(2.0)),
        axial_clearance: Some(ParamLength::from_mm(1.0)),
        suppressed: false,
        insert_at: None,
        link_to_op: Some((setup_idx, op_idx)),
    })?;
    let CommandOutcome::SharedKeepOutAdded { region_id, .. } = out else {
        return Err(StepError::Execution(
            "unexpected AddSharedKeepOut outcome".to_string(),
        ));
    };
    world.cam_config_commands.keepout_region_id = Some(region_id);
    world.cam_config_commands.facing_op_idx = Some(op_idx);
    Ok(())
}

fn given_shared_keepout_removed(world: &mut BddWorld) -> Result<(), StepError> {
    world.prefix_cache_eligible = false;
    let region_id = world
        .cam_config_commands
        .keepout_region_id
        .clone()
        .ok_or_else(|| StepError::MissingState("keepout_region_id".to_string()))?;
    let _ = world
        .dispatch_cam_config_command(CamConfigCommandRequest::RemoveSharedKeepOut { region_id })?;
    world.cam_config_commands.has_pending_undo = true;
    Ok(())
}

// ── When ─────────────────────────────────────────────────────────────────────────────────────────

fn when_create_shared_keepout(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let radial = args.var_num("radial")?;
    let axial = args.var_num("axial")?;
    let sketch_id = world
        .cam_config_commands
        .keepout_sketch_id
        .clone()
        .ok_or_else(|| StepError::MissingState("keepout_sketch_id".to_string()))?;
    match world.dispatch_cam_config_command(CamConfigCommandRequest::CreateSharedKeepOut {
        name: "Workholding Clamp Zone".to_string(),
        sketch_id,
        radial_clearance_mm: radial,
        axial_clearance_mm: axial,
    })? {
        CamConfigCommandOutcome::KeepOutCreated { region_id } => {
            world.cam_config_commands.keepout_region_id = Some(region_id.clone());
            world.record_observation(
                "created_keepout",
                format!("{region_id} radial={radial:.3}mm axial={axial:.3}mm"),
            );
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected CreateSharedKeepOut outcome: {other:?}"
        ))),
    }
}

fn when_apply_shared_keepout_change(
    world: &mut BddWorld,
    change: KeepOutChange,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let rough_op_idx = world.cam_config_commands.rough_op_idx.unwrap_or(0);
    let region_id = world
        .cam_config_commands
        .keepout_region_id
        .clone()
        .ok_or_else(|| StepError::MissingState("keepout_region_id".to_string()))?;
    let _ =
        world.dispatch_cam_config_command(CamConfigCommandRequest::ApplySharedKeepOutChange {
            setup_idx,
            rough_op_idx,
            region_id,
            change,
        })?;
    world.record_observation("keepout_change", format!("{change:?}"));
    Ok(())
}

fn when_apply_shared_keepout_to_all_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let region_id = world
        .cam_config_commands
        .keepout_region_id
        .clone()
        .ok_or_else(|| StepError::MissingState("keepout_region_id".to_string()))?;
    let _ = world.dispatch_cam_config_command(
        CamConfigCommandRequest::ApplySharedKeepOutToAllSetupOps {
            setup_idx,
            region_id,
        },
    )?;
    Ok(())
}

fn when_promote_contour_local_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let op_idx = world.cam_config_commands.contour_op_idx.unwrap_or(0);
    match world.dispatch_cam_config_command(
        CamConfigCommandRequest::PromoteLocalKeepOutToShared {
            setup_idx,
            op_idx,
            name: "Promoted Contour Keep-Out".to_string(),
        },
    )? {
        CamConfigCommandOutcome::KeepOutPromoted { region_id } => {
            world.cam_config_commands.promoted_region_id = Some(region_id.clone());
            world.record_observation("promoted_keepout_id", region_id);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected PromoteLocalKeepOutToShared outcome: {other:?}"
        ))),
    }
}

fn when_detach_shared_keepout_to_contour(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let op_idx = world.cam_config_commands.contour_op_idx.unwrap_or(0);
    let region_id = world
        .cam_config_commands
        .keepout_region_id
        .clone()
        .ok_or_else(|| StepError::MissingState("keepout_region_id".to_string()))?;
    let _ =
        world.dispatch_cam_config_command(CamConfigCommandRequest::DetachSharedKeepOutToLocal {
            setup_idx,
            op_idx,
            region_id,
        })?;
    Ok(())
}

fn when_submit_invalid_keepout_fault(
    world: &mut BddWorld,
    fault: KeepOutFault,
) -> Result<(), StepError> {
    let existing_region_id = world
        .cam_config_commands
        .keepout_region_id
        .clone()
        .ok_or_else(|| StepError::MissingState("keepout_region_id".to_string()))?;
    match world.dispatch_cam_config_command(CamConfigCommandRequest::SubmitInvalidKeepOutFault {
        existing_region_id,
        fault,
    })? {
        CamConfigCommandOutcome::KeepOutFaultRejected(obs) => {
            world.record_observation("keepout_fault_error", obs.error_message.clone());
            world.cam_config_commands.keepout_fault = Some(obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected keepout fault outcome: {other:?}"
        ))),
    }
}

// ── Verifiers (public for deterministic negative unit tests) ─────────────────────────────────────

/// Verifies `project.avoid_regions.len() == expected_count`.
pub fn verify_keepout_count(
    project: &ProjectDocument,
    expected_count: usize,
) -> Result<(), StepError> {
    if project.avoid_regions.len() != expected_count {
        return Err(StepError::Assertion(format!(
            "project has {} shared keep-out region(s), expected {expected_count}",
            project.avoid_regions.len()
        )));
    }
    Ok(())
}

/// Verifies `region_id` has radial clearance equal to `expected_mm`.
pub fn verify_keepout_radial_clearance(
    project: &ProjectDocument,
    region_id: &str,
    expected_mm: f64,
) -> Result<(), StepError> {
    let region = project
        .avoid_region(region_id)
        .ok_or_else(|| StepError::Assertion(format!("missing shared keep-out '{region_id}'")))?;
    let actual = region
        .radial_clearance
        .as_ref()
        .map(|p| p.value_mm)
        .ok_or_else(|| {
            StepError::Assertion(format!("keep-out '{region_id}' missing radial_clearance"))
        })?;
    if (actual - expected_mm).abs() > TOL_MM {
        return Err(StepError::Assertion(format!(
            "keep-out '{region_id}' radial_clearance={actual:.4} mm != expected {expected_mm:.4} mm"
        )));
    }
    Ok(())
}

/// Verifies `region_id` has axial clearance equal to `expected_mm`.
pub fn verify_keepout_axial_clearance(
    project: &ProjectDocument,
    region_id: &str,
    expected_mm: f64,
) -> Result<(), StepError> {
    let region = project
        .avoid_region(region_id)
        .ok_or_else(|| StepError::Assertion(format!("missing shared keep-out '{region_id}'")))?;
    let actual = region
        .axial_clearance
        .as_ref()
        .map(|p| p.value_mm)
        .ok_or_else(|| {
            StepError::Assertion(format!("keep-out '{region_id}' missing axial_clearance"))
        })?;
    if (actual - expected_mm).abs() > TOL_MM {
        return Err(StepError::Assertion(format!(
            "keep-out '{region_id}' axial_clearance={actual:.4} mm != expected {expected_mm:.4} mm"
        )));
    }
    Ok(())
}

/// Verifies operation `(setup_idx, op_idx)` is `OperationStatus::Dirty`.
pub fn verify_op_dirty(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
    label: &str,
) -> Result<(), StepError> {
    let op = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.operations.get(op_idx))
        .ok_or_else(|| {
            StepError::Assertion(format!("missing {label} op ({setup_idx},{op_idx})"))
        })?;
    if !matches!(op.runtime_status, OperationStatus::Dirty) {
        return Err(StepError::Assertion(format!(
            "{label} op '{}' expected Dirty, found {:?}",
            op.id, op.runtime_status
        )));
    }
    Ok(())
}

/// Verifies every operation in `project.setups[setup_idx]` remains `OperationStatus::Clean`.
pub fn verify_setup_ops_clean(
    project: &ProjectDocument,
    setup_idx: usize,
    label: &str,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing {label} setup #{setup_idx}")))?;
    if setup.operations.is_empty() {
        return Err(StepError::Assertion(format!(
            "{label} setup '{}' has zero operations",
            setup.id
        )));
    }
    for op in &setup.operations {
        if !matches!(op.runtime_status, OperationStatus::Clean) {
            return Err(StepError::Assertion(format!(
                "{label} setup '{}' op '{}' expected Clean, found {:?}",
                setup.id, op.id, op.runtime_status
            )));
        }
    }
    Ok(())
}

/// Verifies every operation in `project.setups[setup_idx]` links `region_id`.
pub fn verify_every_setup_op_links_keepout(
    project: &ProjectDocument,
    setup_idx: usize,
    region_id: &str,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    if setup.operations.is_empty() {
        return Err(StepError::Assertion(
            "setup has zero operations".to_string(),
        ));
    }
    for op in &setup.operations {
        if !op.avoid.shared_region_ids.iter().any(|id| id == region_id) {
            return Err(StepError::Assertion(format!(
                "op '{}' does not link shared keep-out '{region_id}'",
                op.id
            )));
        }
    }
    Ok(())
}

/// Verifies whether operation `(setup_idx, op_idx)` links `region_id`.
pub fn verify_op_keepout_link(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
    region_id: &str,
    expected_linked: bool,
) -> Result<(), StepError> {
    let op = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.operations.get(op_idx))
        .ok_or_else(|| StepError::Assertion(format!("missing op ({setup_idx},{op_idx})")))?;
    let linked = op.avoid.shared_region_ids.iter().any(|id| id == region_id);
    if linked != expected_linked {
        return Err(StepError::Assertion(format!(
            "op '{}' link state for '{region_id}' is {linked}, expected {expected_linked}",
            op.id
        )));
    }
    Ok(())
}

/// Verifies operation `(setup_idx, op_idx)` has no remaining local keep-out geometry.
pub fn verify_op_no_local_keepout(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
) -> Result<(), StepError> {
    let op = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.operations.get(op_idx))
        .ok_or_else(|| StepError::Assertion(format!("missing op ({setup_idx},{op_idx})")))?;
    if !op.avoid.selections.is_empty() || !op.avoid.fixture_ids.is_empty() {
        return Err(StepError::Assertion(format!(
            "op '{}' still has local keep-out geometry ({} selections, {} fixtures)",
            op.id,
            op.avoid.selections.len(),
            op.avoid.fixture_ids.len()
        )));
    }
    Ok(())
}

/// Verifies operation `(setup_idx, op_idx)` holds the copied local keep-out selections.
pub fn verify_op_holds_local_keepout(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
    expected_selections: &[GeometrySelectionItem],
) -> Result<(), StepError> {
    let op = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.operations.get(op_idx))
        .ok_or_else(|| StepError::Assertion(format!("missing op ({setup_idx},{op_idx})")))?;
    if op.avoid.selections.is_empty() {
        return Err(StepError::Assertion(format!(
            "op '{}' has empty local avoid.selections after detach",
            op.id
        )));
    }
    for sel in expected_selections {
        if !op.avoid.selections.contains(sel) {
            return Err(StepError::Assertion(format!(
                "op '{}' local avoid.selections missing expected {sel:?}",
                op.id
            )));
        }
    }
    Ok(())
}

/// Verifies an invalid D3 shared keep-out fault was rejected with a matching error reason.
pub fn verify_keepout_fault_rejected(
    obs: &P55KeepOutFaultObs,
    expected_fault: KeepOutFault,
) -> Result<(), StepError> {
    if obs.fault != expected_fault {
        return Err(StepError::Assertion(format!(
            "recorded fault {:?} != expected {:?}",
            obs.fault, expected_fault
        )));
    }
    if !obs.rejected {
        return Err(StepError::Assertion(format!(
            "invalid {expected_fault:?} request was NOT rejected ({})",
            obs.error_message
        )));
    }
    let lower = obs.error_message.to_ascii_lowercase();
    let ok = match expected_fault {
        KeepOutFault::DuplicateKeepOutId => {
            lower.contains("duplicate") || lower.contains("already exists")
        }
        KeepOutFault::UnknownKeepOutId => {
            lower.contains("not found") || lower.contains("unknown") || lower.contains("missing")
        }
        KeepOutFault::NegativeKeepOutClearance => {
            lower.contains("negative") || lower.contains("clearance") || lower.contains(">= 0")
        }
    };
    if !ok {
        return Err(StepError::Assertion(format!(
            "error '{}' did not describe expected fault {:?}",
            obs.error_message, expected_fault
        )));
    }
    Ok(())
}

/// Verifies a rejected D3 keep-out request left `project.avoid_regions` unchanged.
pub fn verify_keepout_list_unchanged(obs: &P55KeepOutFaultObs) -> Result<(), StepError> {
    if obs.before != obs.after {
        return Err(StepError::Assertion(format!(
            "project shared keep-out list mutated after rejected {:?} request",
            obs.fault
        )));
    }
    Ok(())
}

// ── Then ─────────────────────────────────────────────────────────────────────────────────────────

fn then_project_contains_n_keepouts(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let count = args.usize("count")?;
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_keepout_count(proj, count)
}

fn then_keepout_has_radial_clearance(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let radial = args.var_num("radial")?;
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let rid = world
        .cam_config_commands
        .keepout_region_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("keepout_region_id".to_string()))?;
    verify_keepout_radial_clearance(proj, rid, radial)
}

fn then_keepout_has_axial_clearance(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let axial = args.var_num("axial")?;
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let rid = world
        .cam_config_commands
        .keepout_region_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("keepout_region_id".to_string()))?;
    verify_keepout_axial_clearance(proj, rid, axial)
}

fn then_linked_roughing_op_out_of_date(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_op_dirty(
        proj,
        world.active_setup_idx,
        world.cam_config_commands.rough_op_idx.unwrap_or(0),
        "linked roughing",
    )
}

fn then_unrelated_setup_op_clean(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let unrelated_idx = world.cam_config_commands.unrelated_setup_idx.unwrap_or(1);
    verify_setup_ops_clean(proj, unrelated_idx, "unrelated")
}

fn then_every_active_setup_op_links_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let rid = world
        .cam_config_commands
        .keepout_region_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("keepout_region_id".to_string()))?;
    verify_every_setup_op_links_keepout(proj, world.active_setup_idx, rid)
}

fn then_every_active_setup_op_out_of_date(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    super::setup_config::verify_setup_ops_dirty(proj, world.active_setup_idx, "active")
}

fn then_contour_links_promoted_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let rid = world
        .cam_config_commands
        .promoted_region_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("promoted_region_id".to_string()))?;
    verify_op_keepout_link(
        proj,
        world.active_setup_idx,
        world.cam_config_commands.contour_op_idx.unwrap_or(0),
        rid,
        true,
    )
}

fn then_contour_has_no_local_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_op_no_local_keepout(
        proj,
        world.active_setup_idx,
        world.cam_config_commands.contour_op_idx.unwrap_or(0),
    )
}

fn then_contour_no_longer_links_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let rid = world
        .cam_config_commands
        .keepout_region_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("keepout_region_id".to_string()))?;
    verify_op_keepout_link(
        proj,
        world.active_setup_idx,
        world.cam_config_commands.contour_op_idx.unwrap_or(0),
        rid,
        false,
    )
}

fn then_contour_holds_copied_local_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_op_holds_local_keepout(
        proj,
        world.active_setup_idx,
        world.cam_config_commands.contour_op_idx.unwrap_or(0),
        &world.cam_config_commands.detached_expected_selections,
    )
}

fn then_keepout_rejected_with_fault(
    world: &mut BddWorld,
    fault: KeepOutFault,
) -> Result<(), StepError> {
    let obs = world
        .cam_config_commands
        .keepout_fault
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p55.keepout_fault".to_string()))?;
    verify_keepout_fault_rejected(obs, fault)
}

fn then_project_keepout_list_unchanged(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .cam_config_commands
        .keepout_fault
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p55.keepout_fault".to_string()))?;
    verify_keepout_list_unchanged(obs)
}

fn then_facing_links_restored_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    let proj = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let rid = world
        .cam_config_commands
        .keepout_region_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("keepout_region_id".to_string()))?;
    verify_op_keepout_link(
        proj,
        world.active_setup_idx,
        world.cam_config_commands.facing_op_idx.unwrap_or(0),
        rid,
        true,
    )
}
