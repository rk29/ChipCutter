//! CAD Model Management & Associative Reload (`D8`) 4-driver parity steps and pure read-only
//! verifiers.

use chip_cad::{MeshUnitKind, SelectionBinding, SurfaceKind};
use chip_cam::{
    FixtureBody, FixtureKind, GeometrySelectionItem, Operation, OperationKind, OperationStatus,
    PartPatternSpec, PartSelector, SetupModelTransform, SetupPartPlacement,
};
use chip_project::{ModelEntry, ModelRole, ProjectDocument, compute_sha256_hex};
use chip_tools::{CutterGeometry, default_starter_tool_library};

use crate::{
    builders::geometry::{build_block_step_and_doc_named, build_parametric_multi_body_step},
    driver::models_persistence_commands_types::{
        ModelsPersistenceCommandOutcome, ModelsPersistenceCommandRequest, P58ModelReloadFaultObs,
    },
    registry::{StepError, StepRegistry},
    steps::params::{ModelReloadFault, ModelRoleParam},
    template::StepArgs,
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // ── Given ────────────────────────────────────────────────────────────────────────────────────
    reg.given(
        "an auxiliary part model has been added and removed from the project",
        given_aux_model_added_and_removed,
    );
    reg.given(
        "an auxiliary model referenced by a setup part placement, an imported-model fixture, and a part pattern",
        given_aux_model_referenced_by_placement_fixture_and_pattern,
    );
    reg.given(
        "a 2d-pocket operation with a flat-endmill cutter selecting a pocket face",
        given_pocket_op_selecting_pocket_face,
    );
    reg.given(
        "the auxiliary model has been removed from the project",
        given_aux_model_removed_for_undo,
    );

    // ── When ─────────────────────────────────────────────────────────────────────────────────────
    reg.when(
        "I add a new auxiliary part model to the project",
        when_add_new_aux_part_model,
    );
    reg.when(
        "I remove the auxiliary model from the project",
        when_remove_aux_model,
    );
    reg.when_template(
        "I translate the primary part model by {shift_x:VarNum} mm in X and {shift_y:VarNum} mm in Y",
        when_translate_primary_model,
    );
    reg.when(
        "I update the primary model metadata to fixture role with inch import units",
        when_update_primary_model_metadata_fixture_inch,
    );
    reg.when(
        "I submit a model metadata update matching the current role and import units",
        when_submit_noop_model_metadata_update,
    );
    reg.when(
        "I reload the primary part model from a compatible revised CAD file",
        when_reload_primary_compatible,
    );
    reg.when(
        "I reload the primary part model from an incompatible CAD file with re-selection disallowed",
        when_reload_primary_incompatible_strict,
    );
    reg.when_template(
        "I submit an invalid {fault:ModelReloadFault} model management or reload request",
        when_submit_invalid_model_reload_fault,
    );

    // ── Then ─────────────────────────────────────────────────────────────────────────────────────
    reg.then(
        "the project contains two part models with distinct identifiers",
        then_two_part_models_distinct_ids,
    );
    reg.then(
        "the first setup facing operation is flagged out of date",
        then_first_setup_facing_dirty,
    );
    reg.then(
        "the auxiliary model is absent from the project models list",
        then_aux_model_absent,
    );
    reg.then(
        "no setup retains part placements referencing the removed model",
        then_no_part_placements_for_removed_model,
    );
    reg.then(
        "no setup retains imported-model fixtures referencing the removed model",
        then_no_imported_fixtures_for_removed_model,
    );
    reg.then(
        "no setup retains part patterns referencing the removed model",
        then_no_part_patterns_for_removed_model,
    );
    reg.then_template(
        "the primary part model translation equals {shift_x:VarNum} mm in X and {shift_y:VarNum} mm in Y",
        then_primary_model_translation_equals,
    );
    reg.then_template(
        "the primary model role equals {role:ModelRoleParam}",
        then_primary_model_role_equals,
    );
    reg.then(
        "the primary model import unit override equals inch",
        then_primary_model_unit_override_inch,
    );
    reg.then(
        "the primary part model checksum matches the revised CAD file",
        then_primary_checksum_matches_revised,
    );
    reg.then(
        "the pocket operation retains valid face bindings",
        then_pocket_op_retains_valid_face_bindings,
    );
    reg.then_template(
        "the model management or reload request is rejected with a {fault:ModelReloadFault} error",
        then_model_reload_fault_rejected,
    );
    reg.then(
        "the primary part model checksum remains unchanged",
        then_primary_checksum_unchanged,
    );
    reg.then(
        "the pocket operation remains up to date",
        then_pocket_op_remains_clean,
    );
    reg.then(
        "the project models list and model transforms remain unchanged",
        then_models_and_transforms_unchanged,
    );
    reg.then(
        "the auxiliary model is present in the project models list",
        then_aux_model_present,
    );
    reg.then(
        "the setup contains the restored imported-model fixture referencing the auxiliary model",
        then_setup_contains_restored_imported_fixture,
    );
    reg.then(
        "the setup contains the restored part placement and part pattern referencing the auxiliary model",
        then_setup_contains_restored_placement_and_pattern,
    );
}

// ── Geometry Fixture Helpers ─────────────────────────────────────────────────────────────────────

fn build_aux_block_step(file_name: &str) -> Result<Vec<u8>, StepError> {
    let (step, _) = build_block_step_and_doc_named(file_name, 30.0, 24.0, 12.0)?;
    Ok(step.into_bytes())
}

fn build_compatible_revised_step(world: &BddWorld) -> Result<(String, Vec<u8>), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let sz = doc.aabb_mm.size();
    let file_name = "p58_compatible_v2.step".to_string();
    let (step, _) = build_block_step_and_doc_named(&file_name, sz.x, sz.y, sz.z + 0.5)?;
    Ok((file_name, step.into_bytes()))
}

fn build_incompatible_revised_step() -> (String, Vec<u8>) {
    let file_name = "p58_incompatible_v2.step".to_string();
    let step = build_parametric_multi_body_step(
        &file_name,
        &[("DisplacedTinyBlock", [350.0, 350.0, 180.0], [5.0, 5.0, 4.0])],
    );
    (file_name, step.into_bytes())
}

fn top_planar_face_selection(world: &BddWorld) -> Result<GeometrySelectionItem, StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let top_face = doc
        .faces
        .iter()
        .filter(|f| matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.9))
        .max_by(|a, b| {
            a.signature
                .centroid_mm
                .z
                .total_cmp(&b.signature.centroid_mm.z)
        })
        .ok_or_else(|| StepError::MissingState("top planar face on cad_doc".to_string()))?;
    let primary_id = world
        .project_doc()
        .and_then(|p| p.primary_part_model())
        .map(|m| m.id.clone());
    Ok(GeometrySelectionItem::PlanarFace {
        binding: SelectionBinding {
            model_id: primary_id,
            body_id: top_face.body_id,
            last_index: top_face.id.0,
            signature: top_face.signature.clone(),
        },
    })
}

fn ensure_pocket_op_with_face_binding(world: &mut BddWorld) -> Result<(), StepError> {
    let sel = top_planar_face_selection(world)?;
    let setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    let flat_id = if let Some(existing) = project
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
    {
        Some(existing.id.clone())
    } else if let Some(starter_flat) = default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
    {
        let tid = starter_flat.id.clone();
        project.ensure_tool_embedded(&starter_flat);
        Some(tid)
    } else {
        None
    };
    let mut op = Operation::new("op_p58_pocket", "2D Pocket", OperationKind::Pocket2D);
    op.tool_id = flat_id;
    op.selections = vec![sel];
    op.runtime_status = OperationStatus::Dirty;
    if let Some(setup) = project.setups.get_mut(setup_idx) {
        setup.operations.push(op);
        Ok(())
    } else {
        Err(StepError::MissingState(format!("setup #{setup_idx}")))
    }
}

// ── Given Implementations ────────────────────────────────────────────────────────────────────────

fn given_aux_model_added_and_removed(world: &mut BddWorld) -> Result<(), StepError> {
    world.prefix_cache_eligible = false;
    let bytes = build_aux_block_step("aux_first.step")?;
    world
        .model_files
        .insert("aux_first.step".to_string(), bytes.clone());
    let added_id = match world.dispatch_models_persistence_command(
        ModelsPersistenceCommandRequest::AddAuxiliaryPartModel {
            file_name: "aux_first.step".to_string(),
            bytes,
            explicit_id: None,
        },
    )? {
        ModelsPersistenceCommandOutcome::ModelAdded { model_id, .. } => model_id,
        other => {
            return Err(StepError::Execution(format!(
                "unexpected AddAuxiliaryPartModel outcome: {other:?}"
            )));
        }
    };
    world.models_persistence_commands.prior_removed_model_id = Some(added_id.clone());
    let _ = world.dispatch_models_persistence_command(
        ModelsPersistenceCommandRequest::RemoveModel { model_id: added_id },
    )?;
    // Restore clean baseline on existing ops so the subsequent `When I add a new auxiliary part model`
    // proves AddModel itself flags Setup 1 and carryover Setup 2 out of date.
    world.with_project_setup(|project| {
        for setup in &mut project.setups {
            for op in &mut setup.operations {
                op.runtime_status = OperationStatus::Clean;
            }
        }
    });
    Ok(())
}

fn given_aux_model_referenced_by_placement_fixture_and_pattern(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.prefix_cache_eligible = false;
    let aux_file = "aux_ref_model.step".to_string();
    let aux_bytes = build_aux_block_step(&aux_file)?;
    let aux_sha = compute_sha256_hex(&aux_bytes);
    world.model_files.insert(aux_file.clone(), aux_bytes);

    let aux_id = "aux_model_ref".to_string();
    let needs_setup = world.project_doc().is_none_or(|p| p.setups.is_empty());
    if needs_setup {
        let _ = crate::builders::world_context::add_contextual_setup(
            world,
            crate::steps::params::SetupKind::ThreeAxis.to_context(),
            crate::steps::params::StockPreset::RectangularBox.to_context(),
            None,
        )?;
    }
    let mut project = world.edit_project_doc()?;
    project
        .models
        .push(ModelEntry::new(&aux_id, &aux_file, &aux_sha));
    let setup = project
        .setups
        .first_mut()
        .ok_or_else(|| StepError::MissingState("setup 0".to_string()))?;
    setup.part_placements.push(SetupPartPlacement {
        model_id: aux_id.clone(),
        body_index: Some(0),
        body_name_hint: None,
        instance_id: None,
        pattern_id: None,
        included: true,
        transform: SetupModelTransform {
            translate_mm: [80.0, 0.0, 0.0],
            ..SetupModelTransform::default()
        },
        mirror_x: false,
        mirror_y: false,
    });
    let mut imp_fix =
        FixtureBody::default_imported_model("fix_imported_aux", "Imported Aux Fixture", &aux_id);
    imp_fix.enabled = false;
    if let FixtureKind::ImportedModel { offset_wcs, .. } = &mut imp_fix.kind {
        offset_wcs[0] = chip_math::ParamLength::from_mm(120.0);
    }
    setup.fixtures.push(imp_fix);
    setup.part_patterns.push(PartPatternSpec::Rectangular2D {
        pattern_id: "pat_aux_1".to_string(),
        source: PartSelector::whole_model(&aux_id),
        count_x: 2,
        count_y: 1,
        spacing_x_mm: 40.0,
        spacing_y_mm: 0.0,
        alternating_mirror_x: false,
    });
    drop(project);
    world.models_persistence_commands.auxiliary_model_id = Some(aux_id);
    world.record_observation("aux_model_id", "aux_model_ref");
    Ok(())
}

fn given_pocket_op_selecting_pocket_face(world: &mut BddWorld) -> Result<(), StepError> {
    ensure_pocket_op_with_face_binding(world)
}

fn given_aux_model_removed_for_undo(world: &mut BddWorld) -> Result<(), StepError> {
    world.prefix_cache_eligible = false;
    let aux_id = world
        .models_persistence_commands
        .auxiliary_model_id
        .clone()
        .ok_or_else(|| StepError::MissingState("auxiliary_model_id".to_string()))?;
    let _ = world.dispatch_models_persistence_command(
        ModelsPersistenceCommandRequest::RemoveModel { model_id: aux_id },
    )?;
    world.models_persistence_commands.has_pending_undo = true;
    Ok(())
}

// ── When Implementations ─────────────────────────────────────────────────────────────────────────

fn when_add_new_aux_part_model(world: &mut BddWorld) -> Result<(), StepError> {
    let bytes = build_aux_block_step("aux_second.step")?;
    world
        .model_files
        .insert("aux_second.step".to_string(), bytes.clone());
    match world.dispatch_models_persistence_command(
        ModelsPersistenceCommandRequest::AddAuxiliaryPartModel {
            file_name: "aux_second.step".to_string(),
            bytes,
            explicit_id: None,
        },
    )? {
        ModelsPersistenceCommandOutcome::ModelAdded {
            model_id,
            model_count,
        } => {
            world.models_persistence_commands.auxiliary_model_id = Some(model_id.clone());
            world.record_observation("added_aux_model_id", model_id);
            world.record_observation("model_count_after_add", model_count.to_string());
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected AddAuxiliaryPartModel outcome: {other:?}"
        ))),
    }
}

fn when_remove_aux_model(world: &mut BddWorld) -> Result<(), StepError> {
    let aux_id = world
        .models_persistence_commands
        .auxiliary_model_id
        .clone()
        .ok_or_else(|| StepError::MissingState("auxiliary_model_id".to_string()))?;
    match world.dispatch_models_persistence_command(
        ModelsPersistenceCommandRequest::RemoveModel {
            model_id: aux_id.clone(),
        },
    )? {
        ModelsPersistenceCommandOutcome::ModelRemoved {
            remaining_models, ..
        } => {
            world.record_observation("removed_model_id", aux_id);
            world.record_observation("remaining_models", remaining_models.to_string());
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected RemoveModel outcome: {other:?}"
        ))),
    }
}

fn when_translate_primary_model(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let sx = args.var_num("shift_x")?;
    let sy = args.var_num("shift_y")?;
    let _ = world.dispatch_models_persistence_command(
        ModelsPersistenceCommandRequest::TranslatePrimaryModel {
            shift_x_mm: sx,
            shift_y_mm: sy,
        },
    )?;
    world.record_observation("translated_primary_xy_mm", format!("({sx:.3}, {sy:.3})"));
    Ok(())
}

fn when_update_primary_model_metadata_fixture_inch(world: &mut BddWorld) -> Result<(), StepError> {
    let _ = world.dispatch_models_persistence_command(
        ModelsPersistenceCommandRequest::UpdatePrimaryModelMetadata {
            role: Some(ModelRole::Fixture),
            unit_override: Some(Some(MeshUnitKind::Inch)),
        },
    )?;
    world.record_observation("updated_model_metadata", "role=fixture, unit=inch");
    Ok(())
}

fn when_submit_noop_model_metadata_update(world: &mut BddWorld) -> Result<(), StepError> {
    let (cur_role, cur_unit) = world
        .project_doc()
        .and_then(|p| p.models.first())
        .map(|m| (m.role, m.unit_override))
        .ok_or_else(|| StepError::MissingState("primary model".to_string()))?;
    let out = world.dispatch_models_persistence_command(
        ModelsPersistenceCommandRequest::UpdatePrimaryModelMetadata {
            role: Some(cur_role),
            unit_override: Some(cur_unit),
        },
    )?;
    if let ModelsPersistenceCommandOutcome::ModelMetadataUpdated { changed } = out {
        world.record_observation("noop_metadata_changed", changed.to_string());
    }
    Ok(())
}

fn when_reload_primary_compatible(world: &mut BddWorld) -> Result<(), StepError> {
    let (file_name, step_bytes) = build_compatible_revised_step(world)?;
    let expected_sha = compute_sha256_hex(&step_bytes);
    world.models_persistence_commands.expected_reload_sha256 = Some(expected_sha.clone());
    match world.dispatch_models_persistence_command(
        ModelsPersistenceCommandRequest::ReloadPrimaryModelCad {
            file_name,
            step_bytes,
            allow_needs_repick: false,
        },
    )? {
        ModelsPersistenceCommandOutcome::ModelReloaded {
            new_sha256,
            rebound_dirty_count,
            needs_repick_count,
        } => {
            world.models_persistence_commands.last_reload_rebound_dirty = Some(rebound_dirty_count);
            world.models_persistence_commands.last_reload_needs_repick = Some(needs_repick_count);
            world.record_observation("reloaded_sha256", new_sha256);
            world.record_observation("rebound_dirty_count", rebound_dirty_count.to_string());
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected compatible reload outcome: {other:?}"
        ))),
    }
}

fn when_reload_primary_incompatible_strict(world: &mut BddWorld) -> Result<(), StepError> {
    let orig_sha = world
        .project_doc()
        .and_then(|p| p.models.first())
        .map(|m| m.sha256.clone())
        .ok_or_else(|| StepError::MissingState("primary model sha256".to_string()))?;
    world.models_persistence_commands.original_primary_sha256 = Some(orig_sha);
    let (file_name, step_bytes) = build_incompatible_revised_step();
    match world.dispatch_models_persistence_command(
        ModelsPersistenceCommandRequest::ReloadPrimaryModelCad {
            file_name,
            step_bytes,
            allow_needs_repick: false,
        },
    )? {
        ModelsPersistenceCommandOutcome::ModelReloadFaultObserved(obs) => {
            world.record_observation("reload_strict_rejected", obs.rejected.to_string());
            world.models_persistence_commands.last_model_reload_fault = Some(obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "expected incompatible strict reload rejection, got: {other:?}"
        ))),
    }
}

fn when_submit_invalid_model_reload_fault(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let fault = args.param::<ModelReloadFault>("fault")?;
    if fault == ModelReloadFault::ReloadNeedsRepickRejected {
        let has_sel = world
            .project_doc()
            .and_then(|p| p.setups.first())
            .is_some_and(|s| s.operations.iter().any(|o| !o.selections.is_empty()));
        if !has_sel {
            ensure_pocket_op_with_face_binding(world)?;
        }
    }
    let aux_bytes = build_aux_block_step("aux_fault_probe.step")?;
    let (incompat_name, incompat_bytes) = build_incompatible_revised_step();
    match world.dispatch_models_persistence_command(
        ModelsPersistenceCommandRequest::SubmitInvalidModelReloadFault {
            fault,
            aux_file_name: "aux_fault_probe.step".to_string(),
            aux_bytes,
            incompatible_step_name: incompat_name,
            incompatible_step_bytes: incompat_bytes,
        },
    )? {
        ModelsPersistenceCommandOutcome::ModelReloadFaultObserved(obs) => {
            world.record_observation("fault_kind", fault.as_token());
            world.record_observation("fault_rejected", obs.rejected.to_string());
            world.models_persistence_commands.last_model_reload_fault = Some(obs);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected invalid model/reload fault outcome: {other:?}"
        ))),
    }
}

// ── Pure Read-Only Verifiers (Negative-Tested in `p58_negative_tests.rs`) ────────────────────────

pub fn verify_two_part_models_distinct_ids(project: &ProjectDocument) -> Result<(), StepError> {
    let parts: Vec<&ModelEntry> = project
        .models
        .iter()
        .filter(|m| m.role == ModelRole::Part)
        .collect();
    if parts.len() != 2 {
        return Err(StepError::Assertion(format!(
            "expected exactly 2 part models, found {}",
            parts.len()
        )));
    }
    if parts[0].id.trim().is_empty() || parts[1].id.trim().is_empty() {
        return Err(StepError::Assertion(
            "part model identifiers must be non-empty".to_string(),
        ));
    }
    if parts[0].id == parts[1].id {
        return Err(StepError::Assertion(format!(
            "part models share duplicate identifier '{}'",
            parts[0].id
        )));
    }
    Ok(())
}

pub fn verify_first_setup_facing_dirty(project: &ProjectDocument) -> Result<(), StepError> {
    let op = project
        .setups
        .first()
        .and_then(|s| {
            s.operations
                .iter()
                .find(|o| o.kind == OperationKind::Facing)
        })
        .ok_or_else(|| StepError::MissingState("first setup facing operation".to_string()))?;
    if op.runtime_status != OperationStatus::Dirty {
        return Err(StepError::Assertion(format!(
            "expected first setup facing op '{}' to be Dirty, got {:?}",
            op.id, op.runtime_status
        )));
    }
    Ok(())
}

pub fn verify_model_absent(project: &ProjectDocument, model_id: &str) -> Result<(), StepError> {
    if project.models.iter().any(|m| m.id == model_id) {
        return Err(StepError::Assertion(format!(
            "expected model '{model_id}' to be absent from project models"
        )));
    }
    Ok(())
}

pub fn verify_model_present(project: &ProjectDocument, model_id: &str) -> Result<(), StepError> {
    if !project.models.iter().any(|m| m.id == model_id) {
        return Err(StepError::Assertion(format!(
            "expected model '{model_id}' to be present in project models"
        )));
    }
    Ok(())
}

pub fn verify_no_part_placements_referencing(
    project: &ProjectDocument,
    model_id: &str,
) -> Result<(), StepError> {
    for setup in &project.setups {
        if setup.part_placements.iter().any(|p| p.model_id == model_id) {
            return Err(StepError::Assertion(format!(
                "setup '{}' still retains a part placement referencing removed model '{model_id}'",
                setup.id
            )));
        }
    }
    Ok(())
}

pub fn verify_no_imported_fixtures_referencing(
    project: &ProjectDocument,
    model_id: &str,
) -> Result<(), StepError> {
    for setup in &project.setups {
        if setup.fixtures.iter().any(|f| {
            matches!(&f.kind, FixtureKind::ImportedModel { model_id: mid, .. } if mid == model_id)
        }) {
            return Err(StepError::Assertion(format!(
                "setup '{}' still retains an ImportedModel fixture referencing removed model '{model_id}'",
                setup.id
            )));
        }
    }
    Ok(())
}

pub fn verify_no_part_patterns_referencing(
    project: &ProjectDocument,
    model_id: &str,
) -> Result<(), StepError> {
    for setup in &project.setups {
        if setup
            .part_patterns
            .iter()
            .any(|p| p.source().model_id == model_id)
        {
            return Err(StepError::Assertion(format!(
                "setup '{}' still retains a part pattern referencing removed model '{model_id}'",
                setup.id
            )));
        }
    }
    Ok(())
}

pub fn verify_primary_model_translation_xy(
    project: &ProjectDocument,
    expected_x: f64,
    expected_y: f64,
) -> Result<(), StepError> {
    let m = project
        .models
        .first()
        .ok_or_else(|| StepError::MissingState("primary model".to_string()))?;
    let [tx, ty, _] = m.transform.translate_mm;
    if (tx - expected_x).abs() > 1e-3 || (ty - expected_y).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "expected primary model translation ({expected_x:.3}, {expected_y:.3}), got ({tx:.3}, {ty:.3})"
        )));
    }
    Ok(())
}

pub fn verify_primary_model_role(
    project: &ProjectDocument,
    expected: ModelRoleParam,
) -> Result<(), StepError> {
    let m = project
        .models
        .first()
        .ok_or_else(|| StepError::MissingState("primary model".to_string()))?;
    let want = match expected {
        ModelRoleParam::Part => ModelRole::Part,
        ModelRoleParam::Fixture => ModelRole::Fixture,
    };
    if m.role != want {
        return Err(StepError::Assertion(format!(
            "expected primary model role {:?}, got {:?}",
            want, m.role
        )));
    }
    Ok(())
}

pub fn verify_primary_model_unit_override(
    project: &ProjectDocument,
    expected: Option<MeshUnitKind>,
) -> Result<(), StepError> {
    let m = project
        .models
        .first()
        .ok_or_else(|| StepError::MissingState("primary model".to_string()))?;
    if m.unit_override != expected {
        return Err(StepError::Assertion(format!(
            "expected primary model unit_override {:?}, got {:?}",
            expected, m.unit_override
        )));
    }
    Ok(())
}

pub fn verify_primary_model_checksum(
    project: &ProjectDocument,
    expected_sha256: &str,
) -> Result<(), StepError> {
    let m = project
        .models
        .first()
        .ok_or_else(|| StepError::MissingState("primary model".to_string()))?;
    if m.sha256 != expected_sha256 {
        return Err(StepError::Assertion(format!(
            "expected primary model sha256 '{expected_sha256}', got '{}'",
            m.sha256
        )));
    }
    Ok(())
}

pub fn verify_pocket_op_valid_face_bindings(
    project: &ProjectDocument,
    needs_repick_count: usize,
) -> Result<(), StepError> {
    if needs_repick_count != 0 {
        return Err(StepError::Assertion(format!(
            "expected 0 needs_repick bindings after compatible reload, got {needs_repick_count}"
        )));
    }
    let op = project
        .setups
        .first()
        .and_then(|s| {
            s.operations
                .iter()
                .find(|o| o.kind == OperationKind::Pocket2D)
        })
        .ok_or_else(|| StepError::MissingState("pocket operation".to_string()))?;
    if op.selections.is_empty() {
        return Err(StepError::Assertion(
            "pocket operation lost its face selections on reload".to_string(),
        ));
    }
    if matches!(op.runtime_status, OperationStatus::NeedsRepick { .. }) {
        return Err(StepError::Assertion(format!(
            "pocket operation '{}' entered NeedsRepick after compatible reload",
            op.id
        )));
    }
    Ok(())
}

pub fn verify_pocket_op_clean(project: &ProjectDocument) -> Result<(), StepError> {
    let op = project
        .setups
        .first()
        .and_then(|s| {
            s.operations
                .iter()
                .find(|o| o.kind == OperationKind::Pocket2D)
        })
        .ok_or_else(|| StepError::MissingState("pocket operation".to_string()))?;
    if op.runtime_status != OperationStatus::Clean {
        return Err(StepError::Assertion(format!(
            "expected pocket operation '{}' to remain Clean, got {:?}",
            op.id, op.runtime_status
        )));
    }
    Ok(())
}

pub fn verify_model_reload_fault_rejected(
    obs: &P58ModelReloadFaultObs,
    expected_fault: ModelReloadFault,
) -> Result<(), StepError> {
    if obs.fault != expected_fault {
        return Err(StepError::Assertion(format!(
            "expected fault {:?}, recorded {:?}",
            expected_fault, obs.fault
        )));
    }
    if !obs.rejected {
        return Err(StepError::Assertion(format!(
            "fault {:?} was not rejected",
            expected_fault
        )));
    }
    if obs.error_message.trim().is_empty() {
        return Err(StepError::Assertion(format!(
            "fault {:?} produced an empty error message",
            expected_fault
        )));
    }
    Ok(())
}

pub fn verify_models_snapshot_unchanged(obs: &P58ModelReloadFaultObs) -> Result<(), StepError> {
    if obs.before != obs.after {
        return Err(StepError::Assertion(format!(
            "models mutated despite rejected {:?} request",
            obs.fault
        )));
    }
    Ok(())
}

pub fn verify_restored_imported_fixture(
    project: &ProjectDocument,
    model_id: &str,
) -> Result<(), StepError> {
    let found = project.setups.first().is_some_and(|s| {
        s.fixtures.iter().any(|f| {
            matches!(&f.kind, FixtureKind::ImportedModel { model_id: mid, .. } if mid == model_id)
        })
    });
    if !found {
        return Err(StepError::Assertion(format!(
            "expected restored ImportedModel fixture referencing '{model_id}'"
        )));
    }
    Ok(())
}

pub fn verify_restored_placement_and_pattern(
    project: &ProjectDocument,
    model_id: &str,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .first()
        .ok_or_else(|| StepError::MissingState("setup 0".to_string()))?;
    let has_placement = setup.part_placements.iter().any(|p| p.model_id == model_id);
    let has_pattern = setup
        .part_patterns
        .iter()
        .any(|p| p.source().model_id == model_id);
    if !has_placement || !has_pattern {
        return Err(StepError::Assertion(format!(
            "expected restored placement ({has_placement}) and pattern ({has_pattern}) for '{model_id}'"
        )));
    }
    Ok(())
}

// ── Then Step Bindings ───────────────────────────────────────────────────────────────────────────

fn then_two_part_models_distinct_ids(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_two_part_models_distinct_ids(project)
}

fn then_first_setup_facing_dirty(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_first_setup_facing_dirty(project)
}

fn then_aux_model_absent(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let aux_id = world
        .models_persistence_commands
        .auxiliary_model_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("auxiliary_model_id".to_string()))?;
    verify_model_absent(project, aux_id)
}

fn then_no_part_placements_for_removed_model(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let aux_id = world
        .models_persistence_commands
        .auxiliary_model_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("auxiliary_model_id".to_string()))?;
    verify_no_part_placements_referencing(project, aux_id)
}

fn then_no_imported_fixtures_for_removed_model(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let aux_id = world
        .models_persistence_commands
        .auxiliary_model_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("auxiliary_model_id".to_string()))?;
    verify_no_imported_fixtures_referencing(project, aux_id)
}

fn then_no_part_patterns_for_removed_model(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let aux_id = world
        .models_persistence_commands
        .auxiliary_model_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("auxiliary_model_id".to_string()))?;
    verify_no_part_patterns_referencing(project, aux_id)
}

fn then_primary_model_translation_equals(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let sx = args.var_num("shift_x")?;
    let sy = args.var_num("shift_y")?;
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_primary_model_translation_xy(project, sx, sy)
}

fn then_primary_model_role_equals(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let role = args.param::<ModelRoleParam>("role")?;
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_primary_model_role(project, role)
}

fn then_primary_model_unit_override_inch(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_primary_model_unit_override(project, Some(MeshUnitKind::Inch))
}

fn then_primary_checksum_matches_revised(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let expected = world
        .models_persistence_commands
        .expected_reload_sha256
        .as_deref()
        .ok_or_else(|| StepError::MissingState("expected_reload_sha256".to_string()))?;
    verify_primary_model_checksum(project, expected)
}

fn then_pocket_op_retains_valid_face_bindings(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let needs_repick = world
        .models_persistence_commands
        .last_reload_needs_repick
        .unwrap_or(0);
    verify_pocket_op_valid_face_bindings(project, needs_repick)
}

fn then_model_reload_fault_rejected(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let fault = args.param::<ModelReloadFault>("fault")?;
    let obs = world
        .models_persistence_commands
        .last_model_reload_fault
        .as_ref()
        .ok_or_else(|| StepError::MissingState("last_model_reload_fault".to_string()))?;
    verify_model_reload_fault_rejected(obs, fault)
}

fn then_primary_checksum_unchanged(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let orig = world
        .models_persistence_commands
        .original_primary_sha256
        .as_deref()
        .ok_or_else(|| StepError::MissingState("original_primary_sha256".to_string()))?;
    verify_primary_model_checksum(project, orig)
}

fn then_pocket_op_remains_clean(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_pocket_op_clean(project)
}

fn then_models_and_transforms_unchanged(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .models_persistence_commands
        .last_model_reload_fault
        .as_ref()
        .ok_or_else(|| StepError::MissingState("last_model_reload_fault".to_string()))?;
    verify_models_snapshot_unchanged(obs)
}

fn then_aux_model_present(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let aux_id = world
        .models_persistence_commands
        .auxiliary_model_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("auxiliary_model_id".to_string()))?;
    verify_model_present(project, aux_id)
}

fn then_setup_contains_restored_imported_fixture(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let aux_id = world
        .models_persistence_commands
        .auxiliary_model_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("auxiliary_model_id".to_string()))?;
    verify_restored_imported_fixture(project, aux_id)
}

fn then_setup_contains_restored_placement_and_pattern(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let aux_id = world
        .models_persistence_commands
        .auxiliary_model_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("auxiliary_model_id".to_string()))?;
    verify_restored_placement_and_pattern(project, aux_id)
}
