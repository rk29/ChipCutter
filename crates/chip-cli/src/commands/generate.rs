//! `chipcutter generate` — headless parallel DAG toolpath generation & structured CL-data export.

use std::path::PathBuf;

pub use chip_project::reports::{
    ClExportBundle, ClExportOperation, ClExportSetup, GenerateErrorJson, GenerateOpSummaryJson,
    GenerateReportJson,
};
use chip_project::{
    CommandError, GenerationScope, ProjectQuery, ProjectSession, QueryContext, QueryOutcome,
    ToolpathCache, compute_operation_input_hash,
};
use clap::Args;

use crate::{commands::load_project_part_cads, io::CliExitCode};

#[derive(Debug, Args)]
pub struct GenerateArgs {
    /// Path to `.chip.toml` project file (or `.chipz` bundle).
    pub project: PathBuf,
    /// Optional Setup filter (Setup ID, Setup name, or 0-based index).
    #[arg(long = "setup")]
    pub setup_filter: Option<String>,
    /// Optional Operation filter (Operation ID or Operation name).
    #[arg(long = "op")]
    pub op_filter: Option<String>,
    /// Optional output path to write a structured JSON CL-data bundle of generated toolpaths.
    #[arg(long = "emit-cl")]
    pub emit_cl: Option<PathBuf>,
    /// Emit structured JSON generation summary (and structured error payload on failure) to stdout.
    #[arg(long)]
    pub json: bool,
}

pub(crate) fn matches_setup_filter(
    setup_idx: usize,
    setup_id: &str,
    setup_name: &str,
    filter: &str,
) -> bool {
    let f = filter.trim();
    if f.eq_ignore_ascii_case(setup_id) || f.eq_ignore_ascii_case(setup_name) {
        return true;
    }
    f.parse::<usize>().is_ok_and(|idx| idx == setup_idx)
}

pub(crate) fn matches_op_filter(op_id: &str, op_name: &str, filter: &str) -> bool {
    let f = filter.trim();
    f.eq_ignore_ascii_case(op_id) || f.eq_ignore_ascii_case(op_name)
}

fn emit_generate_error(
    project_name: &str,
    scope: &str,
    message: String,
    json: bool,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    if json {
        let rep = GenerateReportJson::single_error(project_name, scope, message);
        crate::cli_println!("{}", serde_json::to_string_pretty(&rep)?);
    } else {
        crate::cli_eprintln!("error ({scope}): {message}");
    }
    Ok(CliExitCode::FAILURE)
}

#[inline(never)]
pub fn run_generate(args: GenerateArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut opened = match ProjectSession::open_or_chipz(&args.project) {
        Ok(o) => o,
        Err(err) => {
            return emit_generate_error(
                args.project
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("project"),
                "Project Load",
                err,
                args.json,
            );
        }
    };
    let proj_dir = opened.dir.clone();
    let part_cads = match load_project_part_cads(opened.session.doc(), proj_dir.as_deref()) {
        Ok(docs) => docs,
        Err(err) => {
            return emit_generate_error(
                &opened.session.doc().project_name,
                "CAD Load",
                err.to_string(),
                args.json,
            );
        }
    };

    let scope = match GenerationScope::from_filters(
        opened.session.doc(),
        args.setup_filter.as_deref(),
        args.op_filter.as_deref(),
    ) {
        Ok(s) => s,
        Err(CommandError::UnknownSetupId { .. }) => {
            return emit_generate_error(
                &opened.session.doc().project_name,
                "Setup Filter",
                format!("No Setup matched filter {:?}.", args.setup_filter),
                args.json,
            );
        }
        Err(CommandError::OperationNotFound { .. }) => {
            return emit_generate_error(
                &opened.session.doc().project_name,
                "Operation Filter",
                format!("No Operation matched filter {:?}.", args.op_filter),
                args.json,
            );
        }
        Err(err) => {
            return emit_generate_error(
                &opened.session.doc().project_name,
                "Filter",
                err.to_string(),
                args.json,
            );
        }
    };

    let mut cache = ToolpathCache::new(256);
    let batch = opened.session.generate_blocking_with_parts_filtered(
        &part_cads,
        proj_dir.as_deref(),
        &mut cache,
        1,
        &scope,
    );

    let session = &opened.session;
    let project_name = session.doc().project_name.clone();
    let qctx = QueryContext::empty()
        .with_cad_docs(&part_cads)
        .with_toolpath_cache(&cache, 1);

    let mut op_summaries = Vec::new();
    let mut errors: Vec<GenerateErrorJson> = Vec::new();
    let mut cl_bundle = ClExportBundle::new(project_name.clone());
    let mut generated_count = 0usize;
    let mut warning_count = 0usize;
    let mut total_est_time_sec = 0.0_f64;

    for (s_idx, setup) in session.doc().setups.iter().enumerate() {
        let mut setup_op_ids = Vec::new();
        for (o_idx, op) in setup.operations.iter().enumerate() {
            if !scope.contains(s_idx, o_idx) {
                continue;
            }
            if op.suppressed {
                op_summaries.push(GenerateOpSummaryJson::empty_with_status(
                    &setup.id,
                    &setup.name,
                    &op.id,
                    &op.name,
                    op.kind,
                    "suppressed",
                    None,
                ));
                continue;
            }

            let hash_opt = compute_operation_input_hash(session.doc(), s_idx, o_idx, 1);
            let cached_tp = hash_opt.and_then(|h| cache.get(&op.id, h));
            let cached_err = hash_opt
                .and_then(|h| cache.get_error(&op.id, h))
                .map(str::to_string);

            if let Some(tp) = cached_tp
                && let Ok(QueryOutcome::ToolpathSummary(mut setup_sum)) = session.query(
                    ProjectQuery::InspectToolpathSummary {
                        setup_idx: s_idx,
                        op_idx: Some(o_idx),
                    },
                    &qctx,
                )
                && let Some(op_sum) = setup_sum.operations.pop()
            {
                let sum = GenerateOpSummaryJson::from_toolpath_summary(
                    &setup.id,
                    &setup.name,
                    "ok",
                    op_sum,
                    Some(&tp),
                );
                generated_count += 1;
                warning_count += sum.summary.warnings.len();
                total_est_time_sec += sum.summary.total_est_time_sec;
                op_summaries.push(sum);
                setup_op_ids.push(op.id.clone());
                if args.emit_cl.is_some() {
                    cl_bundle.insert_operation(ClExportOperation {
                        setup_id: setup.id.clone(),
                        setup_name: setup.name.clone(),
                        op_id: op.id.clone(),
                        op_name: op.name.clone(),
                        op_kind: op.kind.label().to_string(),
                        toolpath: (*tp).clone(),
                    });
                }
            } else {
                let msg = cached_err.unwrap_or_else(|| {
                    let scope = format!("Setup '{}' -> Op '{}'", setup.name, op.name);
                    batch.errors.iter().find(|(s, _)| s == &scope).map_or_else(
                        || "toolpath generation produced no output".to_string(),
                        |(_, m)| m.clone(),
                    )
                });
                errors.push(GenerateErrorJson::new(
                    Some(setup.id.clone()),
                    Some(op.id.clone()),
                    format!("Setup '{}' -> Op '{}'", setup.name, op.name),
                    msg.clone(),
                ));
                op_summaries.push(GenerateOpSummaryJson::empty_with_status(
                    &setup.id,
                    &setup.name,
                    &op.id,
                    &op.name,
                    op.kind,
                    "error",
                    Some(msg),
                ));
            }
        }
        if !setup_op_ids.is_empty() {
            cl_bundle.setups.push(ClExportSetup {
                setup_id: setup.id.clone(),
                setup_name: setup.name.clone(),
                operation_ids: setup_op_ids,
            });
        }
    }

    // Include any batch errors from upstream dependencies that were not directly in `target_coords`
    for (scope, msg) in &batch.errors {
        if !errors
            .iter()
            .any(|e| &e.scope == scope && &e.message == msg)
        {
            errors.push(GenerateErrorJson::from_scope(scope.clone(), msg.clone()));
        }
    }

    let passed = errors.is_empty();
    let mut emitted_cl_path = None;
    if let Some(cl_path) = &args.emit_cl {
        if let Some(parent) = cl_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(cl_path, serde_json::to_string_pretty(&cl_bundle)?)?;
        emitted_cl_path = Some(cl_path.display().to_string());
    }

    let report = GenerateReportJson {
        project_name,
        passed,
        generated_count,
        cached_count: 0,
        error_count: errors.len(),
        warning_count,
        total_est_time_sec,
        emitted_cl_path: emitted_cl_path.clone(),
        operations: op_summaries,
        setup_summaries: Vec::new(),
        executed_op_ids: batch
            .generated
            .iter()
            .map(|(_, op_id, _)| op_id.clone())
            .collect(),
        errors,
    };

    if args.json {
        crate::cli_println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        crate::cli_println!(
            "=== ChipCutter Toolpath Generation: '{}' ===",
            report.project_name
        );
        for op in &report.operations {
            match op.status.as_str() {
                "ok" => {
                    let s = &op.summary;
                    let feed_str = if s.min_feed_mm_min > 0.0 && s.max_feed_mm_min > 0.0 {
                        if (s.max_feed_mm_min - s.min_feed_mm_min).abs() > 0.5 {
                            format!(
                                "feed={:.0}-{:.0} mm/min",
                                s.min_feed_mm_min, s.max_feed_mm_min
                            )
                        } else {
                            format!("feed={:.0} mm/min", s.min_feed_mm_min)
                        }
                    } else {
                        "feed=n/a".to_string()
                    };
                    crate::cli_println!(
                        "  [OK  ] {}/{} ({}): {} seg(s) ({} G0, {} G1, {} G2/G3, {} plunge, {} helix, {} drill) | {} | tabs={} | est={:.1}s",
                        op.setup_name,
                        s.op_name,
                        s.op_kind.label(),
                        s.segment_count,
                        s.rapid_move_count,
                        s.linear_move_count,
                        s.arc_move_count,
                        s.plunge_move_count,
                        op.helix_move_count,
                        s.drill_cycle_count,
                        feed_str,
                        s.tab_marker_count,
                        s.total_est_time_sec
                    );
                    for w in &s.warnings {
                        crate::cli_println!("         [WARN] {w}");
                    }
                }
                "suppressed" => {
                    crate::cli_println!(
                        "  [SKIP] {}/{} (suppressed)",
                        op.setup_name,
                        op.summary.op_name
                    );
                }
                _ => {
                    crate::cli_eprintln!(
                        "  [FAIL] {}/{}: {}",
                        op.setup_name,
                        op.summary.op_name,
                        op.error.as_deref().unwrap_or("generation error")
                    );
                }
            }
        }
        if let Some(path) = &emitted_cl_path {
            crate::cli_println!("Wrote CL-data bundle to {path}");
        }
        if passed {
            crate::cli_println!(
                "Generation PASSED ({} operation(s), {} warning(s), est={:.1}s).",
                report.generated_count,
                report.warning_count,
                report.total_est_time_sec
            );
        } else {
            crate::cli_eprintln!(
                "Generation FAILED ({} error(s), {} generated).",
                report.error_count,
                report.generated_count
            );
        }
    }

    Ok(if passed {
        CliExitCode::SUCCESS
    } else {
        CliExitCode::FAILURE
    })
}
