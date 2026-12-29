//! Phase 53 (`p53-m5`) Setup & Operation Lifecycle cross-surface parity BDD steps
//! (`behavior/project/setup_and_operation_lifecycle_parity.feature`).
//!
//! Routes every mutation and Undo action exclusively through [`crate::driver::BddDriver::lifecycle_command_execute`],
//! preserving strict step semantic stability and driver honesty across `InProcess`, `CLI`, `GUI`,
//! and `MCP`.

use std::collections::HashSet;

use chip_cam::{OperationStatus, WorkOffsetSlot};
use chip_project::ProjectDocument;

use crate::{
    builders::world_context::add_contextual_setup,
    context::SetupTag,
    driver::lifecycle_commands_types::{
        LifecycleCommandOutcome, LifecycleCommandRequest, P53FaultRejectionObs,
    },
    registry::{StepError, StepRegistry},
    steps::params::{OpLifecycleChange, SetupKind, SetupLifecycleFault, StockPreset},
    template::StepArgs,
    world::BddWorld,
};

/// Registers all Phase 53 Setup & Operation Lifecycle Parity step bindings.
pub fn register(reg: &mut StepRegistry) {
    // Given steps
    reg.given_template(
        "a second {kind:SetupKind} setup with {stock:StockPreset} stock",
        given_second_setup_with_stock,
    );
    reg.given(
        "baseline toolpaths have been generated for all setups",
        crate::steps::cam::when_generate_toolpaths_for_setup,
    );
    reg.given(
        "the primary setup has been duplicated",
        given_primary_setup_duplicated,
    );
    reg.given(
        "the facing operation has been suppressed",
        given_facing_op_suppressed,
    );

    // When steps
    reg.when(
        "I add a new clamping setup to the project",
        when_add_new_clamping_setup,
    );
    reg.when(
        "I duplicate the primary setup",
        when_duplicate_primary_setup,
    );
    reg.when(
        "I remove the upstream setup from the project",
        when_remove_upstream_setup,
    );
    reg.when(
        "I rename the active setup to a valid non-blank setup title",
        when_rename_active_setup,
    );
    reg.when_param(
        "I apply the {change:OpLifecycleChange} lifecycle action to the upstream roughing operation",
        when_apply_upstream_op_lifecycle,
    );
    reg.when_param(
        "I submit an invalid {fault:SetupLifecycleFault} setup lifecycle request",
        when_submit_invalid_setup_fault,
    );
    reg.when("I invoke Undo", when_p53_invoke_undo);

    // Then steps
    reg.then_template(
        "the project contains {count:usize} setup(s)",
        then_project_contains_n_setups,
    );
    reg.then(
        "every setup in the project has a distinct work offset",
        then_every_setup_has_distinct_work_offset,
    );
    reg.then(
        "every operation in the duplicated setup is flagged out of date",
        then_duplicated_setup_ops_out_of_date,
    );
    reg.then(
        "the remaining setup has no upstream stock carryover reference",
        then_remaining_setup_has_no_carryover,
    );
    reg.then(
        "every operation in the remaining setup is flagged out of date",
        then_remaining_setup_ops_out_of_date,
    );
    reg.then(
        "the active setup displays the updated setup title",
        then_active_setup_displays_updated_title,
    );
    reg.then(
        "the facing operation remains up to date",
        then_facing_op_remains_up_to_date,
    );
    reg.then(
        "the downstream rest machining operation is flagged out of date",
        then_downstream_rest_op_out_of_date,
    );
    reg.then_param(
        "the setup lifecycle request is rejected with a {fault:SetupLifecycleFault} error",
        then_setup_request_rejected_with_fault,
    );
    reg.then(
        "the project setup list remains unchanged",
        then_project_setup_list_unchanged,
    );
    reg.then_template(
        "the active setup contains {count:usize} operation(s)",
        then_active_setup_contains_n_operations,
    );
    reg.then(
        "the facing operation is active rather than suppressed",
        then_facing_op_is_active,
    );
}

// ── Shared Helper ────────────────────────────────────────────────────────────────────────────────

fn dispatch_lifecycle_command(
    world: &mut BddWorld,
    req: LifecycleCommandRequest,
) -> Result<LifecycleCommandOutcome, StepError> {
    world.dispatch_lifecycle_command(req)
}

fn when_p53_invoke_undo(world: &mut BddWorld) -> Result<(), StepError> {
    if world.models_persistence_commands.has_pending_undo {
        match world.dispatch_models_persistence_command(crate::driver::models_persistence_commands_types::ModelsPersistenceCommandRequest::Undo)? {
            crate::driver::models_persistence_commands_types::ModelsPersistenceCommandOutcome::Undone { label } => {
                world.record_observation(
                    "undo_label",
                    label.clone().unwrap_or_else(|| "<none>".to_string()),
                );
                world.lifecycle_commands.last_undo_label = label;
                return Ok(());
            }
            other => {
                return Err(StepError::Execution(format!(
                    "unexpected p58 Undo outcome: {other:?}"
                )));
            }
        }
    }
    if world.project_tools_sketch_commands.has_pending_undo {
        match world.dispatch_project_tools_sketch_command(crate::driver::project_tools_sketch_commands_types::ProjectToolsSketchCommandRequest::Undo)? {
            crate::driver::project_tools_sketch_commands_types::ProjectToolsSketchCommandOutcome::Undone { label } => {
                world.record_observation(
                    "undo_label",
                    label.clone().unwrap_or_else(|| "<none>".to_string()),
                );
                world.lifecycle_commands.last_undo_label = label;
                return Ok(());
            }
            other => {
                return Err(StepError::Execution(format!(
                    "unexpected p57 Undo outcome: {other:?}"
                )));
            }
        }
    }
    if world.workholding_placement_commands.has_pending_undo {
        match world.dispatch_workholding_placement_command(crate::driver::workholding_placement_commands_types::WorkholdingPlacementCommandRequest::Undo)? {
            crate::driver::workholding_placement_commands_types::WorkholdingPlacementCommandOutcome::Undone { label } => {
                world.record_observation(
                    "undo_label",
                    label.clone().unwrap_or_else(|| "<none>".to_string()),
                );
                world.lifecycle_commands.last_undo_label = label;
                return Ok(());
            }
            other => {
                return Err(StepError::Execution(format!(
                    "unexpected p56 Undo outcome: {other:?}"
                )));
            }
        }
    }
    if world.cam_config_commands.has_pending_undo {
        match world.dispatch_cam_config_command(
            crate::driver::cam_config_commands_types::CamConfigCommandRequest::Undo,
        )? {
            crate::driver::cam_config_commands_types::CamConfigCommandOutcome::Undone { label } => {
                world.record_observation(
                    "undo_label",
                    label.clone().unwrap_or_else(|| "<none>".to_string()),
                );
                world.lifecycle_commands.last_undo_label = label;
                return Ok(());
            }
            other => {
                return Err(StepError::Execution(format!(
                    "unexpected p55 Undo outcome: {other:?}"
                )));
            }
        }
    }
    if world
        .measurement_queries
        .previous_op_bottom_height_mm
        .is_some()
    {
        let mut project = world
            .take_project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let res = world
            .driver
            .undo_measured_operation_bottom_height(&mut project);
        world.install_project(project);
        world.mark_driver_exercised();
        let label = res?;
        world.record_observation(
            "undo_label",
            label.clone().unwrap_or_else(|| "<none>".to_string()),
        );
        world.lifecycle_commands.last_undo_label = label;
        return Ok(());
    }
    match dispatch_lifecycle_command(world, LifecycleCommandRequest::Undo)? {
        LifecycleCommandOutcome::Undone { label } => {
            world.record_observation(
                "undo_label",
                label.clone().unwrap_or_else(|| "<none>".to_string()),
            );
            world.lifecycle_commands.last_undo_label = label;
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected p53 Undo outcome: {other:?}"
        ))),
    }
}

// ── Given Steps ──────────────────────────────────────────────────────────────────────────────────

fn given_second_setup_with_stock(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let kind: SetupKind = args.param("kind")?;
    let stock: StockPreset = args.param("stock")?;
    let setup_idx = add_contextual_setup(
        world,
        kind.to_context(),
        stock.to_context(),
        Some(SetupTag::Secondary),
    )?;
    // Assign the second distinct standard work offset so adding a 3rd setup must allocate G56+.
    world.execute_project_command(chip_project::ProjectCommand::ConfigureSetupWcs {
        setup_idx,
        wcs_slot: Some(WorkOffsetSlot::G55),
        wcs: None,
        heights: None,
        emit_probe_datum_macro: None,
    })?;
    world.record_observation("second_setup_wcs", "G55");
    Ok(())
}

fn given_primary_setup_duplicated(world: &mut BddWorld) -> Result<(), StepError> {
    world.prefix_cache_eligible = false;
    match dispatch_lifecycle_command(
        world,
        LifecycleCommandRequest::DuplicateSetup { setup_idx: 0 },
    )? {
        LifecycleCommandOutcome::SetupDuplicated {
            setup_idx,
            wcs_slot,
            ..
        } => {
            world.lifecycle_commands.duplicated_setup_idx = Some(setup_idx);
            world.record_observation("given_duplicated_setup_wcs", wcs_slot.short_code());
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected DuplicateSetup outcome: {other:?}"
        ))),
    }
}

fn given_facing_op_suppressed(world: &mut BddWorld) -> Result<(), StepError> {
    world.prefix_cache_eligible = false;
    let setup_idx = world.active_setup_idx;
    let facing_id = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| s.operations.first())
        .map(|o| o.id.clone())
        .ok_or_else(|| StepError::MissingState("facing operation".to_string()))?;
    world.lifecycle_commands.facing_op_id = Some(facing_id);
    match dispatch_lifecycle_command(
        world,
        LifecycleCommandRequest::ApplyUpstreamOpLifecycle {
            setup_idx,
            upstream_op_idx: 0,
            rest_op_idx: 0,
            change: OpLifecycleChange::SuppressOperation,
        },
    )? {
        LifecycleCommandOutcome::UpstreamOpChanged { .. } => Ok(()),
        other => Err(StepError::Execution(format!(
            "unexpected SuppressOperation outcome: {other:?}"
        ))),
    }
}

// ── When Steps ───────────────────────────────────────────────────────────────────────────────────

fn when_add_new_clamping_setup(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_lifecycle_command(world, LifecycleCommandRequest::AddSetup)? {
        LifecycleCommandOutcome::SetupAdded {
            setup_idx,
            setup_id,
            wcs_slot,
        } => {
            world.set_active_setup(setup_idx);
            world.record_observation("added_setup_id", setup_id);
            world.record_observation("added_setup_wcs", wcs_slot.short_code());
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected AddSetup outcome: {other:?}"
        ))),
    }
}

fn when_duplicate_primary_setup(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_lifecycle_command(
        world,
        LifecycleCommandRequest::DuplicateSetup { setup_idx: 0 },
    )? {
        LifecycleCommandOutcome::SetupDuplicated {
            setup_idx,
            setup_id,
            wcs_slot,
            ..
        } => {
            world.lifecycle_commands.duplicated_setup_idx = Some(setup_idx);
            world.record_observation("duplicated_setup_id", setup_id);
            world.record_observation("duplicated_setup_wcs", wcs_slot.short_code());
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected DuplicateSetup outcome: {other:?}"
        ))),
    }
}

fn when_remove_upstream_setup(world: &mut BddWorld) -> Result<(), StepError> {
    match dispatch_lifecycle_command(world, LifecycleCommandRequest::RemoveSetup { setup_idx: 0 })?
    {
        LifecycleCommandOutcome::SetupRemoved {
            removed_id,
            remaining_setups,
        } => {
            world.set_active_setup(0);
            world.record_observation("removed_setup_id", removed_id);
            world.record_observation("remaining_setups", remaining_setups.to_string());
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected RemoveSetup outcome: {other:?}"
        ))),
    }
}

fn when_rename_active_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let suffix = world.rng.usize_range("p53_setup_title_num", 10, 99);
    let new_title = format!("Op {suffix} Clamping Fixture");
    world.record_observation("requested_setup_title", new_title.clone());
    match dispatch_lifecycle_command(
        world,
        LifecycleCommandRequest::RenameSetup {
            setup_idx,
            new_name: new_title.clone(),
        },
    )? {
        LifecycleCommandOutcome::SetupRenamed { new_name, .. } => {
            world.lifecycle_commands.expected_setup_title = Some(new_title);
            world.record_observation("applied_setup_title", new_name);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected RenameSetup outcome: {other:?}"
        ))),
    }
}

fn when_apply_upstream_op_lifecycle(
    world: &mut BddWorld,
    change: OpLifecycleChange,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    match dispatch_lifecycle_command(
        world,
        LifecycleCommandRequest::ApplyUpstreamOpLifecycle {
            setup_idx,
            upstream_op_idx: 0,
            rest_op_idx: 1,
            change,
        },
    )? {
        LifecycleCommandOutcome::UpstreamOpChanged { rest_op_id, .. } => {
            world.lifecycle_commands.rest_op_id = Some(rest_op_id.clone());
            world.record_observation("rest_op_id", rest_op_id);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected UpstreamOpChanged outcome: {other:?}"
        ))),
    }
}

fn when_submit_invalid_setup_fault(
    world: &mut BddWorld,
    fault: SetupLifecycleFault,
) -> Result<(), StepError> {
    match dispatch_lifecycle_command(
        world,
        LifecycleCommandRequest::SubmitInvalidSetupFault { fault },
    )? {
        LifecycleCommandOutcome::InvalidSetupRejected(obs) => {
            world.record_observation("fault_rejected", obs.rejected.to_string());
            world.record_observation("fault_error_message", obs.error_message.clone());
            world.lifecycle_commands.fault_rejection = Some(obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected InvalidSetupRejected outcome: {other:?}"
        ))),
    }
}

// ── Public Falsifiable Verifiers (tested by `p53_negative_tests.rs`) ─────────────────────────────

/// Verifies `project.setups.len() == expected`.
pub fn verify_project_setup_count(
    project: &ProjectDocument,
    expected: usize,
) -> Result<(), StepError> {
    if project.setups.len() != expected {
        return Err(StepError::Assertion(format!(
            "expected project to contain {expected} setup(s), found {}",
            project.setups.len()
        )));
    }
    Ok(())
}

/// Verifies every setup in `project` holds a distinct [`WorkOffsetSlot`].
pub fn verify_distinct_work_offsets(project: &ProjectDocument) -> Result<(), StepError> {
    if project.setups.is_empty() {
        return Err(StepError::Assertion(
            "expected at least one setup when checking distinct work offsets".to_string(),
        ));
    }
    let mut seen = HashSet::new();
    for setup in &project.setups {
        if !seen.insert(setup.wcs_slot.short_code()) {
            let slots: Vec<&str> = project
                .setups
                .iter()
                .map(|s| s.wcs_slot.short_code())
                .collect();
            return Err(StepError::Assertion(format!(
                "duplicate work offset {} found across setups: {:?}",
                setup.wcs_slot.short_code(),
                slots
            )));
        }
    }
    Ok(())
}

/// Verifies every operation in `project.setups[setup_idx]` is flagged `OperationStatus::Dirty`.
pub fn verify_all_setup_ops_out_of_date(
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
            "{label} setup '{}' contains zero operations",
            setup.id
        )));
    }
    for op in &setup.operations {
        if !matches!(op.runtime_status, OperationStatus::Dirty) {
            return Err(StepError::Assertion(format!(
                "operation '{}' in {label} setup '{}' expected Dirty (out of date), found {:?}",
                op.id, setup.id, op.runtime_status
            )));
        }
    }
    Ok(())
}

/// Verifies `project.setups[setup_idx].carryover_from_setup_id` is `None`.
pub fn verify_no_upstream_carryover(
    project: &ProjectDocument,
    setup_idx: usize,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    if let Some(ref stale) = setup.carryover_from_setup_id {
        return Err(StepError::Assertion(format!(
            "remaining setup '{}' still retains stale carryover_from_setup_id = '{stale}'",
            setup.id
        )));
    }
    Ok(())
}

/// Verifies `project.setups[setup_idx].name == expected_title`.
pub fn verify_setup_title(
    project: &ProjectDocument,
    setup_idx: usize,
    expected_title: &str,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    if setup.name != expected_title {
        return Err(StepError::Assertion(format!(
            "active setup '{}' displays title '{}', expected '{expected_title}'",
            setup.id, setup.name
        )));
    }
    Ok(())
}

/// Verifies the facing operation at `project.setups[setup_idx].operations[0]` remains `Clean`.
pub fn verify_facing_op_clean(
    project: &ProjectDocument,
    setup_idx: usize,
) -> Result<(), StepError> {
    let op = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.operations.first())
        .ok_or_else(|| {
            StepError::Assertion(format!("missing facing operation in setup #{setup_idx}"))
        })?;
    if !matches!(op.runtime_status, OperationStatus::Clean) {
        return Err(StepError::Assertion(format!(
            "facing operation '{}' expected Clean (up to date), found {:?}",
            op.id, op.runtime_status
        )));
    }
    Ok(())
}

/// Verifies the downstream rest machining operation (`rest_op_id`) in `project.setups[setup_idx]`
/// is flagged `OperationStatus::Dirty`.
pub fn verify_rest_op_out_of_date(
    project: &ProjectDocument,
    setup_idx: usize,
    rest_op_id: &str,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    let op = setup
        .operations
        .iter()
        .find(|o| o.id == rest_op_id)
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "downstream rest operation '{rest_op_id}' not found in setup '{}'",
                setup.id
            ))
        })?;
    if !matches!(op.runtime_status, OperationStatus::Dirty) {
        return Err(StepError::Assertion(format!(
            "downstream rest operation '{}' expected Dirty (out of date), found {:?}",
            op.id, op.runtime_status
        )));
    }
    Ok(())
}

/// Verifies that an invalid single-fault setup lifecycle request was rejected with an error
/// matching `expected_fault`.
pub fn verify_fault_rejection(
    obs: &P53FaultRejectionObs,
    expected_fault: SetupLifecycleFault,
) -> Result<(), StepError> {
    if obs.fault != expected_fault {
        return Err(StepError::Assertion(format!(
            "recorded fault {:?} did not match expected {:?}",
            obs.fault, expected_fault
        )));
    }
    if !obs.rejected {
        return Err(StepError::Assertion(format!(
            "invalid {expected_fault:?} request was NOT rejected (msg: '{}')",
            obs.error_message
        )));
    }
    let lower = obs.error_message.to_ascii_lowercase();
    let matches_reason = match expected_fault {
        SetupLifecycleFault::BlankSetupName => lower.contains("empty") || lower.contains("blank"),
        SetupLifecycleFault::OutOfRangeSetupIndex => {
            lower.contains("out of range")
                || lower.contains("not found")
                || lower.contains("invalid setup")
                || lower.contains("no setup")
        }
        SetupLifecycleFault::RemovingLastSetup => {
            lower.contains("last")
                || lower.contains("at least one")
                || lower.contains("remaining setup")
                || lower.contains("cannot remove")
        }
    };
    if !matches_reason {
        return Err(StepError::Assertion(format!(
            "rejection message '{}' did not match expected fault {:?}",
            obs.error_message, expected_fault
        )));
    }
    Ok(())
}

/// Verifies the setup list remained identical before and after a rejected request.
pub fn verify_setup_list_unchanged(obs: &P53FaultRejectionObs) -> Result<(), StepError> {
    if obs.setups_before != obs.setups_after {
        return Err(StepError::Assertion(format!(
            "project setup list mutated after rejected request: before={:?} after={:?}",
            obs.setups_before, obs.setups_after
        )));
    }
    Ok(())
}

/// Verifies `project.setups[setup_idx].operations.len() == expected`.
pub fn verify_setup_op_count(
    project: &ProjectDocument,
    setup_idx: usize,
    expected: usize,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    if setup.operations.len() != expected {
        return Err(StepError::Assertion(format!(
            "expected setup '{}' to contain {expected} operation(s), found {}",
            setup.id,
            setup.operations.len()
        )));
    }
    Ok(())
}

/// Verifies the facing operation is active (`suppressed == false`).
pub fn verify_facing_op_active(
    project: &ProjectDocument,
    setup_idx: usize,
    facing_op_id: Option<&str>,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    let op = match facing_op_id {
        Some(id) => setup.operations.iter().find(|o| o.id == id),
        None => setup.operations.first(),
    }
    .ok_or_else(|| {
        StepError::Assertion(format!("missing facing operation in setup '{}'", setup.id))
    })?;
    if op.suppressed {
        return Err(StepError::Assertion(format!(
            "expected facing operation '{}' to be active (suppressed=false), found suppressed=true",
            op.id
        )));
    }
    Ok(())
}

// ── Then Steps ───────────────────────────────────────────────────────────────────────────────────

fn then_project_contains_n_setups(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let count: usize = args.usize("count")?;
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_project_setup_count(project, count)
}

fn then_every_setup_has_distinct_work_offset(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_distinct_work_offsets(project)
}

fn then_duplicated_setup_ops_out_of_date(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let dup_idx = world.lifecycle_commands.duplicated_setup_idx.unwrap_or(1);
    verify_all_setup_ops_out_of_date(project, dup_idx, "duplicated")
}

fn then_remaining_setup_has_no_carryover(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_no_upstream_carryover(project, 0)
}

fn then_remaining_setup_ops_out_of_date(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_all_setup_ops_out_of_date(project, 0, "remaining")
}

fn then_active_setup_displays_updated_title(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let expected = world
        .lifecycle_commands
        .expected_setup_title
        .as_deref()
        .ok_or_else(|| StepError::MissingState("expected_setup_title".to_string()))?;
    verify_setup_title(project, world.active_setup_idx, expected)
}

fn then_facing_op_remains_up_to_date(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_facing_op_clean(project, world.active_setup_idx)
}

fn then_downstream_rest_op_out_of_date(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let rest_id = world
        .lifecycle_commands
        .rest_op_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("rest_op_id".to_string()))?;
    let setup_idx = project
        .setups
        .iter()
        .position(|s| s.operations.iter().any(|o| o.id == rest_id))
        .unwrap_or(world.active_setup_idx);
    verify_rest_op_out_of_date(project, setup_idx, rest_id)
}

fn then_setup_request_rejected_with_fault(
    world: &mut BddWorld,
    fault: SetupLifecycleFault,
) -> Result<(), StepError> {
    let obs = world
        .lifecycle_commands
        .fault_rejection
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fault_rejection".to_string()))?;
    verify_fault_rejection(obs, fault)
}

fn then_project_setup_list_unchanged(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .lifecycle_commands
        .fault_rejection
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fault_rejection".to_string()))?;
    verify_setup_list_unchanged(obs)
}

fn then_active_setup_contains_n_operations(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let count: usize = args.usize("count")?;
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_setup_op_count(project, world.active_setup_idx, count)
}

fn then_facing_op_is_active(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_facing_op_active(
        project,
        world.active_setup_idx,
        world.lifecycle_commands.facing_op_id.as_deref(),
    )
}
