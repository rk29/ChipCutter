//! Milestone `p45-m3` honest `chip-project` BDD steps
//! (`behavior/project/background_dispatch_cache_and_validation.feature`):
//! - Scenario 1: Async background `JobDispatcher` multi-op generation with staged progress polling
//! - Scenario 2: Mid-flight background `JobDispatcher` cancellation without corrupting prior state
//! - Scenario 3: Selective single-op `ToolpathCache` reuse & keep-out invalidation/regeneration
//! - Scenario 4: Individual negative project validation rules (`missing-tool-reference`,
//!   `zero-spindle-speed`, `excluded-target-body`, `rotary-op-on-3-axis-machine`)
//! - Scenario 5: Standalone backplot explicit box stock, cylindrical stock, and `ToolLibrary` binding
//! - Scenario 6: Pure-2D sheet project creation + sketch/operation reordering & validation
//! - Scenario 7: Multi-setup batch G-code export (`export_all_setups_to_dir`)
//! - Scenario 8: Standalone backplot machine limit warnings & 4th-axis rotary auto-fit cylinder
//! - Scenario 9: Keep-out promotion/detachment and modular fixture-plate hardware update/removal

use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
};

use chip_cad::CadDocument;
use chip_cam::{
    FixtureKind, FixturePlateClamp, FixturePlatePin, FixturePlatePreset, GeneratedToolpath,
    GeometrySelectionItem, GridCoord, Operation, OperationKind, OperationStatus, Setup,
    SetupPartPlacement, SharedAvoidRegion, StockAxis, StockConfig, ToolpathStats, WorkOffsetSlot,
};
use chip_math::{DVec3, DisplayUnit, ParamLength};
use chip_project::{
    BackplotStockSource, BackplotStockSpec, BackplotToolBinding, BackplotToolSource,
    DiagnosticSeverity, ModelEntry, OperationInputHash, ProjectDocument, ProjectValidationReport,
    QuickFixturePreset, TempExtractGuard, add_fixture_preset_in_setup, add_plate_clamp,
    add_plate_dowel_pin, add_sketch_entity_preset_in_project, compute_operation_input_hash,
    compute_sha256_hex, create_private_temp_extract_dir, duplicate_sketch_entity_in_sketch,
    duplicate_sketch_in_project, move_sketch_entity_to_slot_in_project,
};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{ToolId, ToolLibrary, default_starter_tool_library};

use crate::{
    builders::{geometry::build_parametric_plate_step, tools::flat_endmill},
    driver::{
        BackplotRunObservation, DriverBackgroundCancelOutcome, DriverBackgroundGenOutcome,
        DriverBackplotRequest, DriverBatchExportOutcome, DriverGenerateRequest,
        DriverKeepoutPlateMutationOutcome,
    },
    registry::{StepError, StepRegistry},
    steps::params::ProjectValidationFault,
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

/// Captured selective-regeneration and keep-out invalidation evidence for Scenario 3.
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

/// Invalid project fixture prepared for Scenario 4.
#[derive(Debug, Clone)]
pub struct InvalidValidationCase {
    pub fault: ProjectValidationFault,
    pub project: ProjectDocument,
    pub cad_doc: CadDocument,
    pub model_bytes: (String, Vec<u8>),
    pub report: Option<ProjectValidationReport>,
}

/// Captured explicit stock & tool-library standalone backplot runs for Scenario 5.
#[derive(Debug, Clone)]
pub struct BackplotBindingObservation {
    pub expected_box_size_mm: [f64; 3],
    pub expected_box_top_z_mm: f64,
    pub expected_cyl_dia_mm: f64,
    pub expected_cyl_len_mm: f64,
    pub expected_tool_dia_mm: f64,
    pub box_obs: BackplotRunObservation,
    pub cyl_obs: BackplotRunObservation,
}

/// Captured pure-2D sketch & operation reordering expectations for Scenario 6.
#[derive(Debug, Clone)]
pub struct Pure2DReorderObservation {
    pub sheet_thickness_mm: f64,
    pub expected_sketch_ids: Vec<String>,
    pub expected_op_ids: Vec<String>,
}

/// Captured multi-setup batch export evidence for Scenario 7.
#[derive(Debug, Clone)]
pub struct BatchExportObservation {
    pub expected_setup_count: usize,
    pub outcome: DriverBatchExportOutcome,
    pub file_contents: Vec<(String, String)>,
}

/// Captured machine-limit warnings and 4th-axis rotary auto-fit evidence for Scenario 8.
#[derive(Debug, Clone)]
pub struct BackplotMachineLimitsObservation {
    pub over_limit_gcode: String,
    pub over_limit_x_mm: f64,
    pub rotary_gcode: String,
    pub over_limit_obs: Option<BackplotRunObservation>,
    pub rotary_obs: Option<BackplotRunObservation>,
}

/// Captured keep-out promotion/detachment and fixture-plate hardware mutation evidence for Scenario 9.
#[derive(Debug, Clone)]
pub struct KeepoutPlateMutationObservation {
    pub fixture_idx: usize,
    pub updated_pin_protrusion_mm: f64,
    pub updated_clamp_yaw_deg: f64,
    pub removed_hardware_id: String,
    pub outcome: Option<DriverKeepoutPlateMutationOutcome>,
}

/// Scenario state for `behavior/project/background_dispatch_cache_and_validation.feature`.
#[derive(Debug, Default)]
pub struct ProjectDispatchCacheP45State {
    pub bg_gen_outcome: Option<DriverBackgroundGenOutcome>,
    pub bg_cancel_outcome: Option<DriverBackgroundCancelOutcome>,
    pub bg_cancel_prior_op0_tp: Option<Arc<GeneratedToolpath>>,
    pub selective_regen: Option<SelectiveRegenObservation>,
    pub validation_cases: BTreeMap<ProjectValidationFault, InvalidValidationCase>,
    pub backplot_binding: Option<BackplotBindingObservation>,
    pub pure_2d_reorder: Option<Pure2DReorderObservation>,
    pub batch_export: Option<BatchExportObservation>,
    pub backplot_machine_limits: Option<BackplotMachineLimitsObservation>,
    pub keepout_plate_mutation: Option<KeepoutPlateMutationObservation>,
}

/// Registers all `p45-m3` project dispatch, cache, validation, backplot binding, and pure-2D steps.
pub fn register(reg: &mut StepRegistry) {
    // Scenario 1: Async background multi-op generation
    reg.when(
        "I start background toolpath generation for the setup",
        when_start_background_toolpath_generation,
    );
    reg.then(
        "background toolpath generation reports staged progress and completes with valid toolpaths for every operation",
        then_background_generation_reports_progress_and_completes,
    );

    // Scenario 2: Async background cancellation
    reg.when(
        "I start and cancel background toolpath generation for the setup",
        when_start_and_cancel_background_generation,
    );
    reg.then(
        "background toolpath generation stops cleanly without leaving partial or corrupt toolpath results",
        then_background_cancel_stops_cleanly,
    );

    // Scenario 3: Selective single-op cache reuse & keep-out regeneration
    reg.when(
        "I edit cutting parameters on the second operation only",
        when_edit_cutting_params_on_second_op,
    );
    reg.when(
        "I add a keep-out region affecting the setup and regenerate toolpaths",
        when_add_keepout_and_regenerate_toolpaths,
    );
    reg.then(
        "editing the second operation reuses the first operation's generated toolpath while regenerating only the second operation",
        then_second_op_edit_reuses_first_op_toolpath,
    );
    reg.then(
        "adding a keep-out region regenerates the affected setup operations cleanly",
        then_keepout_regenerates_affected_ops_cleanly,
    );

    // Scenario 4: Individual project validation faults
    reg.given(
        "projects with invalid configurations covering missing-tool-reference, zero-spindle-speed, excluded-target-body, and rotary-op-on-3-axis-machine",
        given_invalid_project_validation_cases,
    );
    reg.when(
        "I validate each invalid project configuration",
        when_validate_each_invalid_project,
    );
    reg.then_param(
        "project validation reports a clear {fault:ProjectValidationFault} error",
        then_validation_reports_fault_error,
    );

    // Scenario 5: Explicit box/cylindrical stock & tool library binding in standalone backplot
    reg.when(
        "I bind explicit box stock, cylindrical stock, and a project tool library to the standalone backplot session",
        when_bind_explicit_stock_and_tool_library_to_backplot,
    );
    reg.then(
        "standalone backplot resolves the bound stock dimensions and assigned cutting tools accurately",
        then_backplot_resolves_bound_stock_and_tools,
    );

    // Scenario 6: Pure-2D sheet project creation + sketch/op reordering
    reg.given(
        "a new pure-2D sheet project with generated board dimensions",
        given_new_pure_2d_sheet_project,
    );
    reg.when(
        "I add multiple sketches and operations and reorder them in the project",
        when_add_and_reorder_sketches_and_ops,
    );
    reg.then(
        "the reordered sketches and operations appear in the updated sequence",
        then_reordered_sketches_and_ops_match_sequence,
    );

    // Scenario 7: Multi-setup batch G-code export
    reg.given(
        "a multi-setup project with generated part dimensions ready for batch export",
        given_multi_setup_project_for_batch_export,
    );
    reg.when(
        "I export G-code for every setup in the project to an output directory",
        when_export_all_setups_gcode,
    );
    reg.then(
        "every setup exports a valid non-empty G-code program file cleanly",
        then_every_setup_exports_valid_gcode,
    );

    // Scenario 8: Backplot machine limits & rotary auto-fit cylinder
    reg.given(
        "external G-code programs exceeding machine travel, spindle, and feedrate limits and a 4th-axis rotary program",
        given_over_limit_and_rotary_gcode_programs,
    );
    reg.when(
        "I verify the external G-code programs against a configured machine profile in standalone backplot mode",
        when_verify_programs_against_machine_in_backplot,
    );
    reg.then(
        "standalone backplot reports machine travel, spindle speed, and feedrate limit warnings and auto-fits cylindrical rotary stock",
        then_backplot_reports_machine_warnings_and_rotary_stock,
    );

    // Scenario 9: Keep-out promotion/detachment & fixture-plate hardware mutations
    reg.given(
        "a 3-axis project with a local operation keep-out and a populated modular fixture plate",
        given_project_with_local_keepout_and_fixture_plate,
    );
    reg.when(
        "I promote the local keep-out to a shared region, detach it back to local, and update and remove fixture-plate hardware",
        when_mutate_keepout_and_fixture_plate_hardware,
    );
    reg.then(
        "the keep-out promotion, detachment, and fixture-plate hardware edits update the project cleanly",
        then_keepout_and_fixture_plate_edits_clean,
    );
}

// ── Scenario 1: Async background multi-operation generation ──────────────────────────────────────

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
    world.project = Some(project);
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
        if tp.segments_wcs.is_empty() {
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

// ── Scenario 2: Mid-flight background cancellation ─────────────────────────────────────────────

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

    // Tune 3D passes slightly finer so the background job has realistic compute duration while
    // keeping test execution fast (`< 2 s`) even if the worker completes before cancellation lands.
    if let Some(setup) = project.setups.get_mut(setup_idx) {
        for op in &mut setup.operations {
            op.passes.multiple_depths = true;
            op.passes.max_stepdown = ParamLength::from_mm(0.8);
        }
    }

    // Seed a valid baseline cached toolpath for an earlier hash of Op 0 so we also verify
    // cancellation never corrupts or overwrites unrelated valid cached entries.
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
    world.project = Some(project);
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
            && tp.segments_wcs.is_empty()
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

// ── Scenario 3: Selective single-op cache reuse & keep-out regeneration ────────────────────────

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
        segment_count: tp.segments_wcs.len(),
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

    // Reduce the 2nd op's axial stepdown substantially so it genuinely regenerates with more passes.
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

    // Reconcile runtime statuses against ToolpathCache to verify exact cache hit vs miss.
    world.toolpath_cache.reconcile_project_statuses(
        &mut project,
        world.cad_revision,
        &HashSet::new(),
    );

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
    world.project = Some(project);
    Ok(())
}

fn when_add_keepout_and_regenerate_toolpaths(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    // First capture the post-second-generate snapshots before mutating keep-out regions!
    let op0_after_gen2 = snapshot_cached_op(world, &project, setup_idx, 0)?;
    let op1_after_gen2 = snapshot_cached_op(world, &project, setup_idx, 1)?;

    {
        let obs = world
            .project_state
            .p45_m3
            .selective_regen
            .as_mut()
            .ok_or_else(|| StepError::MissingState("p45_m3.selective_regen".to_string()))?;
        obs.op0_arc_reused_after_gen2 =
            Arc::ptr_eq(&obs.op0_before.toolpath, &op0_after_gen2.toolpath);
        obs.op1_arc_changed_after_gen2 =
            !Arc::ptr_eq(&obs.op1_before.toolpath, &op1_after_gen2.toolpath);
        obs.op0_after_gen2 = Some(op0_after_gen2.clone());
        obs.op1_after_gen2 = Some(op1_after_gen2.clone());
    }

    // Create a small corner keep-out sketch & SharedAvoidRegion affecting both setup operations
    // without blocking the entire pocket so both operations regenerate valid non-empty toolpaths.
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
    let op_ids = vec![op0_after_gen2.op_id.clone(), op1_after_gen2.op_id.clone()];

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
        .get(&op0_after_gen2.op_id, op0_hash_after_keepout)
        .is_some();
    let op1_cache_hit_before_regen = world
        .toolpath_cache
        .get(&op1_after_gen2.op_id, op1_hash_after_keepout)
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
        world.project = Some(project);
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

    if let Some(obs) = world.project_state.p45_m3.selective_regen.as_mut() {
        obs.op0_hash_after_keepout = Some(op0_hash_after_keepout);
        obs.op1_hash_after_keepout = Some(op1_hash_after_keepout);
        obs.op0_cache_hit_before_keepout_regen = op0_cache_hit_before_regen;
        obs.op1_cache_hit_before_keepout_regen = op1_cache_hit_before_regen;
        obs.op0_after_keepout = Some(op0_after_keepout);
        obs.op1_after_keepout = Some(op1_after_keepout);
        obs.op0_status_after_keepout = Some(op0_status_after_keepout);
        obs.op1_status_after_keepout = Some(op1_status_after_keepout);
    }

    world.project = Some(project);
    Ok(())
}

/// Verifies editing Op 2 dirtied ONLY Op 2, preserved Op 1's hash/cache hit/toolpath Arc,
/// and regenerated ONLY Op 2 with updated geometry.
pub fn verify_selective_single_op_cache_reuse(
    obs: &SelectiveRegenObservation,
) -> Result<(), StepError> {
    if !obs.dirty_ids_after_op1_edit.contains(&obs.op1_id) {
        return Err(StepError::Assertion(format!(
            "editing '{}' did not mark it dirty: {:?}",
            obs.op1_id, obs.dirty_ids_after_op1_edit
        )));
    }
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
    if obs.op1_hash_after_edit == obs.op1_before.hash {
        return Err(StepError::Assertion(
            "edited second operation input hash did not change".to_string(),
        ));
    }
    if !obs.op0_cache_hit_after_edit || obs.op0_status_after_edit != OperationStatus::Clean {
        return Err(StepError::Assertion(format!(
            "expected unaffected op '{}' to remain Clean & cached after op2 edit (hit={}, status={:?})",
            obs.op0_id, obs.op0_cache_hit_after_edit, obs.op0_status_after_edit
        )));
    }
    if obs.op1_cache_hit_after_edit || obs.op1_status_after_edit != OperationStatus::Dirty {
        return Err(StepError::Assertion(format!(
            "expected edited op '{}' to be Dirty & cache miss (hit={}, status={:?})",
            obs.op1_id, obs.op1_cache_hit_after_edit, obs.op1_status_after_edit
        )));
    }
    let op0_gen2 = obs
        .op0_after_gen2
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op0_after_gen2".to_string()))?;
    let op1_gen2 = obs
        .op1_after_gen2
        .as_ref()
        .ok_or_else(|| StepError::MissingState("op1_after_gen2".to_string()))?;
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

fn then_second_op_edit_reuses_first_op_toolpath(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .project_state
        .p45_m3
        .selective_regen
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p45_m3.selective_regen".to_string()))?;
    verify_selective_single_op_cache_reuse(obs)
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

// ── Scenario 4: Individual negative project validation rules ───────────────────────────────────

type BaseValidationFixture = (ProjectDocument, CadDocument, (String, Vec<u8>));

fn build_base_valid_plate_project(
    world: &mut BddWorld,
    label: &str,
) -> Result<BaseValidationFixture, StepError> {
    let lx = world
        .rng
        .f64_step(&format!("val_{label}_lx"), 60.0, 90.0, 5.0);
    let ly = world
        .rng
        .f64_step(&format!("val_{label}_ly"), 40.0, 60.0, 5.0);
    let lz = world
        .rng
        .f64_step(&format!("val_{label}_lz"), 12.0, 20.0, 2.0);
    let file_name = format!("bdd_val_{label}.step");
    let step_text = build_parametric_plate_step(&file_name, [lx, ly, lz], 0.0, &[], &[], false)?;
    let bytes = step_text.into_bytes();
    let doc = crate::steps::common::load_step_doc(&file_name, &bytes)?;
    let sha = compute_sha256_hex(&bytes);

    let mut project = ProjectDocument::new(format!("Validation Case {label}"));
    project.machine_id = Some("generic".to_string());
    project
        .models
        .push(ModelEntry::new("model_1", &file_name, &sha));
    let tool = flat_endmill("em_6", 1, 6.0).build();
    project.ensure_tool_embedded(&tool);
    let mut op = Operation::new("op_1", "Facing", OperationKind::Facing);
    op.tool_id = Some(tool.id.clone());
    project.setups[0].operations.push(op);
    Ok((project, doc, (file_name, bytes)))
}

fn given_invalid_project_validation_cases(world: &mut BddWorld) -> Result<(), StepError> {
    world.project_state.p45_m3.validation_cases.clear();

    // 1. Missing tool reference
    {
        let (mut proj, doc, bytes) = build_base_valid_plate_project(world, "missing_tool")?;
        proj.setups[0].operations[0].tool_id = Some(ToolId("nonexistent_tool_99".to_string()));
        world.project_state.p45_m3.validation_cases.insert(
            ProjectValidationFault::MissingToolReference,
            InvalidValidationCase {
                fault: ProjectValidationFault::MissingToolReference,
                project: proj,
                cad_doc: doc,
                model_bytes: bytes,
                report: None,
            },
        );
    }

    // 2. Zero spindle speed
    {
        let (mut proj, doc, bytes) = build_base_valid_plate_project(world, "zero_rpm")?;
        proj.setups[0].operations[0].feed_overrides.spindle_rpm = Some(0.0);
        world.project_state.p45_m3.validation_cases.insert(
            ProjectValidationFault::ZeroSpindleSpeed,
            InvalidValidationCase {
                fault: ProjectValidationFault::ZeroSpindleSpeed,
                project: proj,
                cad_doc: doc,
                model_bytes: bytes,
                report: None,
            },
        );
    }

    // 3. Excluded target body (all part_placements excluded)
    {
        let (mut proj, doc, bytes) = build_base_valid_plate_project(world, "excluded_body")?;
        let mut placement = SetupPartPlacement::new("model_1");
        placement.included = false;
        proj.setups[0].part_placements = vec![placement];
        world.project_state.p45_m3.validation_cases.insert(
            ProjectValidationFault::ExcludedTargetBody,
            InvalidValidationCase {
                fault: ProjectValidationFault::ExcludedTargetBody,
                project: proj,
                cad_doc: doc,
                model_bytes: bytes,
                report: None,
            },
        );
    }

    // 4. Rotary operation on a 3-axis machine / 3-axis setup
    {
        let (mut proj, doc, bytes) = build_base_valid_plate_project(world, "rotary_3axis")?;
        proj.machine_id = Some("generic".to_string());
        let mut rot_op =
            Operation::new("op_rot", "4-Axis Rotary Sim", OperationKind::Rotary4AxisSim);
        rot_op.tool_id = Some(ToolId("em_6".to_string()));
        proj.setups[0].operations = vec![rot_op];
        world.project_state.p45_m3.validation_cases.insert(
            ProjectValidationFault::RotaryOpOn3AxisMachine,
            InvalidValidationCase {
                fault: ProjectValidationFault::RotaryOpOn3AxisMachine,
                project: proj,
                cad_doc: doc,
                model_bytes: bytes,
                report: None,
            },
        );
    }

    Ok(())
}

fn when_validate_each_invalid_project(world: &mut BddWorld) -> Result<(), StepError> {
    let keys: Vec<ProjectValidationFault> = world
        .project_state
        .p45_m3
        .validation_cases
        .keys()
        .copied()
        .collect();
    if keys.is_empty() {
        return Err(StepError::MissingState(
            "p45_m3.validation_cases".to_string(),
        ));
    }
    for key in keys {
        let (project, cad_doc, (fname, bytes)) = {
            let c = world
                .project_state
                .p45_m3
                .validation_cases
                .get(&key)
                .ok_or_else(|| StepError::MissingState(format!("validation case {key:?}")))?;
            (c.project.clone(), c.cad_doc.clone(), c.model_bytes.clone())
        };
        let report = world.driver.validate_project(
            &project,
            None,
            Some(&cad_doc),
            Some((fname.as_str(), bytes.as_slice())),
            None,
        )?;
        world.mark_driver_exercised();
        if let Some(c) = world.project_state.p45_m3.validation_cases.get_mut(&key) {
            c.report = Some(report);
        }
    }
    Ok(())
}

/// Verifies `report` contains at least one hard `Error` diagnostic specifically matching `fault`.
pub fn verify_validation_fault_reported(
    report: &ProjectValidationReport,
    fault: ProjectValidationFault,
) -> Result<(), StepError> {
    let errors: Vec<&str> = report
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Error)
        .map(|d| d.message.as_str())
        .collect();
    if errors.is_empty() {
        return Err(StepError::Assertion(format!(
            "expected validation Error for {fault:?}, but report passed with 0 errors (diagnostics: {:?})",
            report.diagnostics
        )));
    }
    let matched = match fault {
        ProjectValidationFault::MissingToolReference => errors.iter().any(|m| {
            let l = m.to_ascii_lowercase();
            l.contains("tool_id") && l.contains("not present")
        }),
        ProjectValidationFault::ZeroSpindleSpeed => errors.iter().any(|m| {
            let l = m.to_ascii_lowercase();
            l.contains("spindle") && (l.contains("rpm") || l.contains("greater than 0"))
        }),
        ProjectValidationFault::ExcludedTargetBody => errors.iter().any(|m| {
            let l = m.to_ascii_lowercase();
            l.contains("excluded") && (l.contains("target") || l.contains("part_placements"))
        }),
        ProjectValidationFault::RotaryOpOn3AxisMachine => errors.iter().any(|m| {
            let l = m.to_ascii_lowercase();
            l.contains("rotary") && (l.contains("enabled") || l.contains("3-axis"))
        }),
    };
    if !matched {
        return Err(StepError::Assertion(format!(
            "validation errors did not match expected fault {fault:?}: {errors:?}"
        )));
    }
    Ok(())
}

fn then_validation_reports_fault_error(
    world: &mut BddWorld,
    fault: ProjectValidationFault,
) -> Result<(), StepError> {
    let case = world
        .project_state
        .p45_m3
        .validation_cases
        .get(&fault)
        .ok_or_else(|| StepError::MissingState(format!("validation case {fault:?}")))?;
    let report = case
        .report
        .as_ref()
        .ok_or_else(|| StepError::MissingState(format!("validation report {fault:?}")))?;
    verify_validation_fault_reported(report, fault)
}

// ── Scenario 5: Standalone backplot explicit box/cylinder stock & tool library ─────────────────

fn when_bind_explicit_stock_and_tool_library_to_backplot(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    if !world.simulation.backplot.opened {
        return Err(StepError::MissingState(
            "standalone backplot session must be opened first".to_string(),
        ));
    }
    let raw_gcode = world
        .simulation
        .backplot
        .pending_programs
        .first()
        .map(|p| p.gcode_text.clone())
        .ok_or_else(|| StepError::MissingState("pending backplot program".to_string()))?;

    // Strip any `(T1 D=...)` header comment so `T1` genuinely resolves from the bound ToolLibrary
    // (precedence: ExplicitOverride > HeaderComment > ToolLibrary > FallbackDefault).
    let unhinted_gcode: String = raw_gcode
        .lines()
        .filter(|line| !line.trim_start().starts_with("(T1 "))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";

    let box_x = world.rng.f64_step("bp_bind_box_x", 64.0, 96.0, 4.0);
    let box_y = world.rng.f64_step("bp_bind_box_y", 44.0, 68.0, 4.0);
    let box_z = world.rng.f64_step("bp_bind_box_z", 14.0, 22.0, 2.0);
    let box_top_z = 0.0;

    let cyl_dia = world.rng.f64_step("bp_bind_cyl_dia", 32.0, 52.0, 4.0);
    let cyl_len = world.rng.f64_step("bp_bind_cyl_len", 60.0, 96.0, 4.0);
    let lib_tool_dia = world.rng.f64_step("bp_bind_tool_dia", 7.0, 10.0, 1.0);

    let tool_lib = ToolLibrary {
        schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
        name: "BDD Bound Backplot Library".to_string(),
        tools: vec![
            flat_endmill("bp_lib_t1", 1, lib_tool_dia)
                .flute_length(24.0)
                .stickout(32.0)
                .build(),
        ],
    };

    let empty_overrides = BTreeMap::new();
    let box_spec = BackplotStockSpec::BoxCentered {
        size_mm: DVec3::new(box_x, box_y, box_z),
        z_top_mm: box_top_z,
    };
    let box_obs = world
        .driver
        .run_standalone_backplot(&DriverBackplotRequest {
            label: "explicit_box_and_lib",
            gcode_text: &unhinted_gcode,
            tool_overrides: &empty_overrides,
            cli_tool_specs: &[],
            tool_library: Some(&tool_lib),
            machine_id: None,
            stock: box_spec,
            target_stl_bytes: None,
            engine: chip_sim::SimEngineKind::TriDexel,
            backend_choice: chip_sim::SimComputeBackendChoice::Cpu,
            resolution: chip_sim::SimResolution::Standard,
        })?;
    world.mark_driver_exercised();

    let cyl_spec = BackplotStockSpec::Cylinder {
        axis: StockAxis::X,
        diameter_mm: cyl_dia,
        length_mm: cyl_len,
        center_wcs: DVec3::new(0.0, 0.0, -0.5 * cyl_dia),
    };
    let cyl_obs = world
        .driver
        .run_standalone_backplot(&DriverBackplotRequest {
            label: "explicit_cyl_and_lib",
            gcode_text: &unhinted_gcode,
            tool_overrides: &empty_overrides,
            cli_tool_specs: &[],
            tool_library: Some(&tool_lib),
            machine_id: None,
            stock: cyl_spec,
            target_stl_bytes: None,
            engine: chip_sim::SimEngineKind::TriDexel,
            backend_choice: chip_sim::SimComputeBackendChoice::Cpu,
            resolution: chip_sim::SimResolution::Standard,
        })?;
    world.mark_driver_exercised();

    world.project_state.p45_m3.backplot_binding = Some(BackplotBindingObservation {
        expected_box_size_mm: [box_x, box_y, box_z],
        expected_box_top_z_mm: box_top_z,
        expected_cyl_dia_mm: cyl_dia,
        expected_cyl_len_mm: cyl_len,
        expected_tool_dia_mm: lib_tool_dia,
        box_obs,
        cyl_obs,
    });
    Ok(())
}

/// Verifies both explicit box and cylindrical backplot bindings resolved with `ExplicitSpec`
/// exact dimensions and bound `T1` resolved from `ToolLibrary` with exact cutting diameter.
pub fn verify_backplot_explicit_stock_and_tool_library(
    obs: &BackplotBindingObservation,
) -> Result<(), StepError> {
    if obs.box_obs.stock_source != BackplotStockSource::ExplicitSpec {
        return Err(StepError::Assertion(format!(
            "expected box stock_source == ExplicitSpec, got {:?}",
            obs.box_obs.stock_source
        )));
    }
    let [bx, by, bz] = obs.box_obs.stock_size_mm;
    let [ex, ey, ez] = obs.expected_box_size_mm;
    if (bx - ex).abs() > 0.05 || (by - ey).abs() > 0.05 || (bz - ez).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "box backplot stock size ({bx:.2}, {by:.2}, {bz:.2}) mismatches expected ({ex:.2}, {ey:.2}, {ez:.2}) (top_z={:.2})",
            obs.expected_box_top_z_mm
        )));
    }
    if obs.cyl_obs.stock_source != BackplotStockSource::ExplicitSpec {
        return Err(StepError::Assertion(format!(
            "expected cylindrical stock_source == ExplicitSpec, got {:?}",
            obs.cyl_obs.stock_source
        )));
    }
    let [cx, cy, cz] = obs.cyl_obs.stock_size_mm;
    if (cx - obs.expected_cyl_len_mm).abs() > 0.1
        || (cy - obs.expected_cyl_dia_mm).abs() > 0.1
        || (cz - obs.expected_cyl_dia_mm).abs() > 0.1
    {
        return Err(StepError::Assertion(format!(
            "cylindrical backplot stock bounds ({cx:.2}, {cy:.2}, {cz:.2}) mismatch expected X-axis (len={:.2}, dia={:.2})",
            obs.expected_cyl_len_mm, obs.expected_cyl_dia_mm
        )));
    }

    for (label, run) in [("box", &obs.box_obs), ("cylinder", &obs.cyl_obs)] {
        let &(src, dia) = run.resolved_tools.get(&1).ok_or_else(|| {
            StepError::Assertion(format!(
                "backplot ({label}) did not resolve T1 in resolved_tools: {:?}",
                run.resolved_tools
            ))
        })?;
        if src != BackplotToolSource::ToolLibrary {
            return Err(StepError::Assertion(format!(
                "backplot ({label}) expected T1 source ToolLibrary, got {src:?}"
            )));
        }
        if (dia - obs.expected_tool_dia_mm).abs() > 1e-3 {
            return Err(StepError::Assertion(format!(
                "backplot ({label}) resolved T1 diameter {dia:.3} mm != bound library {:.3} mm",
                obs.expected_tool_dia_mm
            )));
        }
    }
    Ok(())
}

fn then_backplot_resolves_bound_stock_and_tools(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .project_state
        .p45_m3
        .backplot_binding
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p45_m3.backplot_binding".to_string()))?;
    verify_backplot_explicit_stock_and_tool_library(obs)
}

// ── Scenario 6: Pure-2D sheet project creation + sketch/op reordering ──────────────────────────

fn given_new_pure_2d_sheet_project(world: &mut BddWorld) -> Result<(), StepError> {
    let thickness = world.rng.f64_step("pure2d_sheet_z_mm", 6.0, 18.0, 2.0);
    let starter = default_starter_tool_library();
    let project = ProjectDocument::new_pure_2d_sheet(
        "Pure-2D Sheet Reorder Project",
        thickness,
        DisplayUnit::Millimeter,
        &starter.tools,
    );

    if !project.models.is_empty() {
        return Err(StepError::Execution(
            "new_pure_2d_sheet unexpectedly added 3D models".to_string(),
        ));
    }
    if !matches!(project.setups[0].stock, StockConfig::RelativeBox { .. }) {
        return Err(StepError::Execution(
            "new_pure_2d_sheet did not initialize RelativeBox stock".to_string(),
        ));
    }

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.active_setup_idx = 0;
    world.project_state.p45_m3.pure_2d_reorder = Some(Pure2DReorderObservation {
        sheet_thickness_mm: thickness,
        expected_sketch_ids: Vec::new(),
        expected_op_ids: Vec::new(),
    });
    Ok(())
}

fn when_add_and_reorder_sketches_and_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup_idx = world.active_setup_idx;
    let setup_id = project.setups[setup_idx].id.clone();

    let board_w = world.rng.f64_step("pure2d_board_w_mm", 120.0, 180.0, 10.0);
    let board_h = world.rng.f64_step("pure2d_board_h_mm", 80.0, 120.0, 10.0);

    let tool_id = project
        .tools
        .iter()
        .find(|t| matches!(t.geometry, chip_tools::CutterGeometry::FlatEndmill { .. }))
        .map(|t| t.id.clone())
        .ok_or_else(|| StepError::Execution("starter library missing flat endmill".to_string()))?;

    // Author 3 distinct sketches and 3 distinct 2D operations bound to their regions.
    let sketch_specs = [
        ("sk_alpha", "Alpha Outline", 10.0, 10.0, board_w, board_h),
        ("sk_beta", "Beta Pocket", 25.0, 25.0, 30.0, 22.0),
        ("sk_gamma", "Gamma Slot", 68.0, 25.0, 28.0, 18.0),
    ];
    let mut region_refs = Vec::new();
    for (sid, sname, ax, ay, w, h) in sketch_specs {
        let mut sk = SketchLayer::new(sid, sname, &setup_id);
        sk.entities.push(SketchEntityEntry {
            id: format!("rect_{sid}"),
            name: format!("Rect {sname}"),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Rectangle {
                x: ParamLength::from_mm(ax),
                y: ParamLength::from_mm(ay),
                width: ParamLength::from_mm(w),
                height: ParamLength::from_mm(h),
                corner_radius: ParamLength::from_mm(0.0),
                rotation_deg: 0.0,
                anchor: RectAnchorMode::FrontLeft,
            },
        });
        sk.rebuild_regions(None);
        let rid = sk
            .regions
            .first()
            .map(|r| r.id.clone())
            .ok_or_else(|| StepError::Execution(format!("sketch '{sid}' had zero regions")))?;
        project.sketches.push(sk);
        region_refs.push((sid.to_string(), rid));
    }

    let op_specs = [
        ("op_alpha", "Alpha Contour", OperationKind::Contour2D, 0),
        ("op_beta", "Beta Pocket", OperationKind::Pocket2D, 1),
        ("op_gamma", "Gamma Pocket", OperationKind::Pocket2D, 2),
    ];
    for (oid, oname, kind, ridx) in op_specs {
        let mut op = Operation::new(oid, oname, kind);
        op.tool_id = Some(tool_id.clone());
        let (sid, rid) = &region_refs[ridx];
        op.selections.push(GeometrySelectionItem::SketchRegion {
            sketch_id: sid.clone(),
            region_id: rid.clone(),
        });
        project.setups[setup_idx].operations.push(op);
    }

    // Exercise sketch preset entity insertion, entity duplication, entity reordering, and sketch
    // duplication before reordering sketches and operations across the active driver.
    if add_sketch_entity_preset_in_project(&mut project, 0, 1, None).is_none() {
        return Err(StepError::Execution(
            "add_sketch_entity_preset_in_project returned None".to_string(),
        ));
    }
    if duplicate_sketch_entity_in_sketch(&mut project, 0, 1).is_none() {
        return Err(StepError::Execution(
            "duplicate_sketch_entity_in_sketch returned None".to_string(),
        ));
    }
    if move_sketch_entity_to_slot_in_project(&mut project, 0, 2, 1).is_none() {
        return Err(StepError::Execution(
            "move_sketch_entity_to_slot_in_project returned None".to_string(),
        ));
    }
    let dup_idx = duplicate_sketch_in_project(&mut project, 2).ok_or_else(|| {
        StepError::Execution("duplicate_sketch_in_project returned None".to_string())
    })?;
    let dup_sketch_id = project.sketches[dup_idx].id.clone();

    // Reorder sketch 2 -> index 0 ([gamma, alpha, beta, dup]) and op 0 -> index 2 ([beta, gamma, alpha]).
    world
        .driver
        .reorder_project_sketches_and_ops(&mut project, setup_idx, 2, 0, 0, 2)?;
    world.mark_driver_exercised();

    if let Some(obs) = world.project_state.p45_m3.pure_2d_reorder.as_mut() {
        obs.expected_sketch_ids = vec![
            "sk_gamma".to_string(),
            "sk_alpha".to_string(),
            "sk_beta".to_string(),
            dup_sketch_id,
        ];
        obs.expected_op_ids = vec![
            "op_beta".to_string(),
            "op_gamma".to_string(),
            "op_alpha".to_string(),
        ];
    }

    world.project = Some(project);
    Ok(())
}

/// Verifies pure-2D sheet project has zero 3D models, preserves generated sheet thickness,
/// and reflects the exact reordered sketch and operation sequences.
pub fn verify_pure_2d_reordered_sequence(
    project: &ProjectDocument,
    setup_idx: usize,
    obs: &Pure2DReorderObservation,
) -> Result<(), StepError> {
    if !project.models.is_empty() {
        return Err(StepError::Assertion(format!(
            "expected pure-2D project to have 0 models, got {}",
            project.models.len()
        )));
    }
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
    match &setup.stock {
        StockConfig::RelativeBox {
            sheet_thickness_z, ..
        } => {
            if (sheet_thickness_z.value_mm - obs.sheet_thickness_mm).abs() > 1e-3 {
                return Err(StepError::Assertion(format!(
                    "pure-2D sheet thickness {:.3} mm != expected {:.3} mm",
                    sheet_thickness_z.value_mm, obs.sheet_thickness_mm
                )));
            }
        }
        other => {
            return Err(StepError::Assertion(format!(
                "expected RelativeBox stock for pure-2D sheet, got {other:?}"
            )));
        }
    }
    let actual_sketches: Vec<String> = project.sketches.iter().map(|s| s.id.clone()).collect();
    if actual_sketches != obs.expected_sketch_ids {
        return Err(StepError::Assertion(format!(
            "reordered sketch IDs {actual_sketches:?} != expected {:?}",
            obs.expected_sketch_ids
        )));
    }
    let actual_ops: Vec<String> = setup.operations.iter().map(|o| o.id.clone()).collect();
    if actual_ops != obs.expected_op_ids {
        return Err(StepError::Assertion(format!(
            "reordered operation IDs {actual_ops:?} != expected {:?}",
            obs.expected_op_ids
        )));
    }
    Ok(())
}

fn then_reordered_sketches_and_ops_match_sequence(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let obs = world
        .project_state
        .p45_m3
        .pure_2d_reorder
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p45_m3.pure_2d_reorder".to_string()))?;
    verify_pure_2d_reordered_sequence(project, world.active_setup_idx, obs)
}

// ── Scenario 7: Multi-setup batch G-code export ────────────────────────────────────────────────

fn given_multi_setup_project_for_batch_export(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("p45_batch_lx_mm", 64.0, 96.0, 4.0);
    let ly = world.rng.f64_step("p45_batch_ly_mm", 44.0, 68.0, 4.0);
    let lz = world.rng.f64_step("p45_batch_lz_mm", 12.0, 18.0, 2.0);

    let file_name = "p45_batch_plate.step";
    let step = build_parametric_plate_step(file_name, [lx, ly, lz], 0.0, &[], &[], false)?;
    let bytes = step.into_bytes();
    let doc = crate::steps::common::load_step_doc(file_name, &bytes)?;
    let sha = compute_sha256_hex(&bytes);

    let mut project = ProjectDocument::new("Batch Export Multi-Setup Project");
    project.machine_id = Some("generic".to_string());
    project
        .models
        .push(ModelEntry::new("model_1", file_name, &sha));
    let tool = flat_endmill("em_6_batch", 1, 6.0).build();
    project.ensure_tool_embedded(&tool);

    let mut op1 = Operation::new("op_top_face", "Top Face", OperationKind::Facing);
    op1.tool_id = Some(tool.id.clone());
    project.setups[0].name = "Setup 1 Top".to_string();
    project.setups[0].operations = vec![op1];

    let mut setup2 = Setup::new("setup_2", "Setup 2 Bottom", WorkOffsetSlot::G55);
    let mut op2 = Operation::new("op_bot_face", "Bottom Face", OperationKind::Facing);
    op2.tool_id = Some(tool.id.clone());
    setup2.operations.push(op2);
    project.setups.push(setup2);

    world.cad_doc = Some(doc);
    world.project = Some(project);
    world.set_primary_model_bytes(file_name, bytes);
    world.active_setup_idx = 0;
    world.project_state.p45_m3.batch_export = None;
    Ok(())
}

fn when_export_all_setups_gcode(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let expected_setup_count = project.setups.len();
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let out_dir = create_private_temp_extract_dir("bdd_p45_batch_export")
        .map_err(|e| StepError::Execution(format!("create batch export temp dir: {e}")))?;
    let _guard = TempExtractGuard::new(out_dir.clone());

    let res = world.driver.export_all_setups_gcode(
        &mut project,
        cad_doc,
        world.cad_revision,
        &mut world.toolpath_cache,
        model_ref,
        &out_dir,
    );
    world.project = Some(project);
    let outcome = res?;
    world.mark_driver_exercised();

    let mut file_contents = Vec::with_capacity(outcome.written_files.len());
    for path in &outcome.written_files {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown.nc")
            .to_string();
        let text = std::fs::read_to_string(path).map_err(|e| {
            StepError::Execution(format!(
                "read exported setup G-code '{}': {e}",
                path.display()
            ))
        })?;
        file_contents.push((name, text));
    }

    world.project_state.p45_m3.batch_export = Some(BatchExportObservation {
        expected_setup_count,
        outcome,
        file_contents,
    });
    Ok(())
}

/// Verifies every setup in the project exported a valid non-empty G-code file with zero failures.
pub fn verify_batch_export_all_setups(obs: &BatchExportObservation) -> Result<(), StepError> {
    if obs.outcome.setup_count != obs.expected_setup_count || obs.expected_setup_count < 2 {
        return Err(StepError::Assertion(format!(
            "batch export setup_count {} != expected {} (>= 2)",
            obs.outcome.setup_count, obs.expected_setup_count
        )));
    }
    if obs.outcome.succeeded_setups != obs.expected_setup_count || obs.outcome.failed_setups != 0 {
        return Err(StepError::Assertion(format!(
            "batch export had incomplete/failed setups: succeeded={}, failed={}",
            obs.outcome.succeeded_setups, obs.outcome.failed_setups
        )));
    }
    if obs.file_contents.len() < obs.expected_setup_count {
        return Err(StepError::Assertion(format!(
            "expected at least {} exported G-code files, got {}",
            obs.expected_setup_count,
            obs.file_contents.len()
        )));
    }
    for (name, text) in &obs.file_contents {
        if text.trim().is_empty() || (!text.contains("G0") && !text.contains("G1")) {
            return Err(StepError::Assertion(format!(
                "exported setup file '{name}' does not contain valid G0/G1 motion"
            )));
        }
    }
    Ok(())
}

fn then_every_setup_exports_valid_gcode(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .project_state
        .p45_m3
        .batch_export
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p45_m3.batch_export".to_string()))?;
    verify_batch_export_all_setups(obs)
}

// ── Scenario 8: Standalone backplot machine limit warnings & rotary auto-fit cylinder ──────────

fn given_over_limit_and_rotary_gcode_programs(world: &mut BddWorld) -> Result<(), StepError> {
    // Carvera Air limits: X <= 300 mm, RPM <= 13000, XY feed <= 2000, Z plunge <= 800.
    let x_over = world.rng.f64_step("p45_bp_x_over_mm", 320.0, 356.0, 4.0);
    let rpm_over = world
        .rng
        .f64_step("p45_bp_rpm_over", 20_000.0, 26_000.0, 1_000.0);
    let xy_feed_over = world
        .rng
        .f64_step("p45_bp_xy_feed_over", 3_200.0, 4_800.0, 200.0);
    let z_plunge_over = world
        .rng
        .f64_step("p45_bp_z_feed_over", 1_400.0, 2_000.0, 100.0);

    let over_limit_gcode = format!(
        "\
(T1 D=6.000 FL=20.000 STICKOUT=28.000 FLAT)
(T2 D=6.000 FL=18.000 STICKOUT=26.000 BALL)
G90 G21 G17
T1 M6
S{rpm_over:.0} M3
G0 X0.000 Y0.000 Z10.000
G0 X4.000 Y12.000
G1 Z-2.000 F{z_plunge_over:.0}
G1 X{x_over:.3} Y12.000 F{xy_feed_over:.0}
G0 Z10.000
T2 M6
S400 M3
G0 X10.000 Y12.000 Z10.000
G1 Z-1.000 F200
G1 X30.000 Y12.000 F400
G0 Z10.000
M5
M30
"
    );

    let rot_len = world.rng.f64_step("p45_bp_rot_len_mm", 60.0, 84.0, 4.0);
    let rot_r = world.rng.f64_step("p45_bp_rot_r_mm", 12.0, 16.0, 2.0);
    let safe_z = rot_r + 10.0;
    let half_len = 0.5 * rot_len;
    let rotary_gcode = format!(
        "\
(T1 D=6.000 FL=20.000 STICKOUT=28.000 FLAT)
G90 G21 G17
T1 M6
S10000 M3
G0 X0.000 Y0.000 Z{safe_z:.3} A0.000
G1 Z{rot_r:.3} F400
G1 X{half_len:.3} A180.000 F800
G1 X{rot_len:.3} A360.000 F800
G0 Z{safe_z:.3}
M5
M30
"
    );

    world.project_state.p45_m3.backplot_machine_limits = Some(BackplotMachineLimitsObservation {
        over_limit_gcode,
        over_limit_x_mm: x_over,
        rotary_gcode,
        over_limit_obs: None,
        rotary_obs: None,
    });
    Ok(())
}

fn when_verify_programs_against_machine_in_backplot(world: &mut BddWorld) -> Result<(), StepError> {
    let (over_gcode, x_over, rot_gcode) = {
        let st = world
            .project_state
            .p45_m3
            .backplot_machine_limits
            .as_ref()
            .ok_or_else(|| StepError::MissingState("p45_m3.backplot_machine_limits".to_string()))?;
        (
            st.over_limit_gcode.clone(),
            st.over_limit_x_mm,
            st.rotary_gcode.clone(),
        )
    };

    let empty_overrides = BTreeMap::new();
    let over_obs = world
        .driver
        .run_standalone_backplot(&DriverBackplotRequest {
            label: "over_limit_carvera_air",
            gcode_text: &over_gcode,
            tool_overrides: &empty_overrides,
            cli_tool_specs: &[],
            tool_library: None,
            machine_id: Some("carvera-air"),
            stock: BackplotStockSpec::Box {
                min_wcs: DVec3::new(0.0, 0.0, -10.0),
                max_wcs: DVec3::new(x_over, 24.0, 0.0),
            },
            target_stl_bytes: None,
            engine: chip_sim::SimEngineKind::TriDexel,
            backend_choice: chip_sim::SimComputeBackendChoice::Cpu,
            resolution: chip_sim::SimResolution::Standard,
        })?;
    world.mark_driver_exercised();

    let rotary_obs = world
        .driver
        .run_standalone_backplot(&DriverBackplotRequest {
            label: "rotary_autofit_carvera_air",
            gcode_text: &rot_gcode,
            tool_overrides: &empty_overrides,
            cli_tool_specs: &[],
            tool_library: None,
            machine_id: Some("carvera-air"),
            stock: BackplotStockSpec::default(),
            target_stl_bytes: None,
            engine: chip_sim::SimEngineKind::TriDexel,
            backend_choice: chip_sim::SimComputeBackendChoice::Cpu,
            resolution: chip_sim::SimResolution::Standard,
        })?;
    world.mark_driver_exercised();

    // Also verify Y-axis cylindrical stock + B-axis rotary program against a 3-axis machine profile
    // reports a 3-axis rotary warning cleanly.
    let b_axis_gcode = "\
(T1 D=6.000 FL=20.000 STICKOUT=28.000 BULL CR=1.000)
G90 G21 G17
T1 M6
S10000 M3
G0 X0.000 Y0.000 Z22.000 B0.000
G1 Z14.000 F400
G1 Y30.000 B180.000 F800
G0 Z22.000
M5
M30
";
    let b_obs = world
        .driver
        .run_standalone_backplot(&DriverBackplotRequest {
            label: "rotary_b_on_3axis_milo",
            gcode_text: b_axis_gcode,
            tool_overrides: &empty_overrides,
            cli_tool_specs: &[],
            tool_library: None,
            machine_id: Some("milo-1.5"),
            stock: BackplotStockSpec::Cylinder {
                axis: StockAxis::Y,
                diameter_mm: 32.0,
                length_mm: 50.0,
                center_wcs: DVec3::new(0.0, 25.0, 0.0),
            },
            target_stl_bytes: None,
            engine: chip_sim::SimEngineKind::TriDexel,
            backend_choice: chip_sim::SimComputeBackendChoice::Cpu,
            resolution: chip_sim::SimResolution::Standard,
        })?;
    world.mark_driver_exercised();
    if b_obs.machine_warnings.is_empty() {
        return Err(StepError::Execution(
            "expected 3-axis machine warning for B-axis rotary backplot on generic machine"
                .to_string(),
        ));
    }

    // Exercise explicit tool overrides across Ball, Drill, Chamfer, and BullNose geometries +
    // Z-axis cylindrical stock + Box-stock rotary envelope calculation.
    let mut multi_overrides = BTreeMap::new();
    multi_overrides.insert(
        1,
        BackplotToolBinding::Spec {
            diameter_mm: 6.0,
            flute_length_mm: Some(18.0),
            stickout_length_mm: Some(26.0),
            shank_diameter_mm: Some(6.0),
            corner_radius_mm: None,
            is_ball: true,
            is_drill: false,
            is_chamfer: false,
            name: Some("Ball 6".to_string()),
        },
    );
    multi_overrides.insert(
        2,
        BackplotToolBinding::Spec {
            diameter_mm: 5.0,
            flute_length_mm: Some(20.0),
            stickout_length_mm: Some(28.0),
            shank_diameter_mm: Some(5.0),
            corner_radius_mm: None,
            is_ball: false,
            is_drill: true,
            is_chamfer: false,
            name: Some("Drill 5".to_string()),
        },
    );
    multi_overrides.insert(
        3,
        BackplotToolBinding::Spec {
            diameter_mm: 8.0,
            flute_length_mm: Some(16.0),
            stickout_length_mm: Some(24.0),
            shank_diameter_mm: Some(8.0),
            corner_radius_mm: None,
            is_ball: false,
            is_drill: false,
            is_chamfer: true,
            name: Some("Chamfer 8".to_string()),
        },
    );
    multi_overrides.insert(
        4,
        BackplotToolBinding::Spec {
            diameter_mm: 6.0,
            flute_length_mm: Some(18.0),
            stickout_length_mm: Some(26.0),
            shank_diameter_mm: Some(6.0),
            corner_radius_mm: Some(1.0),
            is_ball: false,
            is_drill: false,
            is_chamfer: false,
            name: Some("Bull 6 R1".to_string()),
        },
    );
    let multi_tool_gcode = "\
G90 G21 G17
T1 M6
S10000 M3
G0 X0 Y0 Z10
G1 Z-1 F300
G1 X10 Y0 F600
G0 Z10
T2 M6
S8000 M3
G0 X5 Y5 Z10
G1 Z-4 F250
G0 Z10
T3 M6
S10000 M3
G0 X0 Y5 Z10
G1 Z-1 F300
G1 X10 Y5 F600
G0 Z10
T4 M6
S10000 M3
G0 X0 Y-5 Z10
G1 Z-1 F300
G1 X10 Y-5 F600
G0 Z10
M5
M30
";
    let _z_cyl_obs = world
        .driver
        .run_standalone_backplot(&DriverBackplotRequest {
            label: "z_cyl_multi_override",
            gcode_text: multi_tool_gcode,
            tool_overrides: &multi_overrides,
            cli_tool_specs: &[
                "T1=ball:6.0".to_string(),
                "T2=drill:5.0".to_string(),
                "T3=chamfer:8.0".to_string(),
                "T4=bull:6.0:cr=1.0".to_string(),
            ],
            tool_library: None,
            machine_id: None,
            stock: BackplotStockSpec::Cylinder {
                axis: StockAxis::Z,
                diameter_mm: 40.0,
                length_mm: 16.0,
                center_wcs: DVec3::new(0.0, 0.0, -8.0),
            },
            target_stl_bytes: None,
            engine: chip_sim::SimEngineKind::TriDexel,
            backend_choice: chip_sim::SimComputeBackendChoice::Cpu,
            resolution: chip_sim::SimResolution::Standard,
        })?;
    let _rot_box_obs = world
        .driver
        .run_standalone_backplot(&DriverBackplotRequest {
            label: "rotary_box_envelope",
            gcode_text: &rot_gcode,
            tool_overrides: &empty_overrides,
            cli_tool_specs: &[],
            tool_library: None,
            machine_id: Some("carvera-air"),
            stock: BackplotStockSpec::Box {
                min_wcs: DVec3::new(0.0, -16.0, -16.0),
                max_wcs: DVec3::new(80.0, 16.0, 16.0),
            },
            target_stl_bytes: None,
            engine: chip_sim::SimEngineKind::TriDexel,
            backend_choice: chip_sim::SimComputeBackendChoice::Cpu,
            resolution: chip_sim::SimResolution::Standard,
        })?;
    world.mark_driver_exercised();

    if let Some(st) = world.project_state.p45_m3.backplot_machine_limits.as_mut() {
        st.over_limit_obs = Some(over_obs);
        st.rotary_obs = Some(rotary_obs);
    }
    Ok(())
}

/// Verifies standalone backplot emitted machine travel, spindle speed, and feedrate limit warnings
/// for the over-limit program and auto-fitted cylindrical rotary stock for the 4th-axis program.
pub fn verify_backplot_machine_warnings_and_rotary_autofit(
    over_obs: &BackplotRunObservation,
    rotary_obs: &BackplotRunObservation,
) -> Result<(), StepError> {
    let lower: Vec<String> = over_obs
        .machine_warnings
        .iter()
        .map(|w| w.to_ascii_lowercase())
        .collect();
    let has_travel = lower.iter().any(|w| w.contains("travel"));
    let has_spindle = lower
        .iter()
        .any(|w| w.contains("spindle") || w.contains("rpm"));
    let has_feed = lower.iter().any(|w| w.contains("feed"));
    if !has_travel || !has_spindle || !has_feed {
        return Err(StepError::Assertion(format!(
            "expected travel + spindle + feed machine warnings (got travel={has_travel}, spindle={has_spindle}, feed={has_feed}): {:?}",
            over_obs.machine_warnings
        )));
    }
    if rotary_obs.stock_source != BackplotStockSource::AutoFitFromToolpath
        || rotary_obs.stock_kind != "cylinder"
        || rotary_obs.stock_rotary_axis != Some('A')
        || rotary_obs.detected_rotary_axis != Some('A')
    {
        return Err(StepError::Assertion(format!(
            "expected auto-fitted X-axis cylindrical stock for A-axis rotary program, got source={:?}, kind={}, axis={:?}, detected={:?}",
            rotary_obs.stock_source,
            rotary_obs.stock_kind,
            rotary_obs.stock_rotary_axis,
            rotary_obs.detected_rotary_axis
        )));
    }
    Ok(())
}

fn then_backplot_reports_machine_warnings_and_rotary_stock(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .project_state
        .p45_m3
        .backplot_machine_limits
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p45_m3.backplot_machine_limits".to_string()))?;
    let over_obs = st
        .over_limit_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("over_limit_obs".to_string()))?;
    let rotary_obs = st
        .rotary_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_obs".to_string()))?;
    verify_backplot_machine_warnings_and_rotary_autofit(over_obs, rotary_obs)
}

// ── Scenario 9: Keep-out promotion/detachment & fixture-plate hardware edits ───────────────────

fn given_project_with_local_keepout_and_fixture_plate(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let lx = world.rng.f64_step("p45_koplate_lx_mm", 72.0, 96.0, 4.0);
    let ly = world.rng.f64_step("p45_koplate_ly_mm", 52.0, 72.0, 4.0);
    let lz = world.rng.f64_step("p45_koplate_lz_mm", 12.0, 18.0, 2.0);

    let file_name = "p45_keepout_plate.step";
    let step = build_parametric_plate_step(file_name, [lx, ly, lz], 0.0, &[], &[], false)?;
    let bytes = step.into_bytes();
    let doc = crate::steps::common::load_step_doc(file_name, &bytes)?;
    let sha = compute_sha256_hex(&bytes);

    let mut project = ProjectDocument::new("Keepout And Fixture Plate Project");
    project.machine_id = Some("generic".to_string());
    project
        .models
        .push(ModelEntry::new("model_1", file_name, &sha));
    let tool = flat_endmill("em_6_plate", 1, 6.0).build();
    project.ensure_tool_embedded(&tool);

    let setup_id = project.setups[0].id.clone();
    let mut sk = SketchLayer::new("sk_local_ko", "Local Keepout Sketch", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_local_ko".to_string(),
        name: "Local Clamp Zone".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            x: ParamLength::from_mm(-30.0),
            y: ParamLength::from_mm(-20.0),
            width: ParamLength::from_mm(12.0),
            height: ParamLength::from_mm(10.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
            anchor: RectAnchorMode::FrontLeft,
        },
    });
    sk.rebuild_regions(None);
    let region_id =
        sk.regions.first().map(|r| r.id.clone()).ok_or_else(|| {
            StepError::Execution("local keep-out sketch had 0 regions".to_string())
        })?;
    project.sketches.push(sk);

    let mut op = Operation::new("op_plate_face", "Face Part", OperationKind::Facing);
    op.tool_id = Some(tool.id.clone());
    op.avoid
        .selections
        .push(GeometrySelectionItem::SketchRegion {
            sketch_id: "sk_local_ko".to_string(),
            region_id,
        });
    project.setups[0].operations = vec![op];

    let fixture_idx = add_fixture_preset_in_setup(
        &mut project,
        0,
        QuickFixturePreset::FixturePlate(FixturePlatePreset::SmwMetric20mm),
    )
    .ok_or_else(|| StepError::Execution("failed to add SmwMetric20mm fixture plate".to_string()))?;

    let pin1 = FixturePlatePin::new(
        "pin_datum",
        "Datum Pin",
        GridCoord::new(0, 0),
        6.0,
        10.0,
        true,
    );
    let pin2 = FixturePlatePin::new(
        "pin_stop",
        "Stop Pin",
        GridCoord::new(2, 0),
        6.0,
        10.0,
        false,
    );
    let clamp1 =
        FixturePlateClamp::default_at("clamp_left", "Left Clamp", GridCoord::new(-1, 1), 0.0, 6.0);
    if add_plate_dowel_pin(&mut project, 0, fixture_idx, pin1, true).is_none()
        || add_plate_dowel_pin(&mut project, 0, fixture_idx, pin2, true).is_none()
        || add_plate_clamp(&mut project, 0, fixture_idx, clamp1, true).is_none()
    {
        return Err(StepError::Execution(
            "failed to populate fixture plate dowel pins and clamp".to_string(),
        ));
    }

    world.cad_doc = Some(doc);
    world.project = Some(project);
    world.set_primary_model_bytes(file_name, bytes);
    world.active_setup_idx = 0;
    world.project_state.p45_m3.keepout_plate_mutation = Some(KeepoutPlateMutationObservation {
        fixture_idx,
        updated_pin_protrusion_mm: 14.0,
        updated_clamp_yaw_deg: 90.0,
        removed_hardware_id: "pin_stop".to_string(),
        outcome: None,
    });
    Ok(())
}

fn when_mutate_keepout_and_fixture_plate_hardware(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let (fixture_idx, new_protrusion, new_yaw, remove_id) = {
        let st = world
            .project_state
            .p45_m3
            .keepout_plate_mutation
            .as_ref()
            .ok_or_else(|| StepError::MissingState("p45_m3.keepout_plate_mutation".to_string()))?;
        (
            st.fixture_idx,
            st.updated_pin_protrusion_mm,
            st.updated_clamp_yaw_deg,
            st.removed_hardware_id.clone(),
        )
    };

    let updated_pin = FixturePlatePin::new(
        "pin_datum",
        "Datum Pin Updated",
        GridCoord::new(1, 0),
        6.0,
        new_protrusion,
        true,
    );
    let updated_clamp = FixturePlateClamp::default_at(
        "clamp_left",
        "Left Clamp Rotated",
        GridCoord::new(-2, 1),
        new_yaw,
        6.0,
    );

    let res = world.driver.mutate_keepout_and_plate_hardware(
        &mut project,
        world.active_setup_idx,
        0,
        fixture_idx,
        updated_pin,
        updated_clamp,
        &remove_id,
    );
    world.project = Some(project);
    let outcome = res?;
    world.mark_driver_exercised();
    if let Some(st) = world.project_state.p45_m3.keepout_plate_mutation.as_mut() {
        st.outcome = Some(outcome);
    }
    Ok(())
}

/// Verifies keep-out promotion to shared, detachment back to local, and fixture-plate hardware
/// pin update, clamp rotation update, and pin removal all succeeded cleanly.
pub fn verify_keepout_and_plate_mutations(
    project: &ProjectDocument,
    setup_idx: usize,
    obs: &KeepoutPlateMutationObservation,
) -> Result<(), StepError> {
    let outcome = obs
        .outcome
        .as_ref()
        .ok_or_else(|| StepError::MissingState("keepout_plate_mutation.outcome".to_string()))?;
    if outcome.promoted_shared_id.is_empty()
        || outcome.created_shared_id.is_empty()
        || !outcome.detached_ok
        || !outcome.pin_updated
        || !outcome.clamp_updated
        || !outcome.hardware_removed
    {
        return Err(StepError::Assertion(format!(
            "keepout/plate mutation flags did not all succeed: {outcome:?}"
        )));
    }
    if !project
        .avoid_regions
        .iter()
        .any(|r| r.id == outcome.promoted_shared_id)
        || !project
            .avoid_regions
            .iter()
            .any(|r| r.id == outcome.created_shared_id)
    {
        return Err(StepError::Assertion(
            "project.avoid_regions missing promoted or created shared keep-out region".to_string(),
        ));
    }
    let setup = project
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
    let op = setup
        .operations
        .first()
        .ok_or_else(|| StepError::MissingState("setup.operations[0]".to_string()))?;
    if op.avoid.selections.is_empty() {
        return Err(StepError::Assertion(
            "detaching promoted shared keep-out did not restore local avoid.selections".to_string(),
        ));
    }
    if op
        .avoid
        .shared_region_ids
        .contains(&outcome.promoted_shared_id)
    {
        return Err(StepError::Assertion(
            "detached shared keep-out ID is still linked on the operation".to_string(),
        ));
    }
    let fixture = setup
        .fixtures
        .get(obs.fixture_idx)
        .ok_or_else(|| StepError::MissingState(format!("fixture #{}", obs.fixture_idx)))?;
    let FixtureKind::FixturePlate { pins, clamps, .. } = &fixture.kind else {
        return Err(StepError::Assertion(
            "expected FixturePlate fixture for hardware assertions".to_string(),
        ));
    };
    if pins.iter().any(|p| p.id == obs.removed_hardware_id) {
        return Err(StepError::Assertion(format!(
            "removed pin '{}' is still present on fixture plate",
            obs.removed_hardware_id
        )));
    }
    let datum_pin = pins
        .first()
        .ok_or_else(|| StepError::Assertion("fixture plate missing updated datum pin".into()))?;
    if (datum_pin.protrusion.value_mm - obs.updated_pin_protrusion_mm).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "updated pin protrusion {:.2} != expected {:.2}",
            datum_pin.protrusion.value_mm, obs.updated_pin_protrusion_mm
        )));
    }
    let clamp = clamps
        .first()
        .ok_or_else(|| StepError::Assertion("fixture plate missing updated clamp".into()))?;
    if (clamp.yaw_deg - obs.updated_clamp_yaw_deg).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "updated clamp yaw {:.2} != expected {:.2}",
            clamp.yaw_deg, obs.updated_clamp_yaw_deg
        )));
    }
    Ok(())
}

fn then_keepout_and_fixture_plate_edits_clean(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let obs = world
        .project_state
        .p45_m3
        .keepout_plate_mutation
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p45_m3.keepout_plate_mutation".to_string()))?;
    verify_keepout_and_plate_mutations(project, world.active_setup_idx, obs)
}
