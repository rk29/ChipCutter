//! Background `JobDispatcher` generation, mid-flight cancellation, selective single-operation
//! cache reuse, and shared keep-out invalidation BDD steps.

use std::{collections::HashSet, sync::Arc};

use chip_cam::{
    GeneratedToolpath, GeometrySelectionItem, Operation, OperationStatus, SharedAvoidRegion,
    ToolpathStats,
};
use chip_math::ParamLength;
use chip_project::{OperationInputHash, ProjectDocument, compute_operation_input_hash};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};

use crate::{
    driver::{DriverBackgroundCancelOutcome, DriverBackgroundGenOutcome, DriverGenerateRequest},
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

/// Snapshot of an operation's input hash, cache residency, and toolpath metrics.
#[derive(Debug, Clone)]
pub struct CachedOpSnapshot {
    pub op_id: String,
    pub hash: OperationInputHash,
    pub toolpath: Arc<GeneratedToolpath>,
    pub segment_count: usize,
    pub cutting_distance_mm: f64,
}

/// Captured selective-regeneration and keep-out invalidation evidence.
#[derive(Debug, Clone)]
pub struct SelectiveRegenObservation {
    pub op0_id: String,
    pub op1_id: String,
    pub dirty_ids_after_op1_edit: Vec<String>,
    pub op0_before: CachedOpSnapshot,
    pub op1_before: CachedOpSnapshot,
    pub op0_hash_after_edit: OperationInputHash,
    pub op1_hash_after_edit: OperationInputHash,
    pub op0_cache_hit_after_edit: bool,
    pub op1_cache_hit_after_edit: bool,
    pub op0_status_after_edit: OperationStatus,
    pub op1_status_after_edit: OperationStatus,
    pub op0_after_gen2: Option<CachedOpSnapshot>,
    pub op1_after_gen2: Option<CachedOpSnapshot>,
    pub op0_arc_reused_after_gen2: bool,
    pub op1_arc_changed_after_gen2: bool,
    pub op0_hash_after_keepout: Option<OperationInputHash>,
    pub op1_hash_after_keepout: Option<OperationInputHash>,
    pub op0_cache_hit_before_keepout_regen: bool,
    pub op1_cache_hit_before_keepout_regen: bool,
    pub op0_after_keepout: Option<CachedOpSnapshot>,
    pub op1_after_keepout: Option<CachedOpSnapshot>,
    pub op0_status_after_keepout: Option<OperationStatus>,
    pub op1_status_after_keepout: Option<OperationStatus>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    // Reusable precondition step
    reg.given(
        "toolpaths have been generated for the setup",
        given_toolpaths_generated_for_setup,
    );

    // Async background multi-op generation
    reg.when(
        "I start background toolpath generation for the setup",
        when_start_background_toolpath_generation,
    );
    reg.then(
        "background toolpath generation reports staged progress and completes with valid toolpaths for every operation",
        then_background_generation_reports_progress_and_completes,
    );

    // Async background cancellation
    reg.when(
        "I start and cancel background toolpath generation for the setup",
        when_start_and_cancel_background_generation,
    );
    reg.then(
        "background toolpath generation settles idle without leaving operations in Generating or Error state and preserves pre-existing cached toolpaths",
        then_background_cancel_stops_cleanly,
    );

    // Selective single-op cache reuse & keep-out regeneration
    reg.when(
        "I edit cutting parameters on the second operation only",
        when_edit_cutting_params_on_second_op,
    );
    reg.when(
        "I link a shared keep-out region to the setup operations and regenerate toolpaths",
        when_link_keepout_and_regenerate_toolpaths,
    );
    reg.then(
        "the first operation retains its cached generated toolpath",
        then_first_op_retains_cached_toolpath,
    );
    reg.then(
        "only the second operation regenerates a new toolpath",
        then_second_op_regenerates_new_toolpath,
    );
    reg.then(
        "linking the keep-out region invalidates prior hashes and regenerates Clean non-empty toolpaths for every affected operation",
        then_keepout_regenerates_affected_ops_cleanly,
    );
}

fn given_toolpaths_generated_for_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = crate::steps::common::generate_project_for_world(world, None, None)?;
    if !outcome.is_ok() {
        return Err(StepError::Execution(format!(
            "precondition toolpath generation failed: {:?}",
            outcome.errors
        )));
    }
    Ok(())
}

// ── Async background multi-operation generation ──────────────────────────────────────────────────

fn when_start_background_toolpath_generation(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;

    let setup_idx = world.active_setup_idx;
    let res = world.driver.run_background_generation(
        &mut project,
        cad_doc,
        world.cad_revision,
        &mut world.toolpath_cache,
        Some(setup_idx),
    );
    world.install_project(project);
    let outcome = res?;
    world.mark_driver_exercised();
    world.project_state.p45_m3.bg_gen_outcome = Some(outcome);
    Ok(())
}

/// Verifies background generation polled staged progress, finished non-busy with zero errors,
/// and produced valid non-empty `Clean` cached toolpaths for every active operation.
pub fn verify_background_generation_completed(
    outcome: &DriverBackgroundGenOutcome,
    project: &ProjectDocument,
    cache: &chip_project::ToolpathCache,
    cad_revision: u64,
    setup_idx: usize,
) -> Result<(), StepError> {
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
    let active_ops: Vec<(usize, &Operation)> = setup
        .operations
        .iter()
        .enumerate()
        .filter(|(_, o)| !o.suppressed)
        .collect();
    if active_ops.len() < 2 {
        return Err(StepError::Assertion(format!(
            "expected at least 2 active operations in setup '{}', found {}",
            setup.id,
            active_ops.len()
        )));
    }
    if outcome.queued_count < active_ops.len() {
        return Err(StepError::Assertion(format!(
            "expected JobDispatcher to queue at least {} ops, queued {}",
            active_ops.len(),
            outcome.queued_count
        )));
    }
    if outcome.progress_snapshots.is_empty() {
        return Err(StepError::Assertion(
            "background generation never captured staged progress snapshots".to_string(),
        ));
    }
    if !outcome.idle_at_end {
        return Err(StepError::Assertion(
            "background JobDispatcher remained busy after completion".to_string(),
        ));
    }
    for &(o_idx, op) in &active_ops {
        if op.runtime_status != OperationStatus::Clean {
            return Err(StepError::Assertion(format!(
                "expected operation '{}' runtime_status == Clean, got {:?}",
                op.id, op.runtime_status
            )));
        }
        let Some((_, tp)) = cache.get_for_operation(project, setup_idx, o_idx, cad_revision) else {
            return Err(StepError::Assertion(format!(
                "operation '{}' missing from ToolpathCache after background generation",
                op.id
            )));
        };
        if tp.stats.linear_move_count + tp.stats.arc_move_count + tp.stats.drill_cycle_count == 0 {
            return Err(StepError::Assertion(format!(
                "operation '{}' generated zero toolpath segments",
                op.id
            )));
        }
    }
    Ok(())
}

fn then_background_generation_reports_progress_and_completes(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let outcome = world
        .project_state
        .p45_m3
        .bg_gen_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p45_m3.bg_gen_outcome".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_background_generation_completed(
        outcome,
        project,
        &world.toolpath_cache,
        world.cad_revision,
        world.active_setup_idx,
    )
}

// ── Mid-flight background cancellation ───────────────────────────────────────────────────────────

fn when_start_and_cancel_background_generation(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let setup_idx = world.active_setup_idx;

    if let Some(setup) = project.setups.get_mut(setup_idx) {
        for op in &mut setup.operations {
            op.passes.multiple_depths = true;
            op.passes.max_stepdown = ParamLength::from_mm(0.8);
        }
    }

    let prior_hash = OperationInputHash([0xA5; 32]);
    let prior_tp = Arc::new(GeneratedToolpath {
        op_id: "prior_sentinel".to_string(),
        events: Vec::new(),
        segments_wcs: Vec::new(),
        stats: ToolpathStats::default(),
        tab_markers_wcs: Vec::new(),
        warnings: Vec::new(),
        clearing_stage: None,
        rapid_lifts_inserted: 0,
        max_lifted_z_wcs: 0.0,
    });
    if let Some(op0_id) = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.operations.first())
        .map(|o| o.id.clone())
    {
        world
            .toolpath_cache
            .insert(op0_id, prior_hash, Arc::clone(&prior_tp));
    }
    world.project_state.p45_m3.bg_cancel_prior_op0_tp = Some(prior_tp);

    let res = world.driver.start_and_cancel_background_generation(
        &mut project,
        cad_doc,
        world.cad_revision,
        &mut world.toolpath_cache,
        setup_idx,
    );
    world.install_project(project);
    let outcome = res?;
    world.mark_driver_exercised();
    world.project_state.p45_m3.bg_cancel_outcome = Some(outcome);
    Ok(())
}

/// Verifies cancelled background generation settled idle with zero in-flight tasks, left no
/// operations stuck in `Generating` or `Error` state, left no empty cached toolpaths,
/// and preserved unrelated prior cached entries intact.
pub fn verify_background_cancel_clean(
    outcome: &DriverBackgroundCancelOutcome,
    project: &ProjectDocument,
    cache: &chip_project::ToolpathCache,
    cad_revision: u64,
    setup_idx: usize,
    prior_op0_tp: Option<&Arc<GeneratedToolpath>>,
) -> Result<(), StepError> {
    if outcome.queued_count == 0 {
        return Err(StepError::Assertion(
            "background cancel test queued zero operations".to_string(),
        ));
    }
    if !outcome.idle_after_cancel {
        return Err(StepError::Assertion(
            "background JobDispatcher failed to settle idle after cancel_all".to_string(),
        ));
    }
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
    for (o_idx, op) in setup.operations.iter().enumerate() {
        if matches!(
            op.runtime_status,
            OperationStatus::Generating | OperationStatus::Error { .. }
        ) {
            return Err(StepError::Assertion(format!(
                "operation '{}' has corrupt post-cancel status {:?}",
                op.id, op.runtime_status
            )));
        }
        if let Some((_, tp)) = cache.get_for_operation(project, setup_idx, o_idx, cad_revision)
            && tp.stats.linear_move_count + tp.stats.arc_move_count + tp.stats.drill_cycle_count
                == 0
        {
            return Err(StepError::Assertion(format!(
                "cancellation left an empty/partial toolpath cached for '{}'",
                op.id
            )));
        }
    }
    if let (Some(expected_prior), Some(op0)) = (prior_op0_tp, setup.operations.first()) {
        let Some(preserved) = cache.get(&op0.id, OperationInputHash([0xA5; 32])) else {
            return Err(StepError::Assertion(
                "cancellation evicted or corrupted pre-existing valid cached toolpath".to_string(),
            ));
        };
        if !Arc::ptr_eq(&preserved, expected_prior) {
            return Err(StepError::Assertion(
                "cancellation overwrote pre-existing valid cached toolpath Arc".to_string(),
            ));
        }
    }
    Ok(())
}

fn then_background_cancel_stops_cleanly(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = world
        .project_state
        .p45_m3
        .bg_cancel_outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p45_m3.bg_cancel_outcome".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    verify_background_cancel_clean(
        outcome,
        project,
        &world.toolpath_cache,
        world.cad_revision,
        world.active_setup_idx,
        world.project_state.p45_m3.bg_cancel_prior_op0_tp.as_ref(),
    )
}

// ── Selective single-op cache reuse & keep-out regeneration ──────────────────────────────────────

fn snapshot_cached_op(
    world: &BddWorld,
    project: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
) -> Result<CachedOpSnapshot, StepError> {
    let op = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.operations.get(op_idx))
        .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx} op #{op_idx}")))?;
    let (hash, tp) = world
        .toolpath_cache
        .get_for_operation(project, setup_idx, op_idx, world.cad_revision)
        .ok_or_else(|| {
            StepError::MissingState(format!("cached toolpath for op '{}' ({op_idx})", op.id))
        })?;
    Ok(CachedOpSnapshot {
        op_id: op.id.clone(),
        hash,
        segment_count: tp.stats.linear_move_count
            + tp.stats.arc_move_count
            + tp.stats.drill_cycle_count,
        cutting_distance_mm: tp.stats.cutting_distance_mm,
        toolpath: tp,
    })
}

fn when_edit_cutting_params_on_second_op(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let op0_before = snapshot_cached_op(world, &project, setup_idx, 0)?;
    let op1_before = snapshot_cached_op(world, &project, setup_idx, 1)?;

    let current_sd = project.setups[setup_idx].operations[1]
        .passes
        .max_stepdown
        .value_mm;
    let new_stepdown = (current_sd * 0.45).clamp(0.4, 1.2);

    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let dirty_ids = world.driver.edit_operation_stepdown(
        &mut project,
        setup_idx,
        &op1_before.op_id,
        new_stepdown,
        model_ref,
    )?;
    world.mark_driver_exercised();

    let mut session = chip_project::ProjectSession::new(project);
    session.reconcile_runtime_statuses(&world.toolpath_cache, world.cad_revision, &HashSet::new());
    let project = session.into_document();

    let op0_hash_after_edit =
        compute_operation_input_hash(&project, setup_idx, 0, world.cad_revision)
            .ok_or_else(|| StepError::Execution("compute op0 hash after edit".to_string()))?;
    let op1_hash_after_edit =
        compute_operation_input_hash(&project, setup_idx, 1, world.cad_revision)
            .ok_or_else(|| StepError::Execution("compute op1 hash after edit".to_string()))?;

    let op0_cache_hit_after_edit = world
        .toolpath_cache
        .get(&op0_before.op_id, op0_hash_after_edit)
        .is_some();
    let op1_cache_hit_after_edit = world
        .toolpath_cache
        .get(&op1_before.op_id, op1_hash_after_edit)
        .is_some();
    let op0_status_after_edit = project.setups[setup_idx].operations[0]
        .runtime_status
        .clone();
    let op1_status_after_edit = project.setups[setup_idx].operations[1]
        .runtime_status
        .clone();

    world.project_state.p45_m3.selective_regen = Some(SelectiveRegenObservation {
        op0_id: op0_before.op_id.clone(),
        op1_id: op1_before.op_id.clone(),
        dirty_ids_after_op1_edit: dirty_ids,
        op0_before,
        op1_before,
        op0_hash_after_edit,
        op1_hash_after_edit,
        op0_cache_hit_after_edit,
        op1_cache_hit_after_edit,
        op0_status_after_edit,
        op1_status_after_edit,
        op0_after_gen2: None,
        op1_after_gen2: None,
        op0_arc_reused_after_gen2: false,
        op1_arc_changed_after_gen2: false,
        op0_hash_after_keepout: None,
        op1_hash_after_keepout: None,
        op0_cache_hit_before_keepout_regen: false,
        op1_cache_hit_before_keepout_regen: false,
        op0_after_keepout: None,
        op1_after_keepout: None,
        op0_status_after_keepout: None,
        op1_status_after_keepout: None,
    });
    world.install_project(project);
    Ok(())
}

fn when_link_keepout_and_regenerate_toolpaths(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let op0_before = snapshot_cached_op(world, &project, setup_idx, 0)?;
    let op1_before = snapshot_cached_op(world, &project, setup_idx, 1)?;

    let setup_id = project.setups[setup_idx].id.clone();
    let keepout_sketch_id = "sk_p45_keepout".to_string();
    let keepout_id = "keepout_p45_clamp".to_string();
    let mut sk = SketchLayer::new(&keepout_sketch_id, "P45 Keepout Sketch", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_keepout_rect".to_string(),
        name: "Clamp Corner".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            x: ParamLength::from_mm(-45.0),
            y: ParamLength::from_mm(-35.0),
            width: ParamLength::from_mm(8.0),
            height: ParamLength::from_mm(8.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
            anchor: RectAnchorMode::FrontLeft,
        },
    });
    sk.rebuild_regions(None);
    let region_id =
        sk.regions.first().map(|r| r.id.clone()).ok_or_else(|| {
            StepError::Execution("keep-out sketch produced zero regions".to_string())
        })?;
    project.sketches.push(sk);

    let mut region = SharedAvoidRegion::new(&keepout_id, "P45 Clamp Keepout");
    region.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: keepout_sketch_id,
        region_id,
    });
    region.radial_clearance = Some(ParamLength::from_mm(1.0));
    project.avoid_regions.push(region);

    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let op_ids = vec![op0_before.op_id.clone(), op1_before.op_id.clone()];

    world
        .driver
        .link_shared_keepout(&mut project, setup_idx, &keepout_id, &op_ids, model_ref)?;
    world.mark_driver_exercised();

    let op0_hash_after_keepout =
        compute_operation_input_hash(&project, setup_idx, 0, world.cad_revision)
            .ok_or_else(|| StepError::Execution("compute op0 hash after keepout".to_string()))?;
    let op1_hash_after_keepout =
        compute_operation_input_hash(&project, setup_idx, 1, world.cad_revision)
            .ok_or_else(|| StepError::Execution("compute op1 hash after keepout".to_string()))?;

    let op0_cache_hit_before_regen = world
        .toolpath_cache
        .get(&op0_before.op_id, op0_hash_after_keepout)
        .is_some();
    let op1_cache_hit_before_regen = world
        .toolpath_cache
        .get(&op1_before.op_id, op1_hash_after_keepout)
        .is_some();

    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let extra_model_files = (!world.model_files.is_empty()).then_some(&world.model_files);
    let outcome = world.driver.generate_project(DriverGenerateRequest {
        project: &mut project,
        cad_doc,
        cad_revision: world.cad_revision,
        cache: &mut world.toolpath_cache,
        model_bytes: model_ref,
        extra_model_files,
        setup_filter: None,
        op_filter: None,
    })?;
    world.mark_driver_exercised();
    if !outcome.is_ok() {
        world.install_project(project);
        return Err(StepError::Execution(format!(
            "regeneration after keepout failed: {:?}",
            outcome.errors
        )));
    }

    let op0_after_keepout = snapshot_cached_op(world, &project, setup_idx, 0)?;
    let op1_after_keepout = snapshot_cached_op(world, &project, setup_idx, 1)?;
    let op0_status_after_keepout = project.setups[setup_idx].operations[0]
        .runtime_status
        .clone();
    let op1_status_after_keepout = project.setups[setup_idx].operations[1]
        .runtime_status
        .clone();

    let h0 = op0_before.hash;
    let h1 = op1_before.hash;
    world.project_state.p45_m3.selective_regen = Some(SelectiveRegenObservation {
        op0_id: op0_before.op_id.clone(),
        op1_id: op1_before.op_id.clone(),
        dirty_ids_after_op1_edit: Vec::new(),
        op0_before: op0_before.clone(),
        op1_before: op1_before.clone(),
        op0_hash_after_edit: h0,
        op1_hash_after_edit: h1,
        op0_cache_hit_after_edit: true,
        op1_cache_hit_after_edit: true,
        op0_status_after_edit: OperationStatus::Clean,
        op1_status_after_edit: OperationStatus::Clean,
        op0_after_gen2: Some(op0_before),
        op1_after_gen2: Some(op1_before),
        op0_arc_reused_after_gen2: true,
        op1_arc_changed_after_gen2: false,
        op0_hash_after_keepout: Some(op0_hash_after_keepout),
        op1_hash_after_keepout: Some(op1_hash_after_keepout),
        op0_cache_hit_before_keepout_regen: op0_cache_hit_before_regen,
        op1_cache_hit_before_keepout_regen: op1_cache_hit_before_regen,
        op0_after_keepout: Some(op0_after_keepout),
        op1_after_keepout: Some(op1_after_keepout),
        op0_status_after_keepout: Some(op0_status_after_keepout),
        op1_status_after_keepout: Some(op1_status_after_keepout),
    });

    world.install_project(project);
    Ok(())
}

/// Verifies editing Op 2 dirtied ONLY Op 2, preserved Op 1's hash/cache hit/toolpath Arc,
/// and regenerated ONLY Op 2 with updated geometry.
pub fn verify_first_op_retains_cached_toolpath(
    obs: &SelectiveRegenObservation,
) -> Result<(), StepError> {
    if obs.dirty_ids_after_op1_edit.contains(&obs.op0_id) {
        return Err(StepError::Assertion(format!(
            "editing '{}' unexpectedly invalidated unaffected op '{}': {:?}",
            obs.op1_id, obs.op0_id, obs.dirty_ids_after_op1_edit
        )));
    }
    if obs.op0_hash_after_edit != obs.op0_before.hash {
        return Err(StepError::Assertion(
            "unaffected first operation input hash changed after editing second operation"
                .to_string(),
        ));
    }
    if !obs.op0_cache_hit_after_edit || obs.op0_status_after_edit != OperationStatus::Clean {
        return Err(StepError::Assertion(format!(
            "expected unaffected op '{}' to remain Clean & cached after op2 edit (hit={}, status={:?})",
            obs.op0_id, obs.op0_cache_hit_after_edit, obs.op0_status_after_edit
        )));
    }
    let op0_gen2 = obs
        .op0_after_gen2
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op0_after_gen2".to_string()))?;
    if !obs.op0_arc_reused_after_gen2
        || op0_gen2.hash != obs.op0_before.hash
        || op0_gen2.segment_count != obs.op0_before.segment_count
    {
        return Err(StepError::Assertion(format!(
            "first op '{}' was not reused from ToolpathCache (arc_reused={}, segs {} vs {})",
            obs.op0_id,
            obs.op0_arc_reused_after_gen2,
            op0_gen2.segment_count,
            obs.op0_before.segment_count
        )));
    }
    Ok(())
}

pub fn verify_second_op_regenerates_new_toolpath(
    obs: &SelectiveRegenObservation,
) -> Result<(), StepError> {
    if !obs.dirty_ids_after_op1_edit.contains(&obs.op1_id) {
        return Err(StepError::Assertion(format!(
            "editing '{}' did not mark it dirty: {:?}",
            obs.op1_id, obs.dirty_ids_after_op1_edit
        )));
    }
    if obs.op1_hash_after_edit == obs.op1_before.hash {
        return Err(StepError::Assertion(
            "edited second operation input hash did not change".to_string(),
        ));
    }
    if obs.op1_cache_hit_after_edit || obs.op1_status_after_edit != OperationStatus::Dirty {
        return Err(StepError::Assertion(format!(
            "expected edited op '{}' to be Dirty & cache miss (hit={}, status={:?})",
            obs.op1_id, obs.op1_cache_hit_after_edit, obs.op1_status_after_edit
        )));
    }
    let op1_gen2 = obs
        .op1_after_gen2
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op1_after_gen2".to_string()))?;
    if !obs.op1_arc_changed_after_gen2
        || op1_gen2.hash != obs.op1_hash_after_edit
        || op1_gen2.segment_count == 0
        || (op1_gen2.segment_count == obs.op1_before.segment_count
            && (op1_gen2.cutting_distance_mm - obs.op1_before.cutting_distance_mm).abs() < 1e-3)
    {
        return Err(StepError::Assertion(format!(
            "second op '{}' did not regenerate with updated cutting params (arc_changed={}, segs {} -> {}, dist {:.2} -> {:.2})",
            obs.op1_id,
            obs.op1_arc_changed_after_gen2,
            obs.op1_before.segment_count,
            op1_gen2.segment_count,
            obs.op1_before.cutting_distance_mm,
            op1_gen2.cutting_distance_mm
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_selective_single_op_cache_reuse(
    obs: &SelectiveRegenObservation,
) -> Result<(), StepError> {
    verify_first_op_retains_cached_toolpath(obs)?;
    verify_second_op_regenerates_new_toolpath(obs)
}

/// Verifies linking a keep-out region invalidated both affected operations' input hashes and
/// regenerated valid Clean toolpaths for both.
pub fn verify_keepout_regenerated_affected_ops(
    obs: &SelectiveRegenObservation,
) -> Result<(), StepError> {
    let op0_gen2 = obs
        .op0_after_gen2
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op0_after_gen2".to_string()))?;
    let op1_gen2 = obs
        .op1_after_gen2
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op1_after_gen2".to_string()))?;
    let h0_ko = obs
        .op0_hash_after_keepout
        .ok_or_else(|| StepError::MissingState("op0_hash_after_keepout".to_string()))?;
    let h1_ko = obs
        .op1_hash_after_keepout
        .ok_or_else(|| StepError::MissingState("op1_hash_after_keepout".to_string()))?;
    if h0_ko == op0_gen2.hash || h1_ko == op1_gen2.hash {
        return Err(StepError::Assertion(
            "linking keep-out region failed to invalidate affected operations' input hashes"
                .to_string(),
        ));
    }
    if obs.op0_cache_hit_before_keepout_regen || obs.op1_cache_hit_before_keepout_regen {
        return Err(StepError::Assertion(
            "keep-out linked operations unexpectedly hit stale cache before regeneration"
                .to_string(),
        ));
    }
    let op0_ko = obs
        .op0_after_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op0_after_keepout".to_string()))?;
    let op1_ko = obs
        .op1_after_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op1_after_keepout".to_string()))?;
    if op0_ko.segment_count == 0
        || op1_ko.segment_count == 0
        || obs.op0_status_after_keepout != Some(OperationStatus::Clean)
        || obs.op1_status_after_keepout != Some(OperationStatus::Clean)
    {
        return Err(StepError::Assertion(format!(
            "keep-out regeneration did not produce Clean non-empty toolpaths (segs=({}, {}), statuses=({:?}, {:?}))",
            op0_ko.segment_count,
            op1_ko.segment_count,
            obs.op0_status_after_keepout,
            obs.op1_status_after_keepout
        )));
    }
    Ok(())
}

fn capture_selective_regen_gen2_if_needed(world: &mut BddWorld) -> Result<(), StepError> {
    let already_captured = world
        .project_state
        .p45_m3
        .selective_regen
        .as_ref()
        .is_some_and(|o| o.op0_after_gen2.is_some() && o.op1_after_gen2.is_some());
    if already_captured {
        return Ok(());
    }
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup_idx = world.active_setup_idx;
    let op0_after_gen2 = snapshot_cached_op(world, project, setup_idx, 0)?;
    let op1_after_gen2 = snapshot_cached_op(world, project, setup_idx, 1)?;
    let obs = world
        .project_state
        .p45_m3
        .selective_regen
        .as_mut()
        .ok_or_else(|| StepError::MissingState("p45_m3.selective_regen".to_string()))?;
    obs.op0_arc_reused_after_gen2 = Arc::ptr_eq(&obs.op0_before.toolpath, &op0_after_gen2.toolpath);
    obs.op1_arc_changed_after_gen2 =
        !Arc::ptr_eq(&obs.op1_before.toolpath, &op1_after_gen2.toolpath);
    obs.op0_after_gen2 = Some(op0_after_gen2);
    obs.op1_after_gen2 = Some(op1_after_gen2);
    Ok(())
}

fn then_first_op_retains_cached_toolpath(world: &mut BddWorld) -> Result<(), StepError> {
    capture_selective_regen_gen2_if_needed(world)?;
    let obs = world
        .project_state
        .p45_m3
        .selective_regen
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p45_m3.selective_regen".to_string()))?;
    verify_first_op_retains_cached_toolpath(obs)
}

fn then_second_op_regenerates_new_toolpath(world: &mut BddWorld) -> Result<(), StepError> {
    capture_selective_regen_gen2_if_needed(world)?;
    let obs = world
        .project_state
        .p45_m3
        .selective_regen
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p45_m3.selective_regen".to_string()))?;
    verify_second_op_regenerates_new_toolpath(obs)
}

fn then_keepout_regenerates_affected_ops_cleanly(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .project_state
        .p45_m3
        .selective_regen
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p45_m3.selective_regen".to_string()))?;
    verify_keepout_regenerated_affected_ops(obs)
}
