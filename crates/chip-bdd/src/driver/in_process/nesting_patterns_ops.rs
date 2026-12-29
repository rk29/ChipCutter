//! Phase 47 (`p47-m6`) `InProcessDriver` implementations for patterned model instancing,
//! 2D true-shape sheet nesting, and built-in sample zero-warning audits.

use std::collections::BTreeMap;

use chip_machines::{builtin_generic_machine, resolve_machine_definition};
use chip_project::{
    CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession, QueryContext,
    analyze_project_machinability, validate_project,
};

use super::InProcessDriver;
use crate::{
    driver::{
        load_part_cads_from_files,
        nesting_patterns_types::{
            NestingPatternsOutcome, NestingPatternsRequest, P47ClearPatternOutcome,
            P47PatternOutcome, P47RejectedRequestOutcome,
        },
    },
    registry::StepError,
};

pub(crate) use crate::workflows::{
    surface_coverage::assemble_sample_audit_record,
    workholding_placement::{
        build_sheet_nest_outcome, find_setup_idx_flexible as find_setup_idx_p47,
        summarize_composed_setup_parts,
    },
};

impl InProcessDriver {
    pub(super) fn p47_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: NestingPatternsRequest,
    ) -> Result<NestingPatternsOutcome, StepError> {
        match req {
            NestingPatternsRequest::ApplyPartPattern { setup_id, spec } => {
                let setup_idx = find_setup_idx_p47(project, &setup_id)?;
                let part_cads = load_part_cads_from_files(project, model_files)?;
                let mut session =
                    ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
                let ctx = QueryContext::empty().with_cad_docs(&part_cads);
                let res = session.execute_with_context(
                    ProjectCommand::ApplyPartPattern {
                        setup_idx,
                        specs: vec![spec],
                        undo_label: None,
                    },
                    &ctx,
                );
                *project = session.into_document();
                let rep = match res
                    .map_err(|e| StepError::Execution(format!("ApplyPartPattern: {e}")))?
                {
                    CommandOutcome::PartPatternApplied { mut reports, .. } => reports.remove(0),
                    other => {
                        return Err(StepError::Execution(format!(
                            "unexpected ApplyPartPattern outcome: {other:?}"
                        )));
                    }
                };
                let (composed_parts, all_outward_normals_valid) =
                    summarize_composed_setup_parts(project, setup_idx, &part_cads)?;
                Ok(NestingPatternsOutcome::PatternApplied(P47PatternOutcome {
                    pattern_id: rep.pattern_id,
                    placements: rep.placements,
                    composed_parts,
                    all_outward_normals_valid,
                }))
            }
            NestingPatternsRequest::ClearPartPattern {
                setup_id,
                pattern_id,
            } => {
                let setup_idx = find_setup_idx_p47(project, &setup_id)?;
                let mut session =
                    ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
                let res = session.execute(ProjectCommand::RemovePartPattern {
                    setup_idx,
                    pattern_id,
                    clear_sheet_nest: false,
                });
                *project = session.into_document();
                let rep = match res
                    .map_err(|e| StepError::Execution(format!("RemovePartPattern: {e}")))?
                {
                    CommandOutcome::PartPatternRemoved { report, .. } => report,
                    other => {
                        return Err(StepError::Execution(format!(
                            "unexpected RemovePartPattern outcome: {other:?}"
                        )));
                    }
                };
                Ok(NestingPatternsOutcome::PatternCleared(
                    P47ClearPatternOutcome {
                        removed_instance_count: rep.removed_instance_count,
                        remaining_placements: project.setups[setup_idx].part_placements.clone(),
                    },
                ))
            }
            NestingPatternsRequest::AttemptInvalidPartPattern { setup_id, spec } => {
                let setup_idx = find_setup_idx_p47(project, &setup_id)?;
                let part_cads = load_part_cads_from_files(project, model_files)?;
                let before = project.setups[setup_idx].part_placements.clone();
                let mut session =
                    ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
                let ctx = QueryContext::empty().with_cad_docs(&part_cads);
                let res = session.execute_with_context(
                    ProjectCommand::ApplyPartPattern {
                        setup_idx,
                        specs: vec![spec],
                        undo_label: None,
                    },
                    &ctx,
                );
                *project = session.into_document();
                let after = project.setups[setup_idx].part_placements.clone();
                match res {
                    Ok(_) => Ok(NestingPatternsOutcome::Rejected(
                        P47RejectedRequestOutcome {
                            rejected: false,
                            error_message: String::new(),
                            placements_unchanged: before == after,
                        },
                    )),
                    Err(e) => Ok(NestingPatternsOutcome::Rejected(
                        P47RejectedRequestOutcome {
                            rejected: true,
                            error_message: e.to_string(),
                            placements_unchanged: before == after,
                        },
                    )),
                }
            }
            NestingPatternsRequest::NestSheet { setup_id, spec } => {
                let setup_idx = find_setup_idx_p47(project, &setup_id)?;
                let part_cads = load_part_cads_from_files(project, model_files)?;
                let mut session =
                    ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
                let ctx = QueryContext::empty().with_cad_docs(&part_cads);
                let res = session.execute_with_context(
                    ProjectCommand::NestSetupSheet {
                        setup_idx,
                        spec: Box::new(spec),
                    },
                    &ctx,
                );
                *project = session.into_document();
                let report =
                    match res.map_err(|e| StepError::Execution(format!("NestSetupSheet: {e}")))? {
                        CommandOutcome::SetupSheetNested { report, .. } => report,
                        other => {
                            return Err(StepError::Execution(format!(
                                "unexpected NestSetupSheet outcome: {other:?}"
                            )));
                        }
                    };
                Ok(NestingPatternsOutcome::SheetNested(
                    build_sheet_nest_outcome(project, setup_idx, &part_cads, report),
                ))
            }
            NestingPatternsRequest::AttemptInvalidSheetNest { setup_id, spec } => {
                let setup_idx = find_setup_idx_p47(project, &setup_id)?;
                let part_cads = load_part_cads_from_files(project, model_files)?;
                let before = project.setups[setup_idx].part_placements.clone();
                let mut session =
                    ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
                let ctx = QueryContext::empty().with_cad_docs(&part_cads);
                let res = session.execute_with_context(
                    ProjectCommand::NestSetupSheet {
                        setup_idx,
                        spec: Box::new(spec),
                    },
                    &ctx,
                );
                *project = session.into_document();
                let after = project.setups[setup_idx].part_placements.clone();
                match res {
                    Ok(_) => Ok(NestingPatternsOutcome::Rejected(
                        P47RejectedRequestOutcome {
                            rejected: false,
                            error_message: String::new(),
                            placements_unchanged: before == after,
                        },
                    )),
                    Err(e) => Ok(NestingPatternsOutcome::Rejected(
                        P47RejectedRequestOutcome {
                            rejected: true,
                            error_message: e.to_string(),
                            placements_unchanged: before == after,
                        },
                    )),
                }
            }
            NestingPatternsRequest::AuditSample { slug, project_dir } => {
                let part_cads = if model_files.is_empty() {
                    BTreeMap::new()
                } else {
                    load_part_cads_from_files(project, model_files).unwrap_or_default()
                };
                let primary_cad = project
                    .primary_part_model()
                    .and_then(|m| part_cads.get(&m.id));
                let machine = resolve_machine_definition(project.effective_machine_id(), None)
                    .unwrap_or_else(|_| builtin_generic_machine());
                let val_report = validate_project(project, project_dir.as_deref(), primary_cad);
                let mach_report = analyze_project_machinability(project, &machine, primary_cad);
                Ok(NestingPatternsOutcome::SampleAudited(
                    assemble_sample_audit_record(
                        &slug,
                        project,
                        &val_report,
                        &mach_report,
                        primary_cad,
                    ),
                ))
            }
        }
    }
}
