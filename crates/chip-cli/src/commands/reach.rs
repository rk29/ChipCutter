//! `chipcutter reach` — Minimum-Radius, Blocked Slot/Hole, & Flute/Stickout Reach Analysis CLI.

use std::path::PathBuf;

use chip_cam::{ReachIssueKind, ReachSeverity, analyze_machinability_reach};
use chip_tools::Tool;
use clap::Args;
use serde::Serialize;

use crate::{
    commands::{
        generate::{matches_op_filter, matches_setup_filter},
        load_primary_cad_for_project, load_project_or_chipz,
    },
    io::CliExitCode,
};

#[derive(Debug, Args)]
pub struct ReachArgs {
    /// Path to `.chip.toml` project file (or `.chipz` bundle).
    pub project: PathBuf,
    /// Optional Setup filter (Setup ID, Setup name, or 0-based index; defaults to first Setup).
    #[arg(long = "setup")]
    pub setup_filter: Option<String>,
    /// Tool ID, tool number (`1` or `T1`), or tool name to evaluate.
    #[arg(long = "tool", conflicts_with = "op_filter")]
    pub tool_filter: Option<String>,
    /// Operation ID or name whose assigned tool should be evaluated.
    #[arg(long = "op", conflicts_with = "tool_filter")]
    pub op_filter: Option<String>,
    /// Emit structured JSON reach analysis report to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Serialize)]
struct ReachFaceIssueJson {
    #[serde(skip_serializing_if = "Option::is_none")]
    face_id: Option<u32>,
    kind: String,
    severity: String,
    measured_value_mm: f64,
    limit_value_mm: f64,
    triangle_count: usize,
    detail: String,
}

#[derive(Debug, Serialize)]
struct ReachEdgeIssueJson {
    #[serde(skip_serializing_if = "Option::is_none")]
    edge_id: Option<u32>,
    kind: String,
    severity: String,
    measured_value_mm: f64,
    limit_value_mm: f64,
    segment_count: usize,
    detail: String,
}

#[derive(Debug, Serialize)]
struct ReachReportJson {
    project_name: String,
    setup_id: String,
    setup_name: String,
    tool_id: String,
    tool_number: u32,
    tool_name: String,
    tool_diameter_mm: f64,
    tool_flute_length_mm: f64,
    tool_effective_reach_mm: f64,
    tool_stickout_length_mm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    min_internal_radius_mm: Option<f64>,
    has_sharp_internal_corners: bool,
    max_feature_depth_mm: f64,
    amber_count: usize,
    crimson_count: usize,
    tight_corner_count: usize,
    narrow_slot_count: usize,
    flute_exceeded_count: usize,
    stickout_exceeded_count: usize,
    has_critical_issues: bool,
    face_issues: Vec<ReachFaceIssueJson>,
    edge_issues: Vec<ReachEdgeIssueJson>,
}

fn kind_slug(k: ReachIssueKind) -> &'static str {
    match k {
        ReachIssueKind::TightCorner => "tight_corner",
        ReachIssueKind::NarrowSlotBlocked => "narrow_slot_blocked",
        ReachIssueKind::ExceedsFluteLength => "exceeds_flute_length",
        ReachIssueKind::ExceedsStickout => "exceeds_stickout",
    }
}

fn severity_slug(s: ReachSeverity) -> &'static str {
    match s {
        ReachSeverity::Warning => "warning",
        ReachSeverity::Critical => "critical",
    }
}

pub(crate) fn find_tool_by_filter<'a>(tools: &'a [Tool], filter: &str) -> Option<&'a Tool> {
    let f = filter.trim();
    if let Some(t) = tools.iter().find(|t| t.id.0.eq_ignore_ascii_case(f)) {
        return Some(t);
    }
    let num_str = f
        .strip_prefix('T')
        .or_else(|| f.strip_prefix('t'))
        .unwrap_or(f);
    if let Ok(num) = num_str.parse::<u32>()
        && let Some(t) = tools.iter().find(|t| t.tool_number == num)
    {
        return Some(t);
    }
    tools.iter().find(|t| t.name.eq_ignore_ascii_case(f))
}

#[inline(never)]
pub fn run_reach(args: ReachArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&args.project)?;
    let proj_doc = loaded.proj;
    let cad_doc = load_primary_cad_for_project(&proj_doc, loaded.dir.as_deref())?;

    if proj_doc.setups.is_empty() {
        return Err("Project has no Setups to analyze".into());
    }
    let setup_idx = if let Some(sf) = args.setup_filter.as_deref() {
        proj_doc
            .setups
            .iter()
            .enumerate()
            .find(|(idx, s)| matches_setup_filter(*idx, &s.id, &s.name, sf))
            .map(|(idx, _)| idx)
            .ok_or_else(|| format!("No Setup matched filter '{sf}'"))?
    } else {
        0
    };
    let setup = &proj_doc.setups[setup_idx];
    let resolved_setup =
        setup.resolve_with_sketches(&cad_doc, &proj_doc.sketches, proj_doc.display_units)?;

    let tool: &Tool = if let Some(tf) = args.tool_filter.as_deref() {
        find_tool_by_filter(&proj_doc.tools, tf)
            .ok_or_else(|| format!("No tool matched filter '{tf}' in project"))?
    } else if let Some(of) = args.op_filter.as_deref() {
        let op = setup
            .operations
            .iter()
            .find(|o| matches_op_filter(&o.id, &o.name, of))
            .ok_or_else(|| {
                format!(
                    "No operation matched filter '{of}' in Setup '{}'",
                    setup.name
                )
            })?;
        let tid = op
            .tool_id
            .as_ref()
            .ok_or_else(|| format!("Operation '{}' has no assigned tool", op.name))?;
        proj_doc
            .tools
            .iter()
            .find(|t| &t.id == tid)
            .ok_or_else(|| format!("Tool '{}' referenced by '{}' not found", tid.0, op.name))?
    } else {
        setup
            .operations
            .iter()
            .filter(|o| !o.suppressed)
            .find_map(|o| {
                o.tool_id
                    .as_ref()
                    .and_then(|tid| proj_doc.tools.iter().find(|t| &t.id == tid))
            })
            .or_else(|| proj_doc.tools.first())
            .ok_or("Project has no tools available for reach analysis")?
    };

    let res =
        analyze_machinability_reach(&cad_doc, &proj_doc.sketches, setup, &resolved_setup, tool);

    let report = ReachReportJson {
        project_name: proj_doc.project_name.clone(),
        setup_id: setup.id.clone(),
        setup_name: setup.name.clone(),
        tool_id: tool.id.0.clone(),
        tool_number: tool.tool_number,
        tool_name: res.tool_name,
        tool_diameter_mm: res.tool_diameter_mm,
        tool_flute_length_mm: res.tool_flute_length_mm,
        tool_effective_reach_mm: res.tool_effective_reach_mm,
        tool_stickout_length_mm: res.tool_stickout_length_mm,
        min_internal_radius_mm: res.min_internal_radius_mm,
        has_sharp_internal_corners: res.has_sharp_internal_corners,
        max_feature_depth_mm: res.max_feature_depth_mm,
        amber_count: res.amber_count,
        crimson_count: res.crimson_count,
        tight_corner_count: res.tight_corner_count,
        narrow_slot_count: res.narrow_slot_count,
        flute_exceeded_count: res.flute_exceeded_count,
        stickout_exceeded_count: res.stickout_exceeded_count,
        has_critical_issues: res.crimson_count > 0,
        face_issues: res
            .highlight_faces
            .into_iter()
            .map(|f| ReachFaceIssueJson {
                face_id: f.face_id.map(|id| id.0),
                kind: kind_slug(f.kind).to_string(),
                severity: severity_slug(f.severity).to_string(),
                measured_value_mm: f.measured_value_mm,
                limit_value_mm: f.limit_value_mm,
                triangle_count: f.triangles_world.len(),
                detail: f.detail,
            })
            .collect(),
        edge_issues: res
            .highlight_edges
            .into_iter()
            .map(|e| ReachEdgeIssueJson {
                edge_id: e.edge_id.map(|id| id.0),
                kind: kind_slug(e.kind).to_string(),
                severity: severity_slug(e.severity).to_string(),
                measured_value_mm: e.measured_value_mm,
                limit_value_mm: e.limit_value_mm,
                segment_count: e.segments_world.len(),
                detail: e.detail,
            })
            .collect(),
    };

    if args.json {
        crate::cli_println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        crate::cli_println!(
            "=== ChipCutter Reach Analysis: '{}' / {} ===",
            report.project_name,
            report.setup_name
        );
        crate::cli_println!(
            "Tool: T{} {} (Ø{:.3} mm | LOC {:.2} mm | Reach {:.2} mm | Stickout {:.2} mm)",
            report.tool_number,
            report.tool_name,
            report.tool_diameter_mm,
            report.tool_flute_length_mm,
            report.tool_effective_reach_mm,
            report.tool_stickout_length_mm
        );
        crate::cli_println!(
            "Features: min_internal_r={} | sharp_corners={} | max_depth={:.2} mm",
            report
                .min_internal_radius_mm
                .map_or_else(|| "n/a".to_string(), |r| format!("{r:.3} mm")),
            if report.has_sharp_internal_corners {
                "yes"
            } else {
                "no"
            },
            report.max_feature_depth_mm
        );
        crate::cli_println!(
            "Summary: {} critical (crimson), {} warning (amber) | tight_corners={} | blocked={} | exceeds_loc={} | exceeds_stickout={}",
            report.crimson_count,
            report.amber_count,
            report.tight_corner_count,
            report.narrow_slot_count,
            report.flute_exceeded_count,
            report.stickout_exceeded_count
        );
        for f in &report.face_issues {
            crate::cli_println!(
                "  [{:<8}] Face {:?} ({}): {}",
                f.severity.to_ascii_uppercase(),
                f.face_id,
                f.kind,
                f.detail
            );
        }
        for e in &report.edge_issues {
            crate::cli_println!(
                "  [{:<8}] Edge {:?} ({}): {}",
                e.severity.to_ascii_uppercase(),
                e.edge_id,
                e.kind,
                e.detail
            );
        }
    }

    Ok(CliExitCode::SUCCESS)
}
