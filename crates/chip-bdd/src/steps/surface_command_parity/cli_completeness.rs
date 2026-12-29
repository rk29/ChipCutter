//! Command-line completeness parity steps (`behavior/automation/cli_command_completeness_parity.feature`).

use chip_cad::MeshUnitKind;
use chip_cam::{
    FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin, FixturePlatePreset,
    GeometrySelectionItem, GridCoord, OperationKind, StrategyParams,
};
use chip_math::{DVec2, ParamLength};
use chip_project::ProjectCommand;
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};

use crate::{
    driver::surface_command_parity_types::{
        CliCompletenessObs, SurfaceCommandParityOutcome, SurfaceCommandParityRequest,
    },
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
        when_cli_workholding_action,
    );
    reg.then_template(
        "the reloaded project persists the command-line workholding {action:CliWorkholdingCompletenessAction} outcome",
        then_cli_workholding_persisted,
    );

    reg.when_template(
        "I configure contour holding tabs of spacing {spacing:VarNum} mm via the command-line",
        when_cli_op_set_tabs,
    );
    reg.then_template(
        "the reloaded contour operation persists holding tabs of spacing {spacing:VarNum} mm",
        then_cli_op_tabs_persisted,
    );

    reg.when(
        "I materialize the derived cutting preset for the operation via the command-line",
        when_cli_op_materialize_preset,
    );
    reg.then(
        "the reloaded project tool contains the materialized cutting preset",
        then_cli_materialized_preset_present,
    );

    reg.given_template(
        "command-line keepout precondition state for {action:CliKeepoutCompletenessAction}",
        given_cli_keepout_precondition,
    );
    reg.when_template(
        "I execute command-line keepout completeness action {action:CliKeepoutCompletenessAction}",
        when_cli_keepout_action,
    );
    reg.then_template(
        "the reloaded project persists the command-line keepout {action:CliKeepoutCompletenessAction} outcome",
        then_cli_keepout_persisted,
    );

    reg.given_template(
        "command-line sketch precondition state for {action:CliSketchCompletenessAction}",
        given_cli_sketch_precondition,
    );
    reg.when_template(
        "I execute command-line sketch completeness action {action:CliSketchCompletenessAction}",
        when_cli_sketch_action,
    );
    reg.then_template(
        "the reloaded project persists the command-line sketch {action:CliSketchCompletenessAction} outcome",
        then_cli_sketch_persisted,
    );

    reg.when(
        "I edit the project model entry unit override via the command-line",
        when_cli_project_edit_model,
    );
    reg.then(
        "the reloaded project model entry persists the updated unit override",
        then_cli_model_unit_override_persisted,
    );

    reg.when_template(
        "I submit invalid command-line completeness request {fault:CliCompletenessFault}",
        when_cli_completeness_fault,
    );
    reg.then_template(
        "the command-line completeness request exits non-zero with diagnostic text for {fault:CliCompletenessFault}",
        then_cli_completeness_fault_rejected,
    );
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
    world.execute_project_command(ProjectCommand::AddFixture {
        setup_idx: 0,
        fixture: Box::new(plate),
        register_fixture_model: None,
        undo_label: None,
    })?;
    Ok(())
}

fn given_cli_workholding_precondition(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let action: CliWorkholdingCompletenessAction = args.param("action")?;
    match action {
        CliWorkholdingCompletenessAction::EditFixture
        | CliWorkholdingCompletenessAction::DuplicateFixture
        | CliWorkholdingCompletenessAction::SetAutoAvoid => {
            let clamp = FixtureBody::default_toe_clamp(
                "clamp_1",
                "Front Clamp",
                DVec2::new(-10.0, 15.0),
                0.0,
            );
            world.execute_project_command(ProjectCommand::AddFixture {
                setup_idx: 0,
                fixture: Box::new(clamp),
                register_fixture_model: None,
                undo_label: None,
            })?;
        }
        CliWorkholdingCompletenessAction::ReorderFixture => {
            let clamp_a =
                FixtureBody::default_toe_clamp("clamp_a", "Clamp A", DVec2::new(-10.0, 15.0), 0.0);
            let clamp_b =
                FixtureBody::default_toe_clamp("clamp_b", "Clamp B", DVec2::new(10.0, 15.0), 180.0);
            world.execute_project_command(ProjectCommand::AddFixture {
                setup_idx: 0,
                fixture: Box::new(clamp_a),
                register_fixture_model: None,
                undo_label: None,
            })?;
            world.execute_project_command(ProjectCommand::AddFixture {
                setup_idx: 0,
                fixture: Box::new(clamp_b),
                register_fixture_model: None,
                undo_label: None,
            })?;
        }
        CliWorkholdingCompletenessAction::RemovePlateHardware
        | CliWorkholdingCompletenessAction::EditPlatePin
        | CliWorkholdingCompletenessAction::EditPlateClamp => {
            add_fixture_plate_with_hardware(world)?;
        }
    }
    Ok(())
}

fn when_cli_workholding_action(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let action: CliWorkholdingCompletenessAction = args.param("action")?;
    let out = world
        .dispatch_surface_command_parity(SurfaceCommandParityRequest::CliWorkholding { action })?;
    if let SurfaceCommandParityOutcome::CliCompleteness(obs) = out {
        world.surface_command_parity.cli_obs = Some(*obs);
    }
    Ok(())
}

fn then_cli_workholding_persisted(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let action: CliWorkholdingCompletenessAction = args.param("action")?;
    let obs = world
        .surface_command_parity
        .cli_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 cli_obs".into()))?;
    verify_cli_workholding_persisted(obs, action)
}

pub(crate) fn verify_cli_workholding_persisted(
    obs: &CliCompletenessObs,
    action: CliWorkholdingCompletenessAction,
) -> Result<(), StepError> {
    let setup = obs
        .reloaded_project
        .setups
        .first()
        .ok_or_else(|| StepError::Assertion("reloaded project has no setups".into()))?;
    match action {
        CliWorkholdingCompletenessAction::EditFixture => {
            let f = setup
                .fixtures
                .first()
                .ok_or_else(|| StepError::Assertion("edited fixture missing".into()))?;
            if f.name != "Updated Clamp" || (f.clearance_margin.value_mm - 3.25).abs() > 1e-4 {
                return Err(StepError::Assertion(format!(
                    "expected Updated Clamp @ 3.25mm, got '{}' @ {}mm",
                    f.name, f.clearance_margin.value_mm
                )));
            }
        }
        CliWorkholdingCompletenessAction::DuplicateFixture => {
            if setup.fixtures.len() != 2 || obs.detail_id.is_empty() {
                return Err(StepError::Assertion(format!(
                    "expected 2 fixtures after duplicate, got {}",
                    setup.fixtures.len()
                )));
            }
        }
        CliWorkholdingCompletenessAction::ReorderFixture => {
            let first_id = setup.fixtures.first().map(|f| f.id.as_str()).unwrap_or("");
            if first_id != obs.detail_id {
                return Err(StepError::Assertion(format!(
                    "expected reordered fixture '{}' at index 0, found '{first_id}'",
                    obs.detail_id
                )));
            }
        }
        CliWorkholdingCompletenessAction::SetAutoAvoid => {
            if setup.auto_avoid_fixtures_on_rapids {
                return Err(StepError::Assertion(
                    "expected auto_avoid_fixtures_on_rapids == false after set-auto-avoid".into(),
                ));
            }
        }
        CliWorkholdingCompletenessAction::RemovePlateHardware => {
            let pins_len = match &setup.fixtures[0].kind {
                FixtureKind::FixturePlate { pins, .. } => pins.len(),
                _ => return Err(StepError::Assertion("expected FixturePlate".into())),
            };
            if pins_len != 0 {
                return Err(StepError::Assertion(format!(
                    "expected 0 pins remaining after remove --hardware-id, got {pins_len}"
                )));
            }
        }
        CliWorkholdingCompletenessAction::EditPlatePin => {
            let pin = match &setup.fixtures[0].kind {
                FixtureKind::FixturePlate { pins, .. } => pins.first(),
                _ => None,
            }
            .ok_or_else(|| StepError::Assertion("edited pin missing".into()))?;
            if pin.name != "Datum Pin Edited" || (pin.protrusion.value_mm - 9.5).abs() > 1e-4 {
                return Err(StepError::Assertion(format!(
                    "expected Datum Pin Edited @ 9.5mm, got '{}' @ {}mm",
                    pin.name, pin.protrusion.value_mm
                )));
            }
        }
        CliWorkholdingCompletenessAction::EditPlateClamp => {
            let clamp = match &setup.fixtures[0].kind {
                FixtureKind::FixturePlate { clamps, .. } => clamps.first(),
                _ => None,
            }
            .ok_or_else(|| StepError::Assertion("edited clamp missing".into()))?;
            if clamp.name != "Edited Plate Clamp"
                || (clamp.nose_overhang.value_mm - 7.5).abs() > 1e-4
            {
                return Err(StepError::Assertion(format!(
                    "expected Edited Plate Clamp @ 7.5mm, got '{}' @ {}mm",
                    clamp.name, clamp.nose_overhang.value_mm
                )));
            }
        }
    }
    Ok(())
}

fn when_cli_op_set_tabs(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let tab_spacing_mm = args.var_num("spacing")?;
    let out = world.dispatch_surface_command_parity(SurfaceCommandParityRequest::CliOpSetTabs {
        tab_width_mm: tab_spacing_mm,
    })?;
    if let SurfaceCommandParityOutcome::CliCompleteness(obs) = out {
        world.surface_command_parity.cli_obs = Some(*obs);
    }
    Ok(())
}

fn then_cli_op_tabs_persisted(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let expected_spacing = args.var_num("spacing")?;
    let obs = world
        .surface_command_parity
        .cli_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 cli_obs".into()))?;
    verify_cli_op_tabs_persisted(obs, expected_spacing)
}

pub(crate) fn verify_cli_op_tabs_persisted(
    obs: &CliCompletenessObs,
    expected_spacing_mm: f64,
) -> Result<(), StepError> {
    let op = obs
        .reloaded_project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .ok_or_else(|| StepError::Assertion("missing reloaded contour operation".into()))?;
    let tabs = match &op.strategy {
        Some(StrategyParams::Contour2D(c)) => &c.tabs,
        other => {
            return Err(StepError::Assertion(format!(
                "expected Contour2D op, got {:?}",
                other
            )));
        }
    };
    let spacing_ok = match &tabs.placement {
        chip_cam::TabPlacementMode::Automatic {
            by_spacing: true,
            target_spacing,
            ..
        } => (target_spacing.value_mm - expected_spacing_mm).abs() <= 0.01,
        _ => false,
    };
    if !tabs.enabled || !spacing_ok {
        return Err(StepError::Assertion(format!(
            "expected enabled holding tabs spacing {expected_spacing_mm:.3}mm, got enabled={} placement={:?}",
            tabs.enabled, tabs.placement
        )));
    }
    Ok(())
}

fn when_cli_op_materialize_preset(world: &mut BddWorld) -> Result<(), StepError> {
    let out = world
        .dispatch_surface_command_parity(SurfaceCommandParityRequest::CliOpMaterializePreset)?;
    if let SurfaceCommandParityOutcome::CliCompleteness(obs) = out {
        world.surface_command_parity.cli_obs = Some(*obs);
    }
    Ok(())
}

fn then_cli_materialized_preset_present(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .surface_command_parity
        .cli_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 cli_obs".into()))?;
    verify_cli_materialized_preset_present(obs)
}

pub(crate) fn verify_cli_materialized_preset_present(
    obs: &CliCompletenessObs,
) -> Result<(), StepError> {
    if obs.detail_id.trim().is_empty() {
        return Err(StepError::Assertion(
            "materialize-preset returned empty preset_id".into(),
        ));
    }
    let found = obs
        .reloaded_project
        .tools
        .iter()
        .any(|t| t.presets.iter().any(|p| p.id == obs.detail_id));
    if !found {
        return Err(StepError::Assertion(format!(
            "materialized preset '{}' not found on any reloaded project tool",
            obs.detail_id
        )));
    }
    Ok(())
}

fn add_rect_sketch(world: &mut BddWorld, id: &str, name: &str) -> Result<(), StepError> {
    let setup_id = world
        .project_doc()
        .and_then(|d| d.setups.first())
        .map_or_else(|| "setup_1".to_string(), |s| s.id.clone());
    let mut sk = SketchLayer::new(id, name, setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "rect_1".to_string(),
        name: "Rectangle 1".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: chip_sketch::RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(20.0),
            height: ParamLength::from_mm(12.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    world.execute_project_command(ProjectCommand::AddSketch {
        sketch: Box::new(sk),
        initial_transform: None,
        undo_label: None,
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
            world.execute_project_command(ProjectCommand::AddSharedKeepOut {
                id: Some("ko_shared_1".to_string()),
                name: Some("Shared Zone 1".to_string()),
                selections: vec![sel],
                fixture_ids: Vec::new(),
                radial_clearance: None,
                axial_clearance: None,
                suppressed: false,
                insert_at: None,
                link_to_op: Some((0, 0)),
            })?;
        }
        CliKeepoutCompletenessAction::ReorderShared => {
            world.execute_project_command(ProjectCommand::AddSharedKeepOut {
                id: Some("ko_first".to_string()),
                name: Some("First Shared Zone".to_string()),
                selections: vec![sel.clone()],
                fixture_ids: Vec::new(),
                radial_clearance: None,
                axial_clearance: None,
                suppressed: false,
                insert_at: None,
                link_to_op: None,
            })?;
            world.execute_project_command(ProjectCommand::AddSharedKeepOut {
                id: Some("ko_second".to_string()),
                name: Some("Second Shared Zone".to_string()),
                selections: vec![sel],
                fixture_ids: Vec::new(),
                radial_clearance: None,
                axial_clearance: None,
                suppressed: false,
                insert_at: None,
                link_to_op: None,
            })?;
        }
    }
    Ok(())
}

fn when_cli_keepout_action(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let action: CliKeepoutCompletenessAction = args.param("action")?;
    let out = world
        .dispatch_surface_command_parity(SurfaceCommandParityRequest::CliKeepout { action })?;
    if let SurfaceCommandParityOutcome::CliCompleteness(obs) = out {
        world.surface_command_parity.cli_obs = Some(*obs);
    }
    Ok(())
}

fn then_cli_keepout_persisted(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let action: CliKeepoutCompletenessAction = args.param("action")?;
    let obs = world
        .surface_command_parity
        .cli_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 cli_obs".into()))?;
    verify_cli_keepout_persisted(obs, action)
}

pub(crate) fn verify_cli_keepout_persisted(
    obs: &CliCompletenessObs,
    action: CliKeepoutCompletenessAction,
) -> Result<(), StepError> {
    let proj = &obs.reloaded_project;
    match action {
        CliKeepoutCompletenessAction::PromoteToShared => {
            if !proj.avoid_regions.iter().any(|r| r.id == obs.detail_id) {
                return Err(StepError::Assertion(format!(
                    "promoted keep-out '{}' missing from reloaded avoid_regions",
                    obs.detail_id
                )));
            }
        }
        CliKeepoutCompletenessAction::DetachToLocal => {
            let op = &proj.setups[0].operations[0];
            if op.avoid.shared_region_ids.contains(&obs.detail_id) || op.avoid.selections.is_empty()
            {
                return Err(StepError::Assertion(
                    "detached keep-out must be unlinked from shared_region_ids and copied into local selections".into(),
                ));
            }
        }
        CliKeepoutCompletenessAction::ReorderShared => {
            let first = proj
                .avoid_regions
                .first()
                .map(|r| r.id.as_str())
                .unwrap_or("");
            if first != obs.detail_id {
                return Err(StepError::Assertion(format!(
                    "expected reordered keep-out '{}' at index 0, found '{first}'",
                    obs.detail_id
                )));
            }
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

fn when_cli_sketch_action(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let action: CliSketchCompletenessAction = args.param("action")?;
    let out =
        world.dispatch_surface_command_parity(SurfaceCommandParityRequest::CliSketch { action })?;
    if let SurfaceCommandParityOutcome::CliCompleteness(obs) = out {
        world.surface_command_parity.cli_obs = Some(*obs);
    }
    Ok(())
}

fn then_cli_sketch_persisted(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let action: CliSketchCompletenessAction = args.param("action")?;
    let obs = world
        .surface_command_parity
        .cli_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 cli_obs".into()))?;
    verify_cli_sketch_persisted(obs, action)
}

pub(crate) fn verify_cli_sketch_persisted(
    obs: &CliCompletenessObs,
    action: CliSketchCompletenessAction,
) -> Result<(), StepError> {
    let proj = &obs.reloaded_project;
    match action {
        CliSketchCompletenessAction::RemoveSketch => {
            if !proj.sketches.is_empty() {
                return Err(StepError::Assertion(format!(
                    "expected 0 sketches after remove, got {}",
                    proj.sketches.len()
                )));
            }
        }
        CliSketchCompletenessAction::DuplicateSketch => {
            if proj.sketches.len() != 2 || obs.detail_id.is_empty() {
                return Err(StepError::Assertion(format!(
                    "expected 2 sketches after duplicate, got {}",
                    proj.sketches.len()
                )));
            }
        }
        CliSketchCompletenessAction::ReorderSketch => {
            let first = proj.sketches.first().map(|s| s.id.as_str()).unwrap_or("");
            if first != obs.detail_id {
                return Err(StepError::Assertion(format!(
                    "expected reordered sketch '{}' at index 0, found '{first}'",
                    obs.detail_id
                )));
            }
        }
        CliSketchCompletenessAction::EditSketch => {
            let sk = proj
                .sketches
                .first()
                .ok_or_else(|| StepError::Assertion("edited sketch missing".into()))?;
            if sk.name != "Edited Sketch Title"
                || (sk.cut_depth_default.value_mm - 4.5).abs() > 1e-4
            {
                return Err(StepError::Assertion(format!(
                    "expected Edited Sketch Title @ 4.5mm, got '{}' @ {}mm",
                    sk.name, sk.cut_depth_default.value_mm
                )));
            }
        }
        CliSketchCompletenessAction::DuplicateEntity => {
            let count = proj.sketches.first().map_or(0, |s| s.entities.len());
            if count != 2 {
                return Err(StepError::Assertion(format!(
                    "expected 2 entities after duplicate-entity, got {count}"
                )));
            }
        }
    }
    Ok(())
}

fn when_cli_project_edit_model(world: &mut BddWorld) -> Result<(), StepError> {
    let out =
        world.dispatch_surface_command_parity(SurfaceCommandParityRequest::CliProjectEditModel)?;
    if let SurfaceCommandParityOutcome::CliCompleteness(obs) = out {
        world.surface_command_parity.cli_obs = Some(*obs);
    }
    Ok(())
}

fn then_cli_model_unit_override_persisted(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .surface_command_parity
        .cli_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 cli_obs".into()))?;
    verify_cli_model_unit_override_persisted(obs)
}

pub(crate) fn verify_cli_model_unit_override_persisted(
    obs: &CliCompletenessObs,
) -> Result<(), StepError> {
    let m = obs
        .reloaded_project
        .models
        .first()
        .ok_or_else(|| StepError::Assertion("reloaded project has no models".into()))?;
    if m.unit_override != Some(MeshUnitKind::Inch) {
        return Err(StepError::Assertion(format!(
            "expected model unit_override == Some(Inch), got {:?}",
            m.unit_override
        )));
    }
    Ok(())
}

fn when_cli_completeness_fault(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let fault: CliCompletenessFault = args.param("fault")?;
    let out = world.dispatch_surface_command_parity(
        SurfaceCommandParityRequest::CliCompletenessFault { fault },
    )?;
    if let SurfaceCommandParityOutcome::CliCompleteness(obs) = out {
        world.surface_command_parity.cli_obs = Some(*obs);
    }
    Ok(())
}

fn then_cli_completeness_fault_rejected(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let fault: CliCompletenessFault = args.param("fault")?;
    let obs = world
        .surface_command_parity
        .cli_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 cli_obs".into()))?;
    verify_cli_completeness_fault_rejected(obs, fault)
}

pub(crate) fn verify_cli_completeness_fault_rejected(
    obs: &CliCompletenessObs,
    fault: CliCompletenessFault,
) -> Result<(), StepError> {
    if obs.exit_code == 0 {
        return Err(StepError::Assertion(format!(
            "expected non-zero exit code for fault {fault:?}, got 0"
        )));
    }
    if obs.stderr.trim().is_empty() {
        return Err(StepError::Assertion(format!(
            "expected non-empty diagnostic stderr for fault {fault:?}"
        )));
    }
    Ok(())
}

#[allow(dead_code)]
fn _keep_imports_used() -> (DVec2, OperationKind) {
    (DVec2::ZERO, OperationKind::Facing)
}
