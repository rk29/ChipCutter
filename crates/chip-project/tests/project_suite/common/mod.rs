//! Shared `ProjectSession`-backed integration test helpers for `crates/chip-project/tests/`.
#![allow(dead_code)]

use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
    sync::{Arc, atomic::AtomicBool},
};

use chip_cad::{CadDocument, CadKernel, MonstertruckKernel, TopologyGraph};
use chip_cam::{
    FixedBoxXyAlign, FixedBoxZAlign, GeneratedToolpath, Operation, OperationGenRequest,
    ResolvedSetup, StockConfig, UpstreamSweptInput, generate_operation_toolpath_with_rest,
};
use chip_machines::MachineDefinition;
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DisplayUnit, ParamLength};
use chip_project::{
    BatchGenerationReport, CadReloadReport, CommandOutcome, JobDispatcher, ProjectCommand,
    ProjectDocument, ProjectSession, QueryContext, SetupSimRequest, ToolpathCache,
    resolve_kinematics_for_key, simulate_project_setup, validate_project,
};
use chip_sim::{
    MachineKinematicsConfig, SetupSimulationResult, SimComputeBackendChoice, SimEngineKind,
    SimResolution,
};
use chip_sketch::SketchLayer;
use chip_tools::{CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, Tool, ToolId};

pub fn run_generate_blocking(
    project: &mut ProjectDocument,
    cad_doc: &CadDocument,
    cache: &mut ToolpathCache,
    cad_revision: u64,
) -> BatchGenerationReport {
    run_generate_blocking_in_dir(project, cad_doc, None, cache, cad_revision)
}

pub fn run_generate_ok(
    project: &mut ProjectDocument,
    cad_doc: &CadDocument,
    cache: &mut ToolpathCache,
    cad_revision: u64,
) -> BatchGenerationReport {
    let report = run_generate_blocking(project, cad_doc, cache, cad_revision);
    assert!(
        report.is_ok(),
        "toolpath generation failed: {:?}",
        report.errors
    );
    report
}

pub fn validate_and_generate_ok(
    project: &mut ProjectDocument,
    cad_doc: &CadDocument,
) -> ToolpathCache {
    let val = validate_project(project, None, Some(cad_doc));
    assert!(
        val.is_valid(),
        "project validation failed: {:?}",
        val.diagnostics
    );
    let mut cache = ToolpathCache::new(32);
    run_generate_ok(project, cad_doc, &mut cache, 1);
    cache
}

pub fn sim_setup_post(
    project: &ProjectDocument,
    cad_doc: &CadDocument,
    cache: &ToolpathCache,
    resolution: SimResolution,
    engine: SimEngineKind,
    backend: SimComputeBackendChoice,
) -> SetupSimulationResult {
    let kin = resolve_kinematics_for_key(&project.setups[0].post_profile, None);
    sim_setup(
        project, 0, cad_doc, 1, cache, kin, resolution, engine, backend,
    )
}

pub fn run_generate_blocking_in_dir(
    project: &mut ProjectDocument,
    cad_doc: &CadDocument,
    project_dir: Option<&Path>,
    cache: &mut ToolpathCache,
    cad_revision: u64,
) -> BatchGenerationReport {
    let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
    let report = session.generate_blocking(cad_doc, project_dir, cache, cad_revision);
    *project = session.into_document();
    report
}

pub fn run_generate_blocking_with_parts(
    project: &mut ProjectDocument,
    part_cads: &BTreeMap<String, CadDocument>,
    project_dir: Option<&Path>,
    cache: &mut ToolpathCache,
    cad_revision: u64,
) -> BatchGenerationReport {
    let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
    let report = session.generate_blocking_with_parts(part_cads, project_dir, cache, cad_revision);
    *project = session.into_document();
    report
}

pub fn run_reconcile_statuses(
    project: &mut ProjectDocument,
    cache: &ToolpathCache,
    cad_revision: u64,
    in_flight_ops: &HashSet<String>,
) {
    let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
    session.reconcile_runtime_statuses(cache, cad_revision, in_flight_ops);
    *project = session.into_document();
}

pub fn run_dispatch_operations(
    project: &mut ProjectDocument,
    dispatcher: &mut JobDispatcher,
    cad_doc: Arc<CadDocument>,
    cad_revision: u64,
    cache: &ToolpathCache,
    only_setup_idx: Option<usize>,
    only_op_id: Option<&str>,
) -> usize {
    let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
    let queued = session.dispatch_operations(
        dispatcher,
        cad_doc,
        cad_revision,
        cache,
        only_setup_idx,
        only_op_id,
    );
    *project = session.into_document();
    queued
}

pub fn run_poll_events(
    project: &mut ProjectDocument,
    dispatcher: &mut JobDispatcher,
    cache: &mut ToolpathCache,
    cad_revision: u64,
) -> Vec<String> {
    let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
    let logs = session.poll_dispatcher_events(dispatcher, cache, cad_revision);
    *project = session.into_document();
    logs
}

pub fn run_reload_cad(
    project: &mut ProjectDocument,
    model_idx: usize,
    new_doc: &CadDocument,
    topo: &TopologyGraph,
    new_sha256: &str,
    new_stored_path: Option<String>,
) -> CadReloadReport {
    let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
    let mut qctx = QueryContext::empty();
    qctx.primary_cad = Some(new_doc);
    qctx.reload_topo = Some(topo);
    let outcome = session
        .execute_with_context(
            ProjectCommand::ReloadModelCad {
                model_idx,
                new_sha256: new_sha256.to_string(),
                new_stored_path,
                allow_needs_repick: true,
                undo_label: None,
            },
            &qctx,
        )
        .expect("ReloadModelCad should succeed in integration test");
    *project = session.into_document();
    match outcome {
        CommandOutcome::ModelCadReloaded { report, .. } => report,
        other => panic!("unexpected ReloadModelCad outcome: {other:?}"),
    }
}

pub fn run_apply_machine_defaults(
    project: &mut ProjectDocument,
    machine: &MachineDefinition,
    sync_setups: bool,
) {
    let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
    session
        .execute(ProjectCommand::UpdateProjectProperties {
            name: None,
            display_units: None,
            workpiece_material: None,
            machine_id: Some(machine.id.clone()),
            machine_file: None,
            machine_definition: Some(Box::new(machine.clone())),
            sync_setups,
            apply_matching_presets: false,
            undo_label: None,
            undo_coalesce_key: None,
        })
        .expect("UpdateProjectProperties machine defaults should succeed");
    *project = session.into_document();
}

pub fn load_step_doc(name: &str, step_bytes: &[u8]) -> CadDocument {
    MonstertruckKernel
        .load_step_bytes(name, step_bytes, DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap()
}

#[allow(clippy::too_many_arguments)]
pub fn sim_setup(
    project: &ProjectDocument,
    setup_idx: usize,
    cad_doc: &CadDocument,
    cad_revision: u64,
    cache: &ToolpathCache,
    kinematics: MachineKinematicsConfig,
    resolution: SimResolution,
    engine: SimEngineKind,
    backend_choice: SimComputeBackendChoice,
) -> SetupSimulationResult {
    simulate_project_setup(&SetupSimRequest {
        kinematics,
        resolution,
        engine,
        backend_choice,
        ..SetupSimRequest::new(project, setup_idx, cad_doc, cad_revision, cache)
    })
    .unwrap()
}

#[allow(clippy::too_many_arguments)]
pub fn sim_setup_default_kin(
    project: &ProjectDocument,
    setup_idx: usize,
    cad_doc: &CadDocument,
    cad_revision: u64,
    cache: &ToolpathCache,
    resolution: SimResolution,
    engine: SimEngineKind,
    backend_choice: SimComputeBackendChoice,
) -> SetupSimulationResult {
    simulate_project_setup(&SetupSimRequest {
        resolution,
        engine,
        backend_choice,
        ..SetupSimRequest::new(project, setup_idx, cad_doc, cad_revision, cache)
    })
    .unwrap()
}

pub fn gen_op_simple(
    doc: &CadDocument,
    sketches: &[SketchLayer],
    setup: &ResolvedSetup,
    op: &Operation,
    tool: &Tool,
    is_first: bool,
) -> GeneratedToolpath {
    gen_op_with_rest(doc, sketches, setup, op, tool, is_first, &[])
}

pub fn gen_op_with_rest(
    doc: &CadDocument,
    sketches: &[SketchLayer],
    setup: &ResolvedSetup,
    op: &Operation,
    tool: &Tool,
    is_first: bool,
    upstream_rest: &[UpstreamSweptInput],
) -> GeneratedToolpath {
    let cancel = AtomicBool::new(false);
    generate_operation_toolpath_with_rest(&OperationGenRequest {
        doc,
        sketches,
        setup,
        op,
        tool,
        clearing_tool: None,
        display_unit: DisplayUnit::Millimeter,
        is_first_tool_in_setup: is_first,
        upstream_rest,
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &[],
        cancel: &cancel,
    })
    .unwrap()
}

pub fn rel_box_stock(xy: f64, top_z: f64, bot_z: f64) -> StockConfig {
    StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(xy),
        side_neg_x: ParamLength::from_mm(xy),
        side_pos_y: ParamLength::from_mm(xy),
        side_neg_y: ParamLength::from_mm(xy),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(top_z),
        bottom_offset_z: ParamLength::from_mm(bot_z),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    }
}

pub fn fixed_box_stock(
    width_x: f64,
    depth_y: f64,
    height_z: f64,
    xy_align: FixedBoxXyAlign,
    z_align: FixedBoxZAlign,
) -> StockConfig {
    StockConfig::FixedBox {
        width_x: ParamLength::from_mm(width_x),
        depth_y: ParamLength::from_mm(depth_y),
        height_z: ParamLength::from_mm(height_z),
        xy_align,
        z_align,
    }
}

pub fn make_test_tool(
    id: &str,
    tool_number: u32,
    name: &str,
    default_coolant: CoolantMode,
    stickout_length_mm: f64,
    geometry: CutterGeometry,
    presets: Vec<CuttingPreset>,
) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: name.to_string(),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant,
        stickout_length_mm,
        geometry,
        presets,
    }
}
