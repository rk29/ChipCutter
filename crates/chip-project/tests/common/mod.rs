//! Shared `ProjectSession`-backed integration test helpers for `crates/chip-project/tests/`.
#![allow(dead_code)]

use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
    sync::Arc,
};

use chip_cad::{CadDocument, TopologyGraph};
use chip_machines::MachineDefinition;
use chip_project::{
    BatchGenerationReport, CadReloadReport, CommandOutcome, JobDispatcher, ProjectCommand,
    ProjectDocument, ProjectSession, QueryContext, ToolpathCache,
};

pub fn run_generate_blocking(
    project: &mut ProjectDocument,
    cad_doc: &CadDocument,
    cache: &mut ToolpathCache,
    cad_revision: u64,
) -> BatchGenerationReport {
    run_generate_blocking_in_dir(project, cad_doc, None, cache, cad_revision)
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
            machine_definition: Some(Box::new(machine.clone())),
            sync_setups,
            apply_matching_presets: false,
            undo_label: None,
            undo_coalesce_key: None,
        })
        .expect("UpdateProjectProperties machine defaults should succeed");
    *project = session.into_document();
}
