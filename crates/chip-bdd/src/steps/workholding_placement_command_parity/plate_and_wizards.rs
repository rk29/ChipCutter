//! D4 Fixture Plate Hardware & Workholding Wizard command parity BDD steps
//! (`behavior/setups/fixture_plate_and_wizard_command_parity.feature`).

use std::collections::HashSet;

use chip_cam::{
    FixtureBody, FixtureGridPattern, FixtureKind, FixturePlateClamp, FixturePlatePin,
    FixturePlatePreset, GridCoord, WcsOriginMode,
};
use chip_math::ParamLength;
use chip_project::{CommandOutcome, ProjectCommand, ProjectDocument};
use chip_tools::default_starter_tool_library;

use super::workholding::given_plate_with_locating_pin_wcs;
use crate::{
    driver::workholding_placement_commands_types::{
        P56PlateFaultObs, WorkholdingPlacementCommandOutcome, WorkholdingPlacementCommandRequest,
    },
    registry::{StepError, StepRegistry},
    steps::params::{PlateHardwareFault, WorkholdingWizardKind},
    template::StepArgs,
    world::BddWorld,
};

const TOL_MM: f64 = 1e-4;

/// Registers all D4 Fixture Plate Hardware & Workholding Wizard parity steps.
pub fn register(reg: &mut StepRegistry) {
    // Given
    reg.given(
        "a metric modular fixture plate in the active setup",
        given_metric_plate_in_active_setup,
    );
    reg.given(
        "a metric modular fixture plate with a locating pin",
        given_metric_plate_with_locating_pin,
    );
    reg.given(
        "a metric modular fixture plate with a locating pin set as the setup work origin",
        given_plate_with_locating_pin_wcs,
    );
    reg.given(
        "the two-sided flip jig wizard has already been applied once",
        given_flip_jig_wizard_applied_once,
    );
    reg.given(
        "a metric modular fixture plate with 1 locating pin and 1 hold-down clamp",
        given_metric_plate_with_1_pin_and_1_clamp,
    );
    reg.given(
        "the locating pin has been removed from the modular fixture plate",
        given_locating_pin_removed,
    );

    // When
    reg.when_template(
        "I add a fixture plate clamp with {bolt_dia:VarNum} mm bolt diameter and {strap_h:VarNum} mm strap height",
        when_add_plate_clamp,
    );
    reg.when_template(
        "I move the fixture plate locating pin to grid column {col:VarInt} and row {row:VarInt}",
        when_move_locating_pin,
    );
    reg.when(
        "I remove the locating pin from the modular fixture plate",
        when_remove_locating_pin,
    );
    reg.when_param(
        "I run the {wizard_kind:WorkholdingWizardKind} workholding wizard on the active setup",
        when_run_workholding_wizard,
    );
    reg.when_param(
        "I submit an invalid {fault:PlateHardwareFault} fixture plate hardware request",
        when_submit_invalid_plate_hardware_fault,
    );

    // Then
    reg.then_template(
        "the fixture plate contains {count:usize} hold-down clamp(s)",
        then_plate_clamp_count,
    );
    reg.then_template(
        "the hold-down clamp bolt diameter equals {bolt_dia:VarNum} mm",
        then_plate_clamp_bolt_diameter,
    );
    reg.then_template(
        "the hold-down clamp strap height equals {strap_h:VarNum} mm",
        then_plate_clamp_strap_height,
    );
    reg.then_template(
        "the locating pin sits at grid column {col:VarInt} and row {row:VarInt}",
        then_locating_pin_grid_position,
    );
    reg.then_template(
        "the fixture plate contains {count:usize} locating pin(s)",
        then_plate_pin_count,
    );
    reg.then(
        "every setup and sketch in the project has a unique identifier",
        then_unique_setup_and_sketch_ids,
    );
    reg.then(
        "every wizard-generated operation has an assigned compatible cutter",
        then_wizard_ops_have_compatible_cutters,
    );
    reg.then_template(
        "the project contains at least {count:usize} setups",
        then_project_at_least_setups,
    );
    reg.then_param(
        "the fixture plate hardware request is rejected with a {fault:PlateHardwareFault} error",
        then_plate_fault_rejected,
    );
    reg.then(
        "the fixture plate hardware list remains unchanged",
        then_plate_hardware_list_unchanged,
    );
    reg.then(
        "the active setup work origin references the restored locating pin",
        then_active_wcs_references_restored_pin,
    );
}

// ── Given ────────────────────────────────────────────────────────────────────────────────────────

fn given_metric_plate_in_active_setup(world: &mut BddWorld) -> Result<(), StepError> {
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
    world.workholding_placement_commands.plate_fixture_idx = Some(fixture_idx);
    world.workholding_placement_commands.plate_fixture_id = Some(fixture_id);
    Ok(())
}

fn given_metric_plate_with_locating_pin(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    // Use 300x260 mm slab so randomized grid coordinates (col in 2..=5, row in 2..=5) at 20 mm
    // pitch are strictly in bounds across every seed.
    let mut body = FixtureBody::default_fixture_plate(
        String::new(),
        FixturePlatePreset::SmwMetric20mm.short_name().to_string(),
        FixturePlatePreset::SmwMetric20mm,
    );
    if let FixtureKind::FixturePlate { plate_depth_y, .. } = &mut body.kind {
        *plate_depth_y = ParamLength::from_mm(260.0);
    }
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
        "pin_1",
        "Locating Pin 1",
        GridCoord::new(-2, 0),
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
    world.workholding_placement_commands.plate_fixture_idx = Some(fixture_idx);
    world.workholding_placement_commands.plate_fixture_id = Some(fixture_id);
    world.workholding_placement_commands.locating_pin_id = Some(pin_id);
    Ok(())
}

fn given_flip_jig_wizard_applied_once(world: &mut BddWorld) -> Result<(), StepError> {
    ensure_wizard_tools_embedded(world);
    let setup_idx = world.active_setup_idx;
    let _ = world.execute_project_command_with_context(ProjectCommand::ApplyFlipJigWizard {
        setup_idx,
        config: Box::new(chip_project::FlipJigConfig::default()),
    })?;
    Ok(())
}

fn given_metric_plate_with_1_pin_and_1_clamp(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    // Use AlternatingCheckerboard on a metric 20 mm plate so even slots (e.g., (2, 0)) are
    // threaded-only and odd slots (e.g., (-1, 0)) are reamed-dowel-only, enabling strict
    // single-fault verification of `wrong-plate-hole-kind`.
    let mut body = FixtureBody::default_fixture_plate(
        String::new(),
        FixturePlatePreset::SmwMetric20mm.short_name().to_string(),
        FixturePlatePreset::SmwMetric20mm,
    );
    if let FixtureKind::FixturePlate { hole_pattern, .. } = &mut body.kind {
        *hole_pattern = FixtureGridPattern::AlternatingCheckerboard;
    }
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
    let pin_id = match world.execute_project_command(ProjectCommand::AddPlateDowelPin {
        setup_idx,
        fixture_idx,
        pin: FixturePlatePin::new(
            "pin_1",
            "Locating Pin 1",
            GridCoord::new(-1, 0),
            6.0,
            10.0,
            true,
        ),
        snap_to_nearest_valid: false,
    })? {
        CommandOutcome::PlateDowelPinAdded { pin_id, .. } => pin_id,
        other => {
            return Err(StepError::Execution(format!(
                "unexpected AddPlateDowelPin outcome: {other:?}"
            )));
        }
    };
    let _ = world.execute_project_command(ProjectCommand::AddPlateClamp {
        setup_idx,
        fixture_idx,
        clamp: FixturePlateClamp::default_at(
            "clamp_1",
            "Hold-Down Clamp 1",
            GridCoord::new(0, 0),
            0.0,
            6.0,
        ),
        snap_to_nearest_valid: false,
    })?;
    world.workholding_placement_commands.plate_fixture_idx = Some(fixture_idx);
    world.workholding_placement_commands.plate_fixture_id = Some(fixture_id);
    world.workholding_placement_commands.locating_pin_id = Some(pin_id);
    Ok(())
}

fn given_locating_pin_removed(world: &mut BddWorld) -> Result<(), StepError> {
    world.prefix_cache_eligible = false;
    let setup_idx = world.active_setup_idx;
    let fixture_idx = world
        .workholding_placement_commands
        .plate_fixture_idx
        .unwrap_or(0);
    let hardware_id = world
        .workholding_placement_commands
        .locating_pin_id
        .clone()
        .unwrap_or_else(|| "pin_datum_1".to_string());
    let _ = world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::RemovePlateHardware {
            setup_idx,
            fixture_idx,
            hardware_id,
        },
    )?;
    world.workholding_placement_commands.has_pending_undo = true;
    Ok(())
}

fn ensure_wizard_tools_embedded(world: &mut BddWorld) {
    if let Some(proj) = world.take_project_doc() {
        let mut p = proj;
        if p.tools.is_empty() {
            for t in default_starter_tool_library().tools {
                p.ensure_tool_embedded(&t);
            }
        }
        world.install_project(p);
    }
}

// ── When ─────────────────────────────────────────────────────────────────────────────────────────

fn when_add_plate_clamp(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let bolt_dia = args.var_num("bolt_dia")?;
    let strap_h = args.var_num("strap_h")?;
    let setup_idx = world.active_setup_idx;
    let fixture_idx = world
        .workholding_placement_commands
        .plate_fixture_idx
        .unwrap_or(0);
    let _ = world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::AddPlateClamp {
            setup_idx,
            fixture_idx,
            bolt_diameter_mm: bolt_dia,
            strap_height_mm: strap_h,
        },
    )?;
    world.record_observation(
        "plate_clamp_added",
        format!("bolt={bolt_dia:.3}mm strap_h={strap_h:.3}mm"),
    );
    Ok(())
}

fn when_move_locating_pin(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let col = args.var_int("col")? as i32;
    let row = args.var_int("row")? as i32;
    let fixture_idx = world
        .workholding_placement_commands
        .plate_fixture_idx
        .unwrap_or(0);
    let _ = world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::MovePlateLocatingPin {
            setup_idx: 0,
            fixture_idx,
            pin_idx: 0,
            col,
            row,
        },
    )?;
    world.record_observation("moved_pin_grid", format!("({col}, {row})"));
    Ok(())
}

fn when_remove_locating_pin(world: &mut BddWorld) -> Result<(), StepError> {
    let fixture_idx = world
        .workholding_placement_commands
        .plate_fixture_idx
        .unwrap_or(0);
    let hardware_id = world
        .workholding_placement_commands
        .locating_pin_id
        .clone()
        .unwrap_or_else(|| "pin_datum_1".to_string());
    let _ = world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::RemovePlateHardware {
            setup_idx: 0,
            fixture_idx,
            hardware_id,
        },
    )?;
    Ok(())
}

fn when_run_workholding_wizard(
    world: &mut BddWorld,
    wizard_kind: WorkholdingWizardKind,
) -> Result<(), StepError> {
    ensure_wizard_tools_embedded(world);
    let setup_idx = world.active_setup_idx;
    match world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::RunWorkholdingWizard {
            setup_idx,
            wizard_kind,
        },
    )? {
        WorkholdingPlacementCommandOutcome::WizardApplied { created_op_ids } => {
            world.record_observation(
                "wizard_applied",
                format!("{wizard_kind:?} ops={}", created_op_ids.len()),
            );
            world.workholding_placement_commands.wizard_created_op_ids = created_op_ids;
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected RunWorkholdingWizard outcome: {other:?}"
        ))),
    }
}

fn when_submit_invalid_plate_hardware_fault(
    world: &mut BddWorld,
    fault: PlateHardwareFault,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let fixture_idx = world
        .workholding_placement_commands
        .plate_fixture_idx
        .unwrap_or(0);
    match world.dispatch_workholding_placement_command(
        WorkholdingPlacementCommandRequest::SubmitInvalidPlateHardwareFault {
            setup_idx,
            fixture_idx,
            fault,
        },
    )? {
        WorkholdingPlacementCommandOutcome::PlateFault(obs) => {
            world.record_observation(
                "plate_hw_fault",
                format!(
                    "fault={fault:?} rejected={} msg={}",
                    obs.rejected, obs.error_message
                ),
            );
            world.workholding_placement_commands.last_plate_fault = Some(obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected SubmitInvalidPlateHardwareFault outcome: {other:?}"
        ))),
    }
}

// ── Then ─────────────────────────────────────────────────────────────────────────────────────────

fn then_plate_clamp_count(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let expected = args.usize("count")?;
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let fixture_idx = world
        .workholding_placement_commands
        .plate_fixture_idx
        .unwrap_or(0);
    verify_plate_clamp_count(project, world.active_setup_idx, fixture_idx, expected)
}

fn then_plate_clamp_bolt_diameter(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let expected = args.var_num("bolt_dia")?;
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let fixture_idx = world
        .workholding_placement_commands
        .plate_fixture_idx
        .unwrap_or(0);
    verify_plate_clamp_bolt_diameter(project, world.active_setup_idx, fixture_idx, 0, expected)
}

fn then_plate_clamp_strap_height(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let expected = args.var_num("strap_h")?;
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let fixture_idx = world
        .workholding_placement_commands
        .plate_fixture_idx
        .unwrap_or(0);
    verify_plate_clamp_strap_height(project, world.active_setup_idx, fixture_idx, 0, expected)
}

fn then_locating_pin_grid_position(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let col = args.var_int("col")? as i32;
    let row = args.var_int("row")? as i32;
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let fixture_idx = world
        .workholding_placement_commands
        .plate_fixture_idx
        .unwrap_or(0);
    verify_plate_pin_grid(project, 0, fixture_idx, 0, col, row)
}

fn then_plate_pin_count(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let expected = args.usize("count")?;
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let fixture_idx = world
        .workholding_placement_commands
        .plate_fixture_idx
        .unwrap_or(0);
    let setup_idx = if world.active_setup_idx < project.setups.len()
        && project.setups[world.active_setup_idx]
            .fixtures
            .get(fixture_idx)
            .is_some_and(|f| matches!(f.kind, FixtureKind::FixturePlate { .. }))
    {
        world.active_setup_idx
    } else {
        0
    };
    verify_plate_pin_count(project, setup_idx, fixture_idx, expected)
}

fn then_unique_setup_and_sketch_ids(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_unique_setup_and_sketch_ids(project)
}

fn then_wizard_ops_have_compatible_cutters(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_wizard_ops_have_compatible_cutters(
        project,
        &world.workholding_placement_commands.wizard_created_op_ids,
    )
}

fn then_project_at_least_setups(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let min_count = args.usize("count")?;
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_project_at_least_setups(project, min_count)
}

fn then_plate_fault_rejected(
    world: &mut BddWorld,
    expected: PlateHardwareFault,
) -> Result<(), StepError> {
    let obs = world
        .workholding_placement_commands
        .last_plate_fault
        .as_ref()
        .ok_or_else(|| StepError::MissingState("last_plate_fault".to_string()))?;
    verify_plate_fault_rejected(obs, expected)
}

fn then_plate_hardware_list_unchanged(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .workholding_placement_commands
        .last_plate_fault
        .as_ref()
        .ok_or_else(|| StepError::MissingState("last_plate_fault".to_string()))?;
    verify_plate_hardware_unchanged(obs)
}

fn then_active_wcs_references_restored_pin(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let fixture_id = world
        .workholding_placement_commands
        .plate_fixture_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("plate_fixture_id".to_string()))?;
    let pin_id = world
        .workholding_placement_commands
        .locating_pin_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("locating_pin_id".to_string()))?;
    verify_wcs_references_pin(project, world.active_setup_idx, fixture_id, pin_id)
}

// ── Public Falsifiable Verifiers (tested by `p56_negative_tests.rs`) ─────────────────────────────

pub fn verify_plate_clamp_count(
    project: &ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
    expected: usize,
) -> Result<(), StepError> {
    let fix = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.fixtures.get(fixture_idx))
        .ok_or_else(|| StepError::Assertion("missing fixture plate".to_string()))?;
    let FixtureKind::FixturePlate { clamps, .. } = &fix.kind else {
        return Err(StepError::Assertion(format!(
            "fixture '{}' is not a FixturePlate",
            fix.id
        )));
    };
    if clamps.len() != expected {
        return Err(StepError::Assertion(format!(
            "fixture plate '{}' has {} clamp(s), expected {expected}",
            fix.id,
            clamps.len()
        )));
    }
    Ok(())
}

pub fn verify_plate_clamp_bolt_diameter(
    project: &ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
    clamp_idx: usize,
    expected_mm: f64,
) -> Result<(), StepError> {
    let fix = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.fixtures.get(fixture_idx))
        .ok_or_else(|| StepError::Assertion("missing fixture plate".to_string()))?;
    let FixtureKind::FixturePlate { clamps, .. } = &fix.kind else {
        return Err(StepError::Assertion("fixture is not a FixturePlate".into()));
    };
    let clamp = clamps
        .get(clamp_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing clamp #{clamp_idx}")))?;
    let actual = clamp.bolt_diameter.value_mm;
    if (actual - expected_mm).abs() > TOL_MM {
        return Err(StepError::Assertion(format!(
            "clamp '{}' bolt_diameter={actual:.4} mm != expected {expected_mm:.4} mm",
            clamp.id
        )));
    }
    Ok(())
}

pub fn verify_plate_clamp_strap_height(
    project: &ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
    clamp_idx: usize,
    expected_mm: f64,
) -> Result<(), StepError> {
    let fix = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.fixtures.get(fixture_idx))
        .ok_or_else(|| StepError::Assertion("missing fixture plate".to_string()))?;
    let FixtureKind::FixturePlate { clamps, .. } = &fix.kind else {
        return Err(StepError::Assertion("fixture is not a FixturePlate".into()));
    };
    let clamp = clamps
        .get(clamp_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing clamp #{clamp_idx}")))?;
    let actual = clamp.strap_height.value_mm;
    if (actual - expected_mm).abs() > TOL_MM {
        return Err(StepError::Assertion(format!(
            "clamp '{}' strap_height={actual:.4} mm != expected {expected_mm:.4} mm",
            clamp.id
        )));
    }
    Ok(())
}

pub fn verify_plate_pin_grid(
    project: &ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
    pin_idx: usize,
    expected_col: i32,
    expected_row: i32,
) -> Result<(), StepError> {
    let fix = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.fixtures.get(fixture_idx))
        .ok_or_else(|| StepError::Assertion("missing fixture plate".to_string()))?;
    let FixtureKind::FixturePlate { pins, .. } = &fix.kind else {
        return Err(StepError::Assertion("fixture is not a FixturePlate".into()));
    };
    let pin = pins
        .get(pin_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing pin #{pin_idx}")))?;
    if pin.grid.col != expected_col || pin.grid.row != expected_row {
        return Err(StepError::Assertion(format!(
            "locating pin '{}' sits at ({}, {}), expected ({expected_col}, {expected_row})",
            pin.id, pin.grid.col, pin.grid.row
        )));
    }
    Ok(())
}

pub fn verify_plate_pin_count(
    project: &ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
    expected: usize,
) -> Result<(), StepError> {
    let fix = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.fixtures.get(fixture_idx))
        .ok_or_else(|| StepError::Assertion("missing fixture plate".to_string()))?;
    let FixtureKind::FixturePlate { pins, .. } = &fix.kind else {
        return Err(StepError::Assertion("fixture is not a FixturePlate".into()));
    };
    if pins.len() != expected {
        return Err(StepError::Assertion(format!(
            "fixture plate '{}' has {} pin(s), expected {expected}",
            fix.id,
            pins.len()
        )));
    }
    Ok(())
}

pub fn verify_unique_setup_and_sketch_ids(project: &ProjectDocument) -> Result<(), StepError> {
    let mut setup_ids = HashSet::new();
    for s in &project.setups {
        if s.id.trim().is_empty() || !setup_ids.insert(s.id.as_str()) {
            return Err(StepError::Assertion(format!(
                "duplicate or blank setup ID '{}'",
                s.id
            )));
        }
    }
    let mut sketch_ids = HashSet::new();
    for sk in &project.sketches {
        if sk.id.trim().is_empty() || !sketch_ids.insert(sk.id.as_str()) {
            return Err(StepError::Assertion(format!(
                "duplicate or blank sketch ID '{}'",
                sk.id
            )));
        }
    }
    Ok(())
}

pub fn verify_wizard_ops_have_compatible_cutters(
    project: &ProjectDocument,
    created_op_ids: &[String],
) -> Result<(), StepError> {
    if created_op_ids.is_empty() {
        return Err(StepError::Assertion(
            "expected workholding wizard to create at least one operation".to_string(),
        ));
    }
    let target_ids: HashSet<&str> = created_op_ids.iter().map(String::as_str).collect();
    let mut checked = 0usize;
    for setup in &project.setups {
        for op in &setup.operations {
            if !target_ids.contains(op.id.as_str()) {
                continue;
            }
            let Some(ref tid) = op.tool_id else {
                return Err(StepError::Assertion(format!(
                    "wizard operation '{}' ({:?}) has no assigned cutter",
                    op.id, op.kind
                )));
            };
            let tool = project.tools.iter().find(|t| t.id == *tid).ok_or_else(|| {
                StepError::Assertion(format!(
                    "wizard operation '{}' references missing embedded tool '{}'",
                    op.id, tid.0
                ))
            })?;
            if !op.kind.is_compatible_with_tool(tool) {
                return Err(StepError::Assertion(format!(
                    "wizard operation '{}' ({:?}) assigned incompatible cutter '{}'",
                    op.id, op.kind, tool.name
                )));
            }
            checked += 1;
        }
    }
    if checked == 0 {
        return Err(StepError::Assertion(format!(
            "none of wizard created_op_ids {:?} were found in project setups",
            created_op_ids
        )));
    }
    Ok(())
}

pub fn verify_project_at_least_setups(
    project: &ProjectDocument,
    min_count: usize,
) -> Result<(), StepError> {
    if project.setups.len() < min_count {
        return Err(StepError::Assertion(format!(
            "expected project to contain at least {min_count} setups, found {}",
            project.setups.len()
        )));
    }
    Ok(())
}

pub fn verify_plate_fault_rejected(
    obs: &P56PlateFaultObs,
    expected: PlateHardwareFault,
) -> Result<(), StepError> {
    if !obs.rejected {
        return Err(StepError::Assertion(format!(
            "expected plate hardware fault {expected:?} to be rejected, but it succeeded"
        )));
    }
    let msg = obs.error_message.to_ascii_lowercase();
    let matched = match expected {
        PlateHardwareFault::OutOfBoundsPlateSlot => {
            msg.contains("outside")
                || msg.contains("bounds")
                || msg.contains("plate")
                || msg.contains("slot")
        }
        PlateHardwareFault::WrongPlateHoleKind => {
            msg.contains("reamed")
                || msg.contains("threaded")
                || msg.contains("hole")
                || msg.contains("slot")
        }
        PlateHardwareFault::DuplicateHardwareId => {
            msg.contains("duplicate") && (msg.contains("id") || msg.contains("hardware"))
        }
        PlateHardwareFault::UnknownHardwareId => {
            msg.contains("not found") || msg.contains("unknown")
        }
    };
    if !matched {
        return Err(StepError::Assertion(format!(
            "plate hardware fault {expected:?} error message did not match expected reason: '{}'",
            obs.error_message
        )));
    }
    Ok(())
}

pub fn verify_plate_hardware_unchanged(obs: &P56PlateFaultObs) -> Result<(), StepError> {
    if obs.before != obs.after {
        return Err(StepError::Assertion(format!(
            "rejected plate hardware request mutated plate hardware (pins {}->{}, clamps {}->{})",
            obs.before.pins.len(),
            obs.after.pins.len(),
            obs.before.clamps.len(),
            obs.after.clamps.len()
        )));
    }
    Ok(())
}

pub fn verify_wcs_references_pin(
    project: &ProjectDocument,
    setup_idx: usize,
    expected_fixture_id: &str,
    expected_pin_id: &str,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::Assertion(format!("missing setup #{setup_idx}")))?;
    match &setup.wcs.origin {
        WcsOriginMode::FixtureDatumPin {
            fixture_id, pin_id, ..
        } if fixture_id == expected_fixture_id && pin_id == expected_pin_id => Ok(()),
        other => Err(StepError::Assertion(format!(
            "setup '{}' WCS origin expected FixtureDatumPin({expected_fixture_id}, {expected_pin_id}), got {other:?}",
            setup.id
        ))),
    }
}
