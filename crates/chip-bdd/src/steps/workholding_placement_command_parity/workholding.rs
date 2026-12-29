//! D4 Workholding Fixture command parity BDD steps
//! (`behavior/setups/workholding_fixture_command_parity.feature`).

use std::collections::HashSet;

use chip_cam::{
    FixtureBody, FixturePlatePin, FixturePlatePreset, GridCoord, InceptionJawMode, OperationStatus,
    PinWcsZDatum, VisePreset, WcsOriginMode,
};
use chip_project::{
    CommandOutcome, ModelEntry, ProjectCommand, ProjectDocument, compute_sha256_hex,
};

use crate::{
    builders::geometry::build_parametric_plate_step,
    driver::workholding_placement_commands_types::{
        P56FixtureFaultObs, WorkholdingPlacementCommandOutcome, WorkholdingPlacementCommandRequest,
    },
    registry::{StepError, StepRegistry},
    steps::params::WorkholdingFixtureFault,
    template::StepArgs,
    world::BddWorld,
};

const TOL_MM: f64 = 1e-4;

/// Registers all D4 Workholding Fixture parity steps.
pub fn register(reg: &mut StepRegistry) {
    // Given
    reg.given(
        "a first custom model fixture in the active setup",
        given_first_custom_model_fixture,
    );
    reg.given(
        "a low-profile vise fixture referenced by the roughing operation and a shared keep-out region",
        given_vise_referenced_by_roughing_and_keepout,
    );
    reg.given(
        "a modular fixture plate with a locating pin set as the setup work origin",
        given_plate_with_locating_pin_wcs,
    );
    reg.given(
        "two workholding fixtures in the active setup",
        given_two_workholding_fixtures,
    );
    reg.given(
        "two distinct workholding fixtures in the active setup",
        given_two_workholding_fixtures,
    );
    reg.given(
        "a low-profile vise fixture in the active setup",
        given_low_profile_vise_fixture,
    );
    reg.given(
        "a low-profile vise fixture linked to a shared keep-out region",
        given_vise_linked_to_shared_keepout,
    );
    reg.given(
        "the vise fixture has been removed from the active setup",
        given_vise_fixture_removed,
    );

    // When
    reg.when_template(
        "I add a rotary chuck fixture with {chuck_dia:VarNum} mm chuck diameter and {chuck_len:VarNum} mm chuck length",
        when_add_rotary_chuck_fixture,
    );
    reg.when(
        "I add another custom model fixture to the active setup",
        when_add_another_custom_model_fixture,
    );
    reg.when(
        "I remove the vise fixture from the upstream setup",
        when_remove_vise_from_upstream_setup,
    );
    reg.when(
        "I remove the modular fixture plate from the upstream setup",
        when_remove_plate_from_upstream_setup,
    );
    reg.when(
        "I duplicate the first workholding fixture in the active setup",
        when_duplicate_first_fixture,
    );
    reg.when(
        "I move the second workholding fixture ahead of the first fixture",
        when_move_second_fixture_ahead_of_first,
    );
    reg.when_param(
        "I submit an invalid {fault:WorkholdingFixtureFault} workholding fixture request",
        when_submit_invalid_fixture_fault,
    );

    // Then
    reg.then_template(
        "the active setup contains {count:usize} fixture(s)",
        then_active_setup_fixture_count,
    );
    reg.then_template(
        "the upstream setup contains {count:usize} fixture(s)",
        then_upstream_setup_fixture_count,
    );
    reg.then_template(
        "the setup rotary chuck length equals {chuck_len:VarNum} mm",
        then_setup_rotary_chuck_length_equals,
    );
    reg.then_template(
        "the active setup contains {count:usize} fixtures with distinct identifiers",
        then_active_setup_fixtures_distinct_ids,
    );
    reg.then(
        "the facing operation is flagged out of date",
        then_facing_op_out_of_date,
    );
    reg.then(
        "the roughing operation has no dangling fixture references",
        then_roughing_op_no_dangling_fixture_refs,
    );
    reg.then(
        "the shared keep-out region has no dangling fixture references",
        then_shared_keepout_no_dangling_fixture_refs,
    );
    reg.then(
        "the roughing operation is flagged out of date",
        then_roughing_op_out_of_date,
    );
    reg.then(
        "the upstream setup work origin reverts from the removed locating pin to stock box origin",
        then_upstream_wcs_reverted_to_stock_box,
    );
    reg.then(
        "the duplicated fixture sits immediately after the first fixture",
        then_duplicated_fixture_sits_after_first,
    );
    reg.then(
        "the moved fixture appears first in the active setup fixture list",
        then_moved_fixture_appears_first,
    );
    reg.then_param(
        "the workholding fixture request is rejected with a {fault:WorkholdingFixtureFault} error",
        then_fixture_fault_rejected,
    );
    reg.then(
        "the active setup fixture list remains unchanged",
        then_active_setup_fixtures_unchanged,
    );
    reg.then(
        "the shared keep-out region references the restored vise fixture",
        then_shared_keepout_references_restored_vise,
    );
}

// ── Given ────────────────────────────────────────────────────────────────────────────────────────

fn given_first_custom_model_fixture(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let file_name = "p56_custom_fixture.step".to_string();
    let step_str =
        build_parametric_plate_step(&file_name, [24.0, 20.0, 12.0], 0.0, &[], &[], false)?;
    let step_bytes = step_str.into_bytes();
    let sha = compute_sha256_hex(&step_bytes);
    let model_id = "fixture_model_1".to_string();
    world.register_model_bytes(&file_name, step_bytes);

    let entry = ModelEntry::new_fixture(&model_id, &file_name, &sha);
    let body =
        FixtureBody::default_imported_model("fixture_model_1", "Custom Fixture 1", &model_id);
    let _ = world.execute_project_command(ProjectCommand::AddFixture {
        setup_idx,
        fixture: Box::new(body),
        register_fixture_model: Some(entry),
        undo_label: None,
    })?;
    world.workholding_placement_commands.fixture_model_id = Some(model_id);
    world.workholding_placement_commands.fixture_model_file_name = Some(file_name);
    Ok(())
}

fn given_vise_referenced_by_roughing_and_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let body = FixtureBody::default_vise_preset(
        String::new(),
        "Low-Profile Vise".to_string(),
        VisePreset::InceptionLowProfile,
        InceptionJawMode::Serrated,
    );
    let fixture_id = match world.execute_project_command(ProjectCommand::AddFixture {
        setup_idx,
        fixture: Box::new(body),
        register_fixture_model: None,
        undo_label: None,
    })? {
        CommandOutcome::FixtureAdded { fixture_id, .. } => fixture_id,
        other => {
            return Err(StepError::Execution(format!(
                "unexpected AddFixture outcome: {other:?}"
            )));
        }
    };

    // Reference the vise directly on the roughing operation (op 0) via UpdateOperationConfig.
    let mut op0 = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| s.operations.first())
        .cloned()
        .ok_or_else(|| StepError::MissingState("roughing operation".to_string()))?;
    op0.avoid.fixture_ids.push(fixture_id.clone());
    let _ = world.execute_project_command(ProjectCommand::UpdateOperationConfig {
        setup_idx,
        op_idx: 0,
        operation: Box::new(op0),
        undo_label: None,
        embed_tools: Vec::new(),
    })?;

    // Also link the vise to a shared keep-out region linked to op 0.
    let region_id = match world.execute_project_command(ProjectCommand::AddSharedKeepOut {
        id: None,
        name: Some("Vise Keep-Out".to_string()),
        selections: Vec::new(),
        fixture_ids: vec![fixture_id.clone()],
        radial_clearance: None,
        axial_clearance: None,
        suppressed: false,
        insert_at: None,
        link_to_op: Some((setup_idx, 0)),
    })? {
        CommandOutcome::SharedKeepOutAdded { region_id, .. } => region_id,
        other => {
            return Err(StepError::Execution(format!(
                "unexpected AddSharedKeepOut outcome: {other:?}"
            )));
        }
    };

    world.workholding_placement_commands.removed_fixture_id = Some(fixture_id);
    world.workholding_placement_commands.shared_keepout_id = Some(region_id);
    if let Some(rest_id) = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| s.operations.get(1))
        .map(|o| o.id.clone())
    {
        world.lifecycle_commands.rest_op_id = Some(rest_id);
    }
    Ok(())
}

pub(crate) fn given_plate_with_locating_pin_wcs(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let body = FixtureBody::default_fixture_plate(
        String::new(),
        FixturePlatePreset::SmwMetric20mm.short_name().to_string(),
        FixturePlatePreset::SmwMetric20mm,
    );
    let (fixture_idx, fixture_id) =
        match world.execute_project_command(ProjectCommand::AddFixture {
            setup_idx,
            fixture: Box::new(body),
            register_fixture_model: None,
            undo_label: None,
        })? {
            CommandOutcome::FixtureAdded {
                fixture_idx,
                fixture_id,
                ..
            } => (fixture_idx, fixture_id),
            other => {
                return Err(StepError::Execution(format!(
                    "unexpected AddFixture outcome: {other:?}"
                )));
            }
        };
    let pin = FixturePlatePin::new(
        "pin_datum_1",
        "Locating Pin 1",
        GridCoord::new(1, 0),
        6.0,
        10.0,
        true,
    );
    let pin_id = match world.execute_project_command(ProjectCommand::AddPlateDowelPin {
        setup_idx,
        fixture_idx,
        pin,
        snap_to_nearest_valid: true,
    })? {
        CommandOutcome::PlateDowelPinAdded { pin_id, .. } => pin_id,
        other => {
            return Err(StepError::Execution(format!(
                "unexpected AddPlateDowelPin outcome: {other:?}"
            )));
        }
    };

    let mut wcs = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .map(|s| s.wcs.clone())
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    wcs.origin = WcsOriginMode::FixtureDatumPin {
        fixture_id: fixture_id.clone(),
        pin_id: pin_id.clone(),
        z_datum: PinWcsZDatum::PlateTop,
    };
    let _ = world.execute_project_command(ProjectCommand::ConfigureSetupWcs {
        setup_idx,
        wcs_slot: None,
        wcs: Some(Box::new(wcs)),
        heights: None,
        emit_probe_datum_macro: None,
    })?;

    world.workholding_placement_commands.plate_fixture_idx = Some(fixture_idx);
    world.workholding_placement_commands.plate_fixture_id = Some(fixture_id);
    world.workholding_placement_commands.locating_pin_id = Some(pin_id);
    Ok(())
}

fn given_two_workholding_fixtures(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let first_id = match world.execute_project_command(ProjectCommand::AddFixture {
        setup_idx,
        fixture: Box::new(FixtureBody::default_vise(
            String::new(),
            "Primary Vise".to_string(),
        )),
        register_fixture_model: None,
        undo_label: None,
    })? {
        CommandOutcome::FixtureAdded { fixture_id, .. } => fixture_id,
        other => {
            return Err(StepError::Execution(format!(
                "unexpected AddFixture outcome: {other:?}"
            )));
        }
    };
    let second_id = match world.execute_project_command(ProjectCommand::AddFixture {
        setup_idx,
        fixture: Box::new(FixtureBody::default_vblock(
            String::new(),
            "Secondary V-Block".to_string(),
        )),
        register_fixture_model: None,
        undo_label: None,
    })? {
        CommandOutcome::FixtureAdded { fixture_id, .. } => fixture_id,
        other => {
            return Err(StepError::Execution(format!(
                "unexpected AddFixture outcome: {other:?}"
            )));
        }
    };
    world
        .workholding_placement_commands
        .original_first_fixture_id = Some(first_id);
    world
        .workholding_placement_commands
        .original_second_fixture_id = Some(second_id);
    Ok(())
}

fn given_low_profile_vise_fixture(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let body = FixtureBody::default_vise_preset(
        String::new(),
        "Low-Profile Vise".to_string(),
        VisePreset::InceptionLowProfile,
        InceptionJawMode::Serrated,
    );
    let fixture_id = match world.execute_project_command(ProjectCommand::AddFixture {
        setup_idx,
        fixture: Box::new(body),
        register_fixture_model: None,
        undo_label: None,
    })? {
        CommandOutcome::FixtureAdded { fixture_id, .. } => fixture_id,
        other => {
            return Err(StepError::Execution(format!(
                "unexpected AddFixture outcome: {other:?}"
            )));
        }
    };
    world.workholding_placement_commands.removed_fixture_id = Some(fixture_id);
    Ok(())
}

fn given_vise_linked_to_shared_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    given_low_profile_vise_fixture(world)?;
    let fixture_id = world
        .workholding_placement_commands
        .removed_fixture_id
        .clone()
        .ok_or_else(|| StepError::MissingState("vise fixture id".to_string()))?;
    let region_id = match world.execute_project_command(ProjectCommand::AddSharedKeepOut {
        id: None,
        name: Some("Shared Vise Guard".to_string()),
        selections: Vec::new(),
        fixture_ids: vec![fixture_id],
        radial_clearance: None,
        axial_clearance: None,
        suppressed: false,
        insert_at: None,
        link_to_op: None,
    })? {
        CommandOutcome::SharedKeepOutAdded { region_id, .. } => region_id,
        other => {
            return Err(StepError::Execution(format!(
                "unexpected AddSharedKeepOut outcome: {other:?}"
            )));
        }
    };
    world.workholding_placement_commands.shared_keepout_id = Some(region_id);
    Ok(())
}

fn given_vise_fixture_removed(world: &mut BddWorld) -> Result<(), StepError> {
    world.prefix_cache_eligible = false;
    let setup_idx = world.active_setup_idx;
    let _ = world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::RemoveFixture {
            setup_idx,
            fixture_idx: 0,
        },
    )?;
    world.workholding_placement_commands.has_pending_undo = true;
    Ok(())
}

// ── When ─────────────────────────────────────────────────────────────────────────────────────────

fn when_add_rotary_chuck_fixture(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let chuck_dia = args.var_num("chuck_dia")?;
    let chuck_len = args.var_num("chuck_len")?;
    let setup_idx = world.active_setup_idx;
    let _ = world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::AddRotaryChuckFixture {
            setup_idx,
            chuck_diameter_mm: chuck_dia,
            chuck_length_mm: chuck_len,
        },
    )?;
    world.record_observation(
        "rotary_chuck_fixture",
        format!("dia={chuck_dia:.3}mm len={chuck_len:.3}mm"),
    );
    Ok(())
}

fn when_add_another_custom_model_fixture(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let model_id = world
        .workholding_placement_commands
        .fixture_model_id
        .clone()
        .unwrap_or_else(|| "fixture_model_1".to_string());
    let file_name = world
        .workholding_placement_commands
        .fixture_model_file_name
        .clone()
        .unwrap_or_else(|| "p56_custom_fixture.step".to_string());
    let _ = world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::AddCustomModelFixture {
            setup_idx,
            model_id,
            fixture_file_name: file_name,
        },
    )?;
    Ok(())
}

fn when_remove_vise_from_upstream_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::RemoveFixture {
            setup_idx: 0,
            fixture_idx: 0,
        },
    )?;
    Ok(())
}

fn when_remove_plate_from_upstream_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let fixture_idx = world
        .workholding_placement_commands
        .plate_fixture_idx
        .unwrap_or(0);
    let _ = world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::RemoveFixture {
            setup_idx: 0,
            fixture_idx,
        },
    )?;
    Ok(())
}

fn when_duplicate_first_fixture(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    match world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::DuplicateFixture {
            setup_idx,
            fixture_idx: 0,
        },
    )? {
        WorkholdingPlacementCommandOutcome::FixtureDuplicated {
            new_idx,
            new_fixture_id,
        } => {
            world.workholding_placement_commands.duplicated_fixture_id =
                Some(new_fixture_id.clone());
            world.record_observation(
                "duplicated_fixture",
                format!("idx={new_idx} id={new_fixture_id}"),
            );
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected DuplicateFixture outcome: {other:?}"
        ))),
    }
}

fn when_move_second_fixture_ahead_of_first(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = 0;
    world.set_active_setup(setup_idx);
    let _ = world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::ReorderFixture {
            setup_idx,
            from_idx: 1,
            to_slot: 0,
        },
    )?;
    Ok(())
}

fn when_submit_invalid_fixture_fault(
    world: &mut BddWorld,
    fault: WorkholdingFixtureFault,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    match world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::SubmitInvalidFixtureFault { setup_idx, fault },
    )? {
        WorkholdingPlacementCommandOutcome::FixtureFault(obs) => {
            world.record_observation(
                "fixture_fault",
                format!(
                    "fault={fault:?} rejected={} msg={}",
                    obs.rejected, obs.error_message
                ),
            );
            world.workholding_placement_commands.last_fixture_fault = Some(obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected SubmitInvalidFixtureFault outcome: {other:?}"
        ))),
    }
}

// ── Then ─────────────────────────────────────────────────────────────────────────────────────────

fn then_active_setup_fixture_count(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let expected = args.usize("count")?;
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_setup_fixture_count(project, world.active_setup_idx, expected)
}

fn then_upstream_setup_fixture_count(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected = args.usize("count")?;
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_setup_fixture_count(project, 0, expected)
}

fn then_setup_rotary_chuck_length_equals(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected = args.var_num("chuck_len")?;
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_rotary_chuck_length(project, world.active_setup_idx, expected)
}

fn then_active_setup_fixtures_distinct_ids(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected = args.usize("count")?;
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_setup_fixtures_distinct_ids(project, world.active_setup_idx, expected)
}

fn then_facing_op_out_of_date(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_op_dirty(project, world.active_setup_idx, 0, "facing")
}

fn then_roughing_op_no_dangling_fixture_refs(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let removed_id = world
        .workholding_placement_commands
        .removed_fixture_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("removed_fixture_id".to_string()))?;
    verify_op_has_no_dangling_fixture_ref(project, 0, 0, removed_id)
}

fn then_shared_keepout_no_dangling_fixture_refs(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let removed_id = world
        .workholding_placement_commands
        .removed_fixture_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("removed_fixture_id".to_string()))?;
    let region_id = world
        .workholding_placement_commands
        .shared_keepout_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("shared_keepout_id".to_string()))?;
    verify_shared_keepout_no_dangling_fixture_ref(project, region_id, removed_id)
}

fn then_roughing_op_out_of_date(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_op_dirty(project, 0, 0, "roughing")
}

fn then_upstream_wcs_reverted_to_stock_box(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_wcs_reverted_to_stock_box(project, 0)
}

fn then_duplicated_fixture_sits_after_first(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let first_id = world
        .workholding_placement_commands
        .original_first_fixture_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("original_first_fixture_id".to_string()))?;
    let dup_id = world
        .workholding_placement_commands
        .duplicated_fixture_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("duplicated_fixture_id".to_string()))?;
    verify_duplicated_fixture_sits_after_first(project, world.active_setup_idx, first_id, dup_id)
}

fn then_moved_fixture_appears_first(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let moved_id = world
        .workholding_placement_commands
        .original_second_fixture_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("original_second_fixture_id".to_string()))?;
    verify_fixture_appears_first(project, world.active_setup_idx, moved_id)
}

fn then_fixture_fault_rejected(
    world: &mut BddWorld,
    expected: WorkholdingFixtureFault,
) -> Result<(), StepError> {
    let obs = world
        .workholding_placement_commands
        .last_fixture_fault
        .as_ref()
        .ok_or_else(|| StepError::MissingState("last_fixture_fault".to_string()))?;
    verify_fixture_fault_rejected(obs, expected)
}

fn then_active_setup_fixtures_unchanged(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .workholding_placement_commands
        .last_fixture_fault
        .as_ref()
        .ok_or_else(|| StepError::MissingState("last_fixture_fault".to_string()))?;
    verify_fixture_list_unchanged(obs)
}

fn then_shared_keepout_references_restored_vise(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let region_id = world
        .workholding_placement_commands
        .shared_keepout_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("shared_keepout_id".to_string()))?;
    let vise_id = world
        .workholding_placement_commands
        .removed_fixture_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("removed_fixture_id".to_string()))?;
    verify_shared_keepout_references_fixture(project, region_id, vise_id)
}

// ── Public Falsifiable Verifiers (tested by `p56_negative_tests.rs`) ─────────────────────────────

pub fn verify_setup_fixture_count(
    project: &ProjectDocument,
    setup_idx: usize,
    expected: usize,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    if setup.fixtures.len() != expected {
        return Err(StepError::Assertion(format!(
            "setup '{}' has {} fixture(s), expected {expected}",
            setup.id,
            setup.fixtures.len()
        )));
    }
    Ok(())
}

pub fn verify_rotary_chuck_length(
    project: &ProjectDocument,
    setup_idx: usize,
    expected_mm: f64,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    let actual = setup.rotary.chuck_length.value_mm;
    if (actual - expected_mm).abs() > TOL_MM {
        return Err(StepError::Assertion(format!(
            "setup '{}' rotary chuck_length={actual:.4} mm != expected {expected_mm:.4} mm",
            setup.id
        )));
    }
    Ok(())
}

pub fn verify_setup_fixtures_distinct_ids(
    project: &ProjectDocument,
    setup_idx: usize,
    expected_count: usize,
) -> Result<(), StepError> {
    verify_setup_fixture_count(project, setup_idx, expected_count)?;
    let setup = &project.setups[setup_idx];
    let mut seen = HashSet::new();
    for f in &setup.fixtures {
        if f.id.trim().is_empty() {
            return Err(StepError::Assertion(format!(
                "fixture '{}' in setup '{}' has empty ID",
                f.name, setup.id
            )));
        }
        if !seen.insert(f.id.as_str()) {
            return Err(StepError::Assertion(format!(
                "duplicate fixture ID '{}' in setup '{}'",
                f.id, setup.id
            )));
        }
    }
    Ok(())
}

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
            StepError::Assertion(format!("missing {label} op ({setup_idx}, {op_idx})"))
        })?;
    if op.runtime_status != OperationStatus::Dirty {
        return Err(StepError::Assertion(format!(
            "{label} operation '{}' expected Dirty (out of date), got {:?}",
            op.id, op.runtime_status
        )));
    }
    Ok(())
}

pub fn verify_op_has_no_dangling_fixture_ref(
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
    removed_fixture_id: &str,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    let op = setup
        .operations
        .get(op_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing op #{op_idx}")))?;
    let live_ids: HashSet<&str> = setup.fixtures.iter().map(|f| f.id.as_str()).collect();
    if op
        .avoid
        .fixture_ids
        .iter()
        .any(|id| id == removed_fixture_id)
    {
        return Err(StepError::Assertion(format!(
            "operation '{}' still retains removed fixture ID '{removed_fixture_id}'",
            op.id
        )));
    }
    for fid in &op.avoid.fixture_ids {
        if !live_ids.contains(fid.as_str()) {
            return Err(StepError::Assertion(format!(
                "operation '{}' references unknown fixture ID '{fid}'",
                op.id
            )));
        }
    }
    Ok(())
}

pub fn verify_shared_keepout_no_dangling_fixture_ref(
    project: &ProjectDocument,
    region_id: &str,
    removed_fixture_id: &str,
) -> Result<(), StepError> {
    let region = project
        .avoid_regions
        .iter()
        .find(|r| r.id == region_id)
        .ok_or_else(|| StepError::Assertion(format!("missing shared keep-out '{region_id}'")))?;
    if region.fixture_ids.iter().any(|id| id == removed_fixture_id) {
        return Err(StepError::Assertion(format!(
            "shared keep-out '{region_id}' still retains removed fixture ID '{removed_fixture_id}'"
        )));
    }
    Ok(())
}

pub fn verify_wcs_reverted_to_stock_box(
    project: &ProjectDocument,
    setup_idx: usize,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    match &setup.wcs.origin {
        WcsOriginMode::StockBoxPoint { .. } => Ok(()),
        other => Err(StepError::Assertion(format!(
            "setup '{}' WCS origin expected StockBoxPoint after pin/plate removal, got {other:?}",
            setup.id
        ))),
    }
}

pub fn verify_duplicated_fixture_sits_after_first(
    project: &ProjectDocument,
    setup_idx: usize,
    first_id: &str,
    dup_id: &str,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    if setup.fixtures.len() < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 fixtures in setup '{}', got {}",
            setup.id,
            setup.fixtures.len()
        )));
    }
    if setup.fixtures[0].id != first_id {
        return Err(StepError::Assertion(format!(
            "expected first fixture '{}' at index 0, found '{}'",
            first_id, setup.fixtures[0].id
        )));
    }
    if setup.fixtures[1].id != dup_id {
        return Err(StepError::Assertion(format!(
            "expected duplicated fixture '{}' immediately after first at index 1, found '{}'",
            dup_id, setup.fixtures[1].id
        )));
    }
    Ok(())
}

pub fn verify_fixture_appears_first(
    project: &ProjectDocument,
    setup_idx: usize,
    expected_first_id: &str,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    let actual = setup
        .fixtures
        .first()
        .map(|f| f.id.as_str())
        .unwrap_or("<empty>");
    if actual != expected_first_id {
        return Err(StepError::Assertion(format!(
            "expected moved fixture '{expected_first_id}' first in setup '{}', found '{actual}'",
            setup.id
        )));
    }
    Ok(())
}

pub fn verify_fixture_fault_rejected(
    obs: &P56FixtureFaultObs,
    expected: WorkholdingFixtureFault,
) -> Result<(), StepError> {
    if !obs.rejected {
        return Err(StepError::Assertion(format!(
            "expected workholding fixture fault {expected:?} to be rejected, but it succeeded"
        )));
    }
    let msg = obs.error_message.to_ascii_lowercase();
    let matched = match expected {
        WorkholdingFixtureFault::OutOfRangeFixtureIndex => {
            msg.contains("out of range") || msg.contains("not found") || msg.contains("no fixture")
        }
        WorkholdingFixtureFault::DuplicateFixtureId => {
            msg.contains("duplicate") && msg.contains("fixture")
        }
        WorkholdingFixtureFault::OutOfRangeReorderSlot => {
            msg.contains("slot") && msg.contains("out of range")
        }
        WorkholdingFixtureFault::BlankFixtureName => {
            (msg.contains("empty") || msg.contains("blank")) && msg.contains("name")
        }
    };
    if !matched {
        return Err(StepError::Assertion(format!(
            "workholding fixture fault {expected:?} error message did not match expected reason: '{}'",
            obs.error_message
        )));
    }
    Ok(())
}

pub fn verify_fixture_list_unchanged(obs: &P56FixtureFaultObs) -> Result<(), StepError> {
    if obs.before != obs.after {
        return Err(StepError::Assertion(format!(
            "rejected workholding fixture request mutated setup fixtures (before {} != after {})",
            obs.before.len(),
            obs.after.len()
        )));
    }
    Ok(())
}

pub fn verify_shared_keepout_references_fixture(
    project: &ProjectDocument,
    region_id: &str,
    fixture_id: &str,
) -> Result<(), StepError> {
    let region = project
        .avoid_regions
        .iter()
        .find(|r| r.id == region_id)
        .ok_or_else(|| StepError::Assertion(format!("missing shared keep-out '{region_id}'")))?;
    if !region.fixture_ids.iter().any(|id| id == fixture_id) {
        return Err(StepError::Assertion(format!(
            "shared keep-out '{region_id}' does not reference restored fixture '{fixture_id}' (found {:?})",
            region.fixture_ids
        )));
    }
    Ok(())
}
