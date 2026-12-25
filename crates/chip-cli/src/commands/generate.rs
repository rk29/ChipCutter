//! `chipcutter generate` — headless parallel DAG toolpath generation & structured CL-data export.

use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
};

use chip_cam::{
    GeneratedToolpath, MotionRole, SegmentMotion3D, TabMarker3D, ToolpathSummaryReport,
};
use chip_project::{
    ProjectDocument, ProjectQuery, ProjectSession, QueryContext, QueryOutcome, ToolpathCache,
    compute_operation_input_hash, generate_project_blocking_with_parts,
    resolve_upstream_rest_op_indices,
};
use clap::Args;
use serde::{Deserialize, Serialize};

use crate::{
    commands::{load_project_or_chipz, load_project_part_cads},
    io::CliExitCode,
};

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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenerateOpSummaryJson {
    pub setup_id: String,
    pub setup_name: String,
    pub op_id: String,
    pub op_name: String,
    pub op_kind: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
    pub segment_count: usize,
    pub rapid_count: usize,
    pub linear_count: usize,
    pub arc_count: usize,
    pub plunge_count: usize,
    pub helix_count: usize,
    pub drill_cycle_count: usize,
    pub pass_count: usize,
    pub cutting_distance_mm: f64,
    pub rapid_distance_mm: f64,
    pub est_time_sec: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_feed_mm_min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_feed_mm_min: Option<f64>,
    pub tab_marker_count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tab_markers_wcs: Vec<TabMarker3D>,
    pub rapid_lifts_inserted: usize,
    pub max_lifted_z_wcs: f64,
    pub has_clearing_stage: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds_min_wcs: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds_max_wcs: Option<[f64; 3]>,
    #[serde(default)]
    pub ramp_count: usize,
    #[serde(default)]
    pub lead_in_count: usize,
    #[serde(default)]
    pub cut_count: usize,
    #[serde(default)]
    pub finish_cut_count: usize,
    #[serde(default)]
    pub lead_out_count: usize,
    #[serde(default)]
    pub tab_ramp_count: usize,
    #[serde(default)]
    pub link_transition_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenerateErrorJson {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op_id: Option<String>,
    pub scope: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenerateReportJson {
    pub project_name: String,
    pub passed: bool,
    pub generated_count: usize,
    pub error_count: usize,
    pub warning_count: usize,
    pub total_est_time_sec: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emitted_cl_path: Option<String>,
    pub operations: Vec<GenerateOpSummaryJson>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<GenerateErrorJson>,
}

/// Structured CL-data export written by `chipcutter generate --emit-cl <path>`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClExportBundle {
    pub schema_version: u32,
    pub project_name: String,
    pub setups: Vec<ClExportSetup>,
    pub operations: BTreeMap<String, ClExportOperation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClExportSetup {
    pub setup_id: String,
    pub setup_name: String,
    pub operation_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClExportOperation {
    pub setup_id: String,
    pub setup_name: String,
    pub op_id: String,
    pub op_name: String,
    pub op_kind: String,
    pub toolpath: GeneratedToolpath,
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
        let rep = GenerateReportJson {
            project_name: project_name.to_string(),
            passed: false,
            generated_count: 0,
            error_count: 1,
            warning_count: 0,
            total_est_time_sec: 0.0,
            emitted_cl_path: None,
            operations: Vec::new(),
            errors: vec![GenerateErrorJson {
                setup_id: None,
                op_id: None,
                scope: scope.to_string(),
                message,
            }],
        };
        crate::cli_println!("{}", serde_json::to_string_pretty(&rep)?);
    } else {
        crate::cli_eprintln!("error ({scope}): {message}");
    }
    Ok(CliExitCode::FAILURE)
}

fn collect_required_coords(
    proj_doc: &ProjectDocument,
    target_coords: &HashSet<(usize, usize)>,
) -> HashSet<(usize, usize)> {
    let mut required = target_coords.clone();
    let mut visited_setups: HashSet<usize> = HashSet::new();
    let mut setup_stack: Vec<usize> = target_coords.iter().map(|&(s, _)| s).collect();

    // Add transitive carryover source setups (all non-suppressed ops in upstream setups)
    while let Some(s_idx) = setup_stack.pop() {
        if !visited_setups.insert(s_idx) {
            continue;
        }
        if let Some(ref src_id) = proj_doc.setups[s_idx].carryover_from_setup_id
            && let Some(src_idx) = proj_doc.setups[..s_idx]
                .iter()
                .position(|s| &s.id == src_id)
        {
            for (o_idx, op) in proj_doc.setups[src_idx].operations.iter().enumerate() {
                if !op.suppressed {
                    required.insert((src_idx, o_idx));
                }
            }
            setup_stack.push(src_idx);
        }
    }

    // Add transitive in-setup upstream rest machining ops
    let mut op_stack: Vec<(usize, usize)> = required.iter().copied().collect();
    while let Some((s_idx, o_idx)) = op_stack.pop() {
        let upstreams = resolve_upstream_rest_op_indices(&proj_doc.setups[s_idx], o_idx);
        for u_idx in upstreams {
            if required.insert((s_idx, u_idx)) {
                op_stack.push((s_idx, u_idx));
            }
        }
    }

    required
}

fn build_op_summary_from_query(
    setup_id: &str,
    setup_name: &str,
    sum: ToolpathSummaryReport,
    tp: &GeneratedToolpath,
) -> GenerateOpSummaryJson {
    let helix_count = tp
        .segments_wcs
        .iter()
        .filter(|seg| {
            matches!(
                seg.motion,
                SegmentMotion3D::Arc { role, .. }
                    if (seg.end_wcs.z - seg.start_wcs.z).abs() > 1e-6 || role == MotionRole::Ramp
            )
        })
        .count();
    let min_feed_mm_min = (sum.min_feed_mm_min > 0.0).then_some(sum.min_feed_mm_min);
    let max_feed_mm_min = (sum.max_feed_mm_min > 0.0).then_some(sum.max_feed_mm_min);

    GenerateOpSummaryJson {
        setup_id: setup_id.to_string(),
        setup_name: setup_name.to_string(),
        op_id: sum.op_id,
        op_name: sum.op_name,
        op_kind: sum.op_kind.label().to_string(),
        status: "ok".to_string(),
        error: None,
        warnings: sum.warnings,
        segment_count: sum.segment_count,
        rapid_count: sum.rapid_move_count,
        linear_count: sum.linear_move_count,
        arc_count: sum.arc_move_count,
        plunge_count: sum.plunge_move_count,
        helix_count,
        drill_cycle_count: sum.drill_cycle_count,
        pass_count: sum.pass_count,
        cutting_distance_mm: sum.cutting_distance_mm,
        rapid_distance_mm: sum.rapid_distance_mm,
        est_time_sec: sum.total_est_time_sec,
        min_feed_mm_min,
        max_feed_mm_min,
        tab_marker_count: sum.tab_marker_count,
        tab_markers_wcs: sum.tab_markers_wcs,
        rapid_lifts_inserted: sum.rapid_lifts_inserted,
        max_lifted_z_wcs: sum.max_lifted_z_wcs,
        has_clearing_stage: tp.clearing_stage.is_some(),
        bounds_min_wcs: Some(sum.bounds_min_wcs),
        bounds_max_wcs: Some(sum.bounds_max_wcs),
        ramp_count: sum.ramp_move_count,
        lead_in_count: sum.lead_in_move_count,
        cut_count: sum.cut_move_count,
        finish_cut_count: sum.finish_cut_move_count,
        lead_out_count: sum.lead_out_move_count,
        tab_ramp_count: sum.tab_ramp_move_count,
        link_transition_count: sum.link_transition_move_count,
    }
}

fn empty_op_summary(
    setup_id: &str,
    setup_name: &str,
    op_id: &str,
    op_name: &str,
    op_kind: &str,
    status: &str,
    error: Option<String>,
) -> GenerateOpSummaryJson {
    GenerateOpSummaryJson {
        setup_id: setup_id.to_string(),
        setup_name: setup_name.to_string(),
        op_id: op_id.to_string(),
        op_name: op_name.to_string(),
        op_kind: op_kind.to_string(),
        status: status.to_string(),
        error,
        warnings: Vec::new(),
        segment_count: 0,
        rapid_count: 0,
        linear_count: 0,
        arc_count: 0,
        plunge_count: 0,
        helix_count: 0,
        drill_cycle_count: 0,
        pass_count: 0,
        cutting_distance_mm: 0.0,
        rapid_distance_mm: 0.0,
        est_time_sec: 0.0,
        min_feed_mm_min: None,
        max_feed_mm_min: None,
        tab_marker_count: 0,
        tab_markers_wcs: Vec::new(),
        rapid_lifts_inserted: 0,
        max_lifted_z_wcs: 0.0,
        has_clearing_stage: false,
        bounds_min_wcs: None,
        bounds_max_wcs: None,
        ramp_count: 0,
        lead_in_count: 0,
        cut_count: 0,
        finish_cut_count: 0,
        lead_out_count: 0,
        tab_ramp_count: 0,
        link_transition_count: 0,
    }
}

#[inline(never)]
pub fn run_generate(args: GenerateArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = match load_project_or_chipz(&args.project) {
        Ok(l) => l,
        Err(err) => {
            return emit_generate_error(
                args.project
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("project"),
                "Project Load",
                err.to_string(),
                args.json,
            );
        }
    };
    let mut proj_doc = loaded.proj;
    let proj_dir = loaded.dir.as_deref();
    let part_cads = match load_project_part_cads(&proj_doc, proj_dir) {
        Ok(docs) => docs,
        Err(err) => {
            return emit_generate_error(
                &proj_doc.project_name,
                "CAD Load",
                err.to_string(),
                args.json,
            );
        }
    };

    let has_filter = args.setup_filter.is_some() || args.op_filter.is_some();
    let mut target_coords: HashSet<(usize, usize)> = HashSet::new();
    let mut matched_setup = false;

    for (s_idx, setup) in proj_doc.setups.iter().enumerate() {
        if let Some(sf) = args.setup_filter.as_deref()
            && !matches_setup_filter(s_idx, &setup.id, &setup.name, sf)
        {
            continue;
        }
        matched_setup = true;
        for (o_idx, op) in setup.operations.iter().enumerate() {
            if let Some(of) = args.op_filter.as_deref()
                && !matches_op_filter(&op.id, &op.name, of)
            {
                continue;
            }
            target_coords.insert((s_idx, o_idx));
        }
    }

    if args.setup_filter.is_some() && !matched_setup {
        return emit_generate_error(
            &proj_doc.project_name,
            "Setup Filter",
            format!("No Setup matched filter {:?}.", args.setup_filter),
            args.json,
        );
    }
    if args.op_filter.is_some() && target_coords.is_empty() {
        return emit_generate_error(
            &proj_doc.project_name,
            "Operation Filter",
            format!("No Operation matched filter {:?}.", args.op_filter),
            args.json,
        );
    }

    // Track original suppressed state and temporarily suppress out-of-scope non-dependency ops
    let mut orig_suppressed: Vec<Vec<bool>> = proj_doc
        .setups
        .iter()
        .map(|s| s.operations.iter().map(|o| o.suppressed).collect())
        .collect();

    if has_filter {
        let non_suppressed_targets: HashSet<(usize, usize)> = target_coords
            .iter()
            .copied()
            .filter(|&(s, o)| !orig_suppressed[s][o])
            .collect();
        let required = collect_required_coords(&proj_doc, &non_suppressed_targets);
        for (s_idx, setup) in proj_doc.setups.iter_mut().enumerate() {
            for (o_idx, op) in setup.operations.iter_mut().enumerate() {
                if !required.contains(&(s_idx, o_idx)) {
                    op.suppressed = true;
                }
            }
        }
    }

    let mut cache = ToolpathCache::new(256);
    let batch =
        generate_project_blocking_with_parts(&mut proj_doc, &part_cads, proj_dir, &mut cache, 1);

    // Restore original suppressed flags for reporting
    for (s_idx, setup) in proj_doc.setups.iter_mut().enumerate() {
        for (o_idx, op) in setup.operations.iter_mut().enumerate() {
            op.suppressed = orig_suppressed[s_idx][o_idx];
        }
    }
    orig_suppressed.clear();

    let project_name = proj_doc.project_name.clone();
    let session = ProjectSession::new(proj_doc);
    let qctx = QueryContext::empty()
        .with_cad_docs(&part_cads)
        .with_toolpath_cache(&cache, 1);

    let mut op_summaries = Vec::new();
    let mut errors: Vec<GenerateErrorJson> = Vec::new();
    let mut cl_setups: Vec<ClExportSetup> = Vec::new();
    let mut cl_ops: BTreeMap<String, ClExportOperation> = BTreeMap::new();
    let mut generated_count = 0usize;
    let mut warning_count = 0usize;
    let mut total_est_time_sec = 0.0_f64;

    for (s_idx, setup) in session.doc().setups.iter().enumerate() {
        let mut setup_op_ids = Vec::new();
        for (o_idx, op) in setup.operations.iter().enumerate() {
            if has_filter && !target_coords.contains(&(s_idx, o_idx)) {
                continue;
            }
            if op.suppressed {
                op_summaries.push(empty_op_summary(
                    &setup.id,
                    &setup.name,
                    &op.id,
                    &op.name,
                    op.kind.label(),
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
                let sum = build_op_summary_from_query(&setup.id, &setup.name, op_sum, &tp);
                generated_count += 1;
                warning_count += sum.warnings.len();
                total_est_time_sec += sum.est_time_sec;
                op_summaries.push(sum);
                setup_op_ids.push(op.id.clone());
                if args.emit_cl.is_some() {
                    cl_ops.insert(
                        op.id.clone(),
                        ClExportOperation {
                            setup_id: setup.id.clone(),
                            setup_name: setup.name.clone(),
                            op_id: op.id.clone(),
                            op_name: op.name.clone(),
                            op_kind: op.kind.label().to_string(),
                            toolpath: (*tp).clone(),
                        },
                    );
                }
            } else {
                let msg = cached_err.unwrap_or_else(|| {
                    let scope = format!("Setup '{}' -> Op '{}'", setup.name, op.name);
                    batch.errors.iter().find(|(s, _)| s == &scope).map_or_else(
                        || "toolpath generation produced no output".to_string(),
                        |(_, m)| m.clone(),
                    )
                });
                errors.push(GenerateErrorJson {
                    setup_id: Some(setup.id.clone()),
                    op_id: Some(op.id.clone()),
                    scope: format!("Setup '{}' -> Op '{}'", setup.name, op.name),
                    message: msg.clone(),
                });
                op_summaries.push(empty_op_summary(
                    &setup.id,
                    &setup.name,
                    &op.id,
                    &op.name,
                    op.kind.label(),
                    "error",
                    Some(msg),
                ));
            }
        }
        if !setup_op_ids.is_empty() {
            cl_setups.push(ClExportSetup {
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
            errors.push(GenerateErrorJson {
                setup_id: None,
                op_id: None,
                scope: scope.clone(),
                message: msg.clone(),
            });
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
        let bundle = ClExportBundle {
            schema_version: 1,
            project_name: project_name.clone(),
            setups: cl_setups,
            operations: cl_ops,
        };
        std::fs::write(cl_path, serde_json::to_string_pretty(&bundle)?)?;
        emitted_cl_path = Some(cl_path.display().to_string());
    }

    let report = GenerateReportJson {
        project_name,
        passed,
        generated_count,
        error_count: errors.len(),
        warning_count,
        total_est_time_sec,
        emitted_cl_path: emitted_cl_path.clone(),
        operations: op_summaries,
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
                    let feed_str = match (op.min_feed_mm_min, op.max_feed_mm_min) {
                        (Some(lo), Some(hi)) if (hi - lo).abs() > 0.5 => {
                            format!("feed={lo:.0}-{hi:.0} mm/min")
                        }
                        (Some(lo), _) => format!("feed={lo:.0} mm/min"),
                        _ => "feed=n/a".to_string(),
                    };
                    crate::cli_println!(
                        "  [OK  ] {}/{} ({}): {} seg(s) ({} G0, {} G1, {} G2/G3, {} plunge, {} helix, {} drill) | {} | tabs={} | est={:.1}s",
                        op.setup_name,
                        op.op_name,
                        op.op_kind,
                        op.segment_count,
                        op.rapid_count,
                        op.linear_count,
                        op.arc_count,
                        op.plunge_count,
                        op.helix_count,
                        op.drill_cycle_count,
                        feed_str,
                        op.tab_marker_count,
                        op.est_time_sec
                    );
                    for w in &op.warnings {
                        crate::cli_println!("         [WARN] {w}");
                    }
                }
                "suppressed" => {
                    crate::cli_println!("  [SKIP] {}/{} (suppressed)", op.setup_name, op.op_name);
                }
                _ => {
                    crate::cli_eprintln!(
                        "  [FAIL] {}/{}: {}",
                        op.setup_name,
                        op.op_name,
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
