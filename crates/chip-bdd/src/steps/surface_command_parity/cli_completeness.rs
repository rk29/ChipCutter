//! Command-line completeness parity steps (`behavior/automation/cli_command_completeness_parity.feature`).

use chip_cad::MeshUnitKind;
use chip_cam::{
    FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin, FixturePlatePreset,
    GeometrySelectionItem, GridCoord, StrategyParams,
};
use chip_math::DVec2;
use chip_project::ProjectCommand;

use super::dispatch_cli_completeness;
use crate::{
    driver::surface_command_parity_types::{CliCompletenessObs, CliCompletenessRequest as Req},
    registry::{StepError, StepRegistry},
    steps::params::{
        CliCompletenessFault, CliKeepoutCompletenessAction, CliSketchCompletenessAction,
        CliWorkholdingCompletenessAction,
    },
    template::StepArgs,
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    reg.given_template(
        "command-line workholding precondition state for {action:CliWorkholdingCompletenessAction}",
        given_cli_workholding_precondition,
    );
    reg.when_template(
        "I execute command-line workholding completeness action {action:CliWorkholdingCompletenessAction}",
        |w: &mut BddWorld, args: &StepArgs| {
            dispatch_cli_completeness(w, Req::Workholding { action: args.param("action")? })
        },
    );
    reg.then_template(
        "the reloaded project persists the command-line workholding {action:CliWorkholdingCompletenessAction} outcome",
        |w: &mut BddWorld, args: &StepArgs| {
            let obs = require_state!(w.surface_command_parity.cli_obs.as_ref(), "p60 cli_obs");
            verify_cli_workholding_persisted(obs, args.param("action")?)
        },
    );

    reg.when_template(
        "I configure contour holding tabs of spacing {spacing:VarNum} mm via the command-line",
        |w: &mut BddWorld, args: &StepArgs| {
            dispatch_cli_completeness(
                w,
                Req::OpSetTabs {
                    tab_width_mm: args.var_num("spacing")?,
                },
            )
        },
    );
    reg.then_template(
        "the reloaded contour operation persists holding tabs of spacing {spacing:VarNum} mm",
        |w: &mut BddWorld, args: &StepArgs| {
            let obs = require_state!(w.surface_command_parity.cli_obs.as_ref(), "p60 cli_obs");
            verify_cli_op_tabs_persisted(obs, args.var_num("spacing")?)
        },
    );

    reg.when(
        "I materialize the derived cutting preset for the operation via the command-line",
        |w| dispatch_cli_completeness(w, Req::OpMaterializePreset),
    );
    reg.then(
        "the reloaded project tool contains the materialized cutting preset",
        then_slot!(surface_command_parity.cli_obs, "p60 cli_obs" => verify_cli_materialized_preset_present),
    );

    reg.given_template(
        "command-line keepout precondition state for {action:CliKeepoutCompletenessAction}",
        given_cli_keepout_precondition,
    );
    reg.when_template(
        "I execute command-line keepout completeness action {action:CliKeepoutCompletenessAction}",
        |w: &mut BddWorld, args: &StepArgs| {
            dispatch_cli_completeness(
                w,
                Req::Keepout {
                    action: args.param("action")?,
                },
            )
        },
    );
    reg.then_template(
        "the reloaded project persists the command-line keepout {action:CliKeepoutCompletenessAction} outcome",
        |w: &mut BddWorld, args: &StepArgs| {
            let obs = require_state!(w.surface_command_parity.cli_obs.as_ref(), "p60 cli_obs");
            verify_cli_keepout_persisted(obs, args.param("action")?)
        },
    );

    reg.given_template(
        "command-line sketch precondition state for {action:CliSketchCompletenessAction}",
        given_cli_sketch_precondition,
    );
    reg.when_template(
        "I execute command-line sketch completeness action {action:CliSketchCompletenessAction}",
        |w: &mut BddWorld, args: &StepArgs| {
            dispatch_cli_completeness(
                w,
                Req::Sketch {
                    action: args.param("action")?,
                },
            )
        },
    );
    reg.then_template(
        "the reloaded project persists the command-line sketch {action:CliSketchCompletenessAction} outcome",
        |w: &mut BddWorld, args: &StepArgs| {
            let obs = require_state!(w.surface_command_parity.cli_obs.as_ref(), "p60 cli_obs");
            verify_cli_sketch_persisted(obs, args.param("action")?)
        },
    );

    reg.when(
        "I edit the project model entry unit override via the command-line",
        |w| dispatch_cli_completeness(w, Req::ProjectEditModel),
    );
    reg.then(
        "the reloaded project model entry persists the updated unit override",
        then_slot!(surface_command_parity.cli_obs, "p60 cli_obs" => verify_cli_model_unit_override_persisted),
    );

    reg.when_template(
        "I submit invalid command-line completeness request {fault:CliCompletenessFault}",
        |w: &mut BddWorld, args: &StepArgs| {
            dispatch_cli_completeness(
                w,
                Req::CompletenessFault {
                    fault: args.param("fault")?,
                },
            )
        },
    );
    reg.then_template(
        "the command-line completeness request exits non-zero with diagnostic text for {fault:CliCompletenessFault}",
        |w: &mut BddWorld, args: &StepArgs| {
            let obs = require_state!(w.surface_command_parity.cli_obs.as_ref(), "p60 cli_obs");
            verify_cli_completeness_fault_rejected(obs, args.param("fault")?)
        },
    );
}

fn add_fixture(world: &mut BddWorld, fixture: FixtureBody) -> Result<(), StepError> {
    world.execute_project_command(ProjectCommand::AddFixture {
        setup_idx: 0,
        fixture: Box::new(fixture),
        register_fixture_model: None,
        undo_label: None,
    })?;
    Ok(())
}

fn add_fixture_plate_with_hardware(world: &mut BddWorld) -> Result<(), StepError> {
    let mut plate = FixtureBody::default_fixture_plate(
        "plate_1",
        "SMW Plate",
        FixturePlatePreset::SmwMetric20mm,
    );
    if let FixtureKind::FixturePlate { pins, clamps, .. } = &mut plate.kind {
        pins.push(FixturePlatePin::new(
            "pin_1",
            "Locating Pin 1",
            GridCoord::new(1, 0),
            6.0,
            6.0,
            false,
        ));
        clamps.push(FixturePlateClamp::default_at(
            "pclamp_1",
            "Plate Clamp 1",
            GridCoord::new(0, 1),
            0.0,
            6.0,
        ));
    }
    add_fixture(world, plate)
}

fn given_cli_workholding_precondition(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    match args.param::<CliWorkholdingCompletenessAction>("action")? {
        CliWorkholdingCompletenessAction::EditFixture
        | CliWorkholdingCompletenessAction::DuplicateFixture
        | CliWorkholdingCompletenessAction::SetAutoAvoid => add_fixture(
            world,
            FixtureBody::default_toe_clamp("clamp_1", "Front Clamp", DVec2::new(-10.0, 15.0), 0.0),
        ),
        CliWorkholdingCompletenessAction::ReorderFixture => {
            add_fixture(
                world,
                FixtureBody::default_toe_clamp("clamp_a", "Clamp A", DVec2::new(-10.0, 15.0), 0.0),
            )?;
            add_fixture(
                world,
                FixtureBody::default_toe_clamp("clamp_b", "Clamp B", DVec2::new(10.0, 15.0), 180.0),
            )
        }
        CliWorkholdingCompletenessAction::RemovePlateHardware
        | CliWorkholdingCompletenessAction::EditPlatePin
        | CliWorkholdingCompletenessAction::EditPlateClamp => {
            add_fixture_plate_with_hardware(world)
        }
    }
}

pub(crate) fn verify_cli_workholding_persisted(
    obs: &CliCompletenessObs,
    action: CliWorkholdingCompletenessAction,
) -> Result<(), StepError> {
    let setup = require_step!(
        obs.reloaded_project.setups.first(),
        "reloaded project has no setups"
    );
    match action {
        CliWorkholdingCompletenessAction::EditFixture => {
            let f = require_step!(setup.fixtures.first(), "edited fixture missing");
            ensure_step!(
                f.name == "Updated Clamp" && (f.clearance_margin.value_mm - 3.25).abs() <= 1e-4,
                "expected Updated Clamp @ 3.25mm, got '{}' @ {}mm",
                f.name,
                f.clearance_margin.value_mm
            );
        }
        CliWorkholdingCompletenessAction::DuplicateFixture => {
            ensure_step!(
                setup.fixtures.len() == 2 && !obs.detail_id.is_empty(),
                "expected 2 fixtures after duplicate, got {}",
                setup.fixtures.len()
            );
        }
        CliWorkholdingCompletenessAction::ReorderFixture => {
            let first_id = setup.fixtures.first().map(|f| f.id.as_str()).unwrap_or("");
            ensure_step!(
                first_id == obs.detail_id,
                "expected reordered fixture '{}' at index 0, found '{first_id}'",
                obs.detail_id
            );
        }
        CliWorkholdingCompletenessAction::SetAutoAvoid => {
            ensure_step!(
                !setup.auto_avoid_fixtures_on_rapids,
                "expected auto_avoid_fixtures_on_rapids == false after set-auto-avoid"
            );
        }
        CliWorkholdingCompletenessAction::RemovePlateHardware => {
            let pins_len = match &setup.fixtures[0].kind {
                FixtureKind::FixturePlate { pins, .. } => pins.len(),
                _ => return Err(StepError::Assertion("expected FixturePlate".into())),
            };
            ensure_step!(
                pins_len == 0,
                "expected 0 pins remaining after remove --hardware-id, got {pins_len}"
            );
        }
        CliWorkholdingCompletenessAction::EditPlatePin => {
            let pin = match &setup.fixtures[0].kind {
                FixtureKind::FixturePlate { pins, .. } => pins.first(),
                _ => None,
            }
            .ok_or_else(|| StepError::Assertion("edited pin missing".into()))?;
            ensure_step!(
                pin.name == "Datum Pin Edited" && (pin.protrusion.value_mm - 9.5).abs() <= 1e-4,
                "expected Datum Pin Edited @ 9.5mm, got '{}' @ {}mm",
                pin.name,
                pin.protrusion.value_mm
            );
        }
        CliWorkholdingCompletenessAction::EditPlateClamp => {
            let clamp = match &setup.fixtures[0].kind {
                FixtureKind::FixturePlate { clamps, .. } => clamps.first(),
                _ => None,
            }
            .ok_or_else(|| StepError::Assertion("edited clamp missing".into()))?;
            ensure_step!(
                clamp.name == "Edited Plate Clamp"
                    && (clamp.nose_overhang.value_mm - 7.5).abs() <= 1e-4,
                "expected Edited Plate Clamp @ 7.5mm, got '{}' @ {}mm",
                clamp.name,
                clamp.nose_overhang.value_mm
            );
        }
    }
    Ok(())
}

pub(crate) fn verify_cli_op_tabs_persisted(
    obs: &CliCompletenessObs,
    expected_spacing_mm: f64,
) -> Result<(), StepError> {
    let op = require_step!(
        obs.reloaded_project
            .setups
            .first()
            .and_then(|s| s.operations.first()),
        "missing reloaded contour operation"
    );
    let tabs = match &op.strategy {
        Some(StrategyParams::Contour2D(c)) => &c.tabs,
        other => {
            return Err(StepError::Assertion(format!(
                "expected Contour2D op, got {other:?}"
            )));
        }
    };
    let spacing_ok = matches!(
        &tabs.placement,
        chip_cam::TabPlacementMode::Automatic {
            by_spacing: true,
            target_spacing,
            ..
        } if (target_spacing.value_mm - expected_spacing_mm).abs() <= 0.01
    );
    ensure_step!(
        tabs.enabled && spacing_ok,
        "expected enabled holding tabs spacing {expected_spacing_mm:.3}mm, got enabled={} placement={:?}",
        tabs.enabled,
        tabs.placement
    );
    Ok(())
}

pub(crate) fn verify_cli_materialized_preset_present(
    obs: &CliCompletenessObs,
) -> Result<(), StepError> {
    ensure_step!(
        !obs.detail_id.trim().is_empty(),
        "materialize-preset returned empty preset_id"
    );
    let found = obs
        .reloaded_project
        .tools
        .iter()
        .any(|t| t.presets.iter().any(|p| p.id == obs.detail_id));
    ensure_step!(
        found,
        "materialized preset '{}' not found on any reloaded project tool",
        obs.detail_id
    );
    Ok(())
}

fn add_rect_sketch(world: &mut BddWorld, id: &str, name: &str) -> Result<(), StepError> {
    let setup_id = world
        .project_doc()
        .and_then(|d| d.setups.first())
        .map_or_else(|| "setup_1".to_string(), |s| s.id.clone());
    let sk = crate::builders::geometry::make_centered_rect_sketch(
        id, name, &setup_id, 0.0, 0.0, 20.0, 12.0,
    );
    world.execute_project_command(ProjectCommand::AddSketch {
        sketch: Box::new(sk),
        initial_transform: None,
        undo_label: None,
    })?;
    Ok(())
}

fn add_shared_keepout(
    world: &mut BddWorld,
    id: &str,
    name: &str,
    sel: GeometrySelectionItem,
    link_to_op: Option<(usize, usize)>,
) -> Result<(), StepError> {
    world.execute_project_command(ProjectCommand::AddSharedKeepOut {
        id: Some(id.to_string()),
        name: Some(name.to_string()),
        selections: vec![sel],
        fixture_ids: Vec::new(),
        radial_clearance: None,
        axial_clearance: None,
        suppressed: false,
        insert_at: None,
        link_to_op,
    })?;
    Ok(())
}

fn given_cli_keepout_precondition(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let action: CliKeepoutCompletenessAction = args.param("action")?;
    add_rect_sketch(world, "sk_ko", "Keepout Sketch")?;
    let sel = GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_ko".to_string(),
        entity_id: "rect_1".to_string(),
        reverse: false,
        side_flip: false,
    };
    match action {
        CliKeepoutCompletenessAction::PromoteToShared => {
            world.execute_project_command(ProjectCommand::SetOperationSelections {
                setup_idx: 0,
                op_idx: 0,
                target: chip_project::SelectionTarget::LocalAvoid,
                mode: chip_project::SelectionEditMode::Replace,
                items: vec![sel],
            })?;
        }
        CliKeepoutCompletenessAction::DetachToLocal => {
            add_shared_keepout(world, "ko_shared_1", "Shared Zone 1", sel, Some((0, 0)))?;
        }
        CliKeepoutCompletenessAction::ReorderShared => {
            add_shared_keepout(world, "ko_first", "First Shared Zone", sel.clone(), None)?;
            add_shared_keepout(world, "ko_second", "Second Shared Zone", sel, None)?;
        }
    }
    Ok(())
}

pub(crate) fn verify_cli_keepout_persisted(
    obs: &CliCompletenessObs,
    action: CliKeepoutCompletenessAction,
) -> Result<(), StepError> {
    let proj = &obs.reloaded_project;
    match action {
        CliKeepoutCompletenessAction::PromoteToShared => ensure_step!(
            proj.avoid_regions.iter().any(|r| r.id == obs.detail_id),
            "promoted keep-out '{}' missing from reloaded avoid_regions",
            obs.detail_id
        ),
        CliKeepoutCompletenessAction::DetachToLocal => {
            let op = &proj.setups[0].operations[0];
            ensure_step!(
                !op.avoid.shared_region_ids.contains(&obs.detail_id)
                    && !op.avoid.selections.is_empty(),
                "detached keep-out must be unlinked from shared_region_ids and copied into local selections"
            );
        }
        CliKeepoutCompletenessAction::ReorderShared => {
            let first = proj
                .avoid_regions
                .first()
                .map(|r| r.id.as_str())
                .unwrap_or("");
            ensure_step!(
                first == obs.detail_id,
                "expected reordered keep-out '{}' at index 0, found '{first}'",
                obs.detail_id
            );
        }
    }
    Ok(())
}

fn given_cli_sketch_precondition(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let action: CliSketchCompletenessAction = args.param("action")?;
    add_rect_sketch(world, "sk_primary", "Primary Sketch")?;
    if matches!(action, CliSketchCompletenessAction::ReorderSketch) {
        add_rect_sketch(world, "sk_secondary", "Secondary Sketch")?;
    }
    Ok(())
}

pub(crate) fn verify_cli_sketch_persisted(
    obs: &CliCompletenessObs,
    action: CliSketchCompletenessAction,
) -> Result<(), StepError> {
    let proj = &obs.reloaded_project;
    match action {
        CliSketchCompletenessAction::RemoveSketch => ensure_step!(
            proj.sketches.is_empty(),
            "expected 0 sketches after remove, got {}",
            proj.sketches.len()
        ),
        CliSketchCompletenessAction::DuplicateSketch => ensure_step!(
            proj.sketches.len() == 2 && !obs.detail_id.is_empty(),
            "expected 2 sketches after duplicate, got {}",
            proj.sketches.len()
        ),
        CliSketchCompletenessAction::ReorderSketch => {
            let first = proj.sketches.first().map(|s| s.id.as_str()).unwrap_or("");
            ensure_step!(
                first == obs.detail_id,
                "expected reordered sketch '{}' at index 0, found '{first}'",
                obs.detail_id
            );
        }
        CliSketchCompletenessAction::EditSketch => {
            let sk = require_step!(proj.sketches.first(), "edited sketch missing");
            ensure_step!(
                sk.name == "Edited Sketch Title"
                    && (sk.cut_depth_default.value_mm - 4.5).abs() <= 1e-4,
                "expected Edited Sketch Title @ 4.5mm, got '{}' @ {}mm",
                sk.name,
                sk.cut_depth_default.value_mm
            );
        }
        CliSketchCompletenessAction::DuplicateEntity => {
            let count = proj.sketches.first().map_or(0, |s| s.entities.len());
            ensure_step!(
                count == 2,
                "expected 2 entities after duplicate-entity, got {count}"
            );
        }
    }
    Ok(())
}

pub(crate) fn verify_cli_model_unit_override_persisted(
    obs: &CliCompletenessObs,
) -> Result<(), StepError> {
    let m = require_step!(
        obs.reloaded_project.models.first(),
        "reloaded project has no models"
    );
    ensure_step!(
        m.unit_override == Some(MeshUnitKind::Inch),
        "expected model unit_override == Some(Inch), got {:?}",
        m.unit_override
    );
    Ok(())
}

pub(crate) fn verify_cli_completeness_fault_rejected(
    obs: &CliCompletenessObs,
    fault: CliCompletenessFault,
) -> Result<(), StepError> {
    ensure_step!(
        obs.exit_code != 0 && !obs.stderr.trim().is_empty(),
        "expected non-zero exit code & diagnostic stderr for fault {fault:?}, got exit={} stderr='{}'",
        obs.exit_code,
        obs.stderr
    );
    Ok(())
}
