//! `chipcutter advisor` — Cutting-physics machinability advisor (`check` & `fix`).

use std::path::PathBuf;

use chip_cam::MachinabilitySeverity;
use chip_machines::{
    builtin_generic_machine, resolve_machine_definition, resolve_machine_definition_cli_override,
};
use chip_project::{
    CommandError, CommandOutcome, ProjectCommand, ProjectMachinabilityReport, ProjectSession,
    analyze_project_machinability,
};
use clap::{Args, Subcommand};
use serde::Serialize;

use crate::{
    commands::{
        generate::{matches_op_filter, matches_setup_filter},
        load_project_or_chipz, load_setup_cad_doc,
    },
    io::CliExitCode,
};

#[derive(Debug, Subcommand)]
pub enum AdvisorCommands {
    /// Evaluate cutting physics (spindle load, MRR, deflection, chip thinning, helical hazards).
    Check(Box<AdvisorCheckArgs>),
    /// Apply recommended MachinabilityFix actions and write the updated `.chip.toml`.
    Fix(Box<AdvisorFixArgs>),
}

#[derive(Debug, Args)]
pub struct AdvisorCheckArgs {
    /// Path to `.chip.toml` project file (or `.chipz` bundle).
    pub project: PathBuf,
    /// Optional target machine ID or `.machine.toml` path override.
    #[arg(long)]
    pub machine: Option<String>,
    /// Optional Setup filter (Setup ID, Setup name, or 0-based index).
    #[arg(long = "setup")]
    pub setup_filter: Option<String>,
    /// Optional Operation filter (Operation ID or Operation name).
    #[arg(long = "op")]
    pub op_filter: Option<String>,
    /// Exit non-zero if any Critical machinability finding is detected.
    #[arg(long)]
    pub strict: bool,
    /// Emit structured JSON `ProjectMachinabilityReport` to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct AdvisorFixArgs {
    /// Path to `.chip.toml` project file (or `.chipz` bundle when `-o` is specified).
    pub project: PathBuf,
    /// Optional target machine ID or `.machine.toml` path override.
    #[arg(long)]
    pub machine: Option<String>,
    /// Optional Setup filter (Setup ID, Setup name, or 0-based index).
    #[arg(long = "setup")]
    pub setup_filter: Option<String>,
    /// Optional Operation filter (Operation ID or Operation name).
    #[arg(long = "op")]
    pub op_filter: Option<String>,
    /// Apply all recommended fixes across matching operations (including Warning/Info findings).
    #[arg(long)]
    pub all: bool,
    /// Output `.chip.toml` path (overwrites `project` in-place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Emit structured JSON fix summary to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Serialize)]
struct AppliedFixRecordJson {
    setup_id: String,
    setup_name: String,
    op_id: String,
    op_name: String,
    finding_title: String,
    finding_severity: MachinabilitySeverity,
    fix_label: String,
}

#[derive(Debug, Serialize)]
struct AdvisorFixReportJson {
    project_name: String,
    output_path: String,
    applied_count: usize,
    before_critical_count: usize,
    before_warning_count: usize,
    after_critical_count: usize,
    after_warning_count: usize,
    applied_fixes: Vec<AppliedFixRecordJson>,
    invalidated_op_ids: Vec<String>,
    after_report: ProjectMachinabilityReport,
}

fn filter_machinability_report(
    mut report: ProjectMachinabilityReport,
    setup_filter: Option<&str>,
    op_filter: Option<&str>,
) -> Result<ProjectMachinabilityReport, Box<dyn std::error::Error>> {
    if setup_filter.is_none() && op_filter.is_none() {
        return Ok(report);
    }

    let mut filtered_setups = Vec::new();
    let mut matched_setup = false;
    let mut matched_op = false;

    for (s_idx, mut setup) in report.setups.into_iter().enumerate() {
        if let Some(sf) = setup_filter
            && !matches_setup_filter(s_idx, &setup.setup_id, &setup.setup_name, sf)
        {
            continue;
        }
        matched_setup = true;
        if let Some(of) = op_filter {
            setup
                .operations
                .retain(|op| matches_op_filter(&op.op_id, &op.op_name, of));
            if setup.operations.is_empty() {
                continue;
            }
            matched_op = true;
        }
        let mut s_sev = MachinabilitySeverity::Ok;
        let mut s_crit = 0usize;
        let mut s_warn = 0usize;
        let mut s_info = 0usize;
        for op in &setup.operations {
            if op.suppressed {
                continue;
            }
            s_sev = s_sev.max(op.severity);
            for f in &op.findings {
                match f.severity {
                    MachinabilitySeverity::Critical => s_crit += 1,
                    MachinabilitySeverity::Warning => s_warn += 1,
                    MachinabilitySeverity::Info => s_info += 1,
                    MachinabilitySeverity::Ok => {}
                }
            }
        }
        setup.severity = s_sev;
        setup.critical_count = s_crit;
        setup.warning_count = s_warn;
        setup.info_count = s_info;
        filtered_setups.push(setup);
    }

    if setup_filter.is_some() && !matched_setup {
        return Err(format!("No Setup matched filter {setup_filter:?}").into());
    }
    if op_filter.is_some() && !matched_op {
        return Err(format!("No Operation matched filter {op_filter:?}").into());
    }

    let mut sev = MachinabilitySeverity::Ok;
    let mut crit = 0usize;
    let mut warn = 0usize;
    let mut info = 0usize;
    for s in &filtered_setups {
        sev = sev.max(s.severity);
        crit += s.critical_count;
        warn += s.warning_count;
        info += s.info_count;
    }
    report.setups = filtered_setups;
    report.severity = sev;
    report.critical_count = crit;
    report.warning_count = warn;
    report.info_count = info;
    Ok(report)
}

#[inline(never)]
pub fn run_advisor_check(
    args: AdvisorCheckArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&args.project)?;
    let proj_doc = loaded.proj;
    let proj_dir = loaded.dir.as_deref();
    let loaded_cad = load_setup_cad_doc(&proj_doc, 0, proj_dir).ok();

    let machine = match args.machine.as_deref() {
        Some(mid) => resolve_machine_definition_cli_override(mid, proj_dir)?,
        None => resolve_machine_definition(proj_doc.effective_machine_id(), proj_dir)
            .unwrap_or_else(|_| builtin_generic_machine()),
    };

    let full_report = analyze_project_machinability(&proj_doc, &machine, loaded_cad.as_ref());
    let report = filter_machinability_report(
        full_report,
        args.setup_filter.as_deref(),
        args.op_filter.as_deref(),
    )?;

    let strict_failed = args.strict
        && (report.severity == MachinabilitySeverity::Critical || report.critical_count > 0);

    if args.json {
        crate::cli_println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        crate::cli_println!(
            "=== Machinability Advisor: '{}' (Material: {} | Machine: {}) ===",
            report.project_name,
            report.material_name,
            report.machine_name
        );
        for s in &report.setups {
            for op in &s.operations {
                if op.suppressed {
                    continue;
                }
                if let Some(m) = op.metrics {
                    let load_str = m
                        .spindle_load_pct
                        .map_or_else(|| "n/a".to_string(), |p| format!("{p:.0}%"));
                    let sf_str = if m.deflection.bending_safety_factor.is_finite() {
                        format!("{:.2}", m.deflection.bending_safety_factor)
                    } else {
                        "inf".to_string()
                    };
                    crate::cli_println!(
                        "  [{:<8}] {}/{}: MRR={:.2} cm^3/min | Load={} ({:.1}W) | Defl={:.1}um | SF={} | h_max={:.4}mm",
                        op.severity.label(),
                        s.setup_name,
                        op.op_name,
                        m.mrr_cm3_min,
                        load_str,
                        m.cutting_power_watts,
                        m.deflection.tip_deflection_um,
                        sf_str,
                        m.effective_chip_thickness_mm
                    );
                }
                for f in &op.findings {
                    let fix_note = f
                        .suggested_fix
                        .as_ref()
                        .map(|fx| format!(" -> Fix: {}", fx.label()))
                        .unwrap_or_default();
                    crate::cli_println!(
                        "             [{}] {}: {}{}",
                        f.severity.label(),
                        f.title,
                        f.detail,
                        fix_note
                    );
                }
            }
        }
        crate::cli_println!(
            "Advisor summary: {} critical, {} warning(s), {} info (overall: {}).",
            report.critical_count,
            report.warning_count,
            report.info_count,
            report.severity.label()
        );
        if strict_failed {
            crate::cli_eprintln!(
                "Advisor FAILED (--strict: {} critical finding(s)).",
                report.critical_count
            );
        }
    }

    Ok(if strict_failed {
        CliExitCode::FAILURE
    } else {
        CliExitCode::SUCCESS
    })
}

#[inline(never)]
pub fn run_advisor_fix(args: AdvisorFixArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&args.project)?;
    let mut session = ProjectSession::new(loaded.proj);
    let proj_dir = loaded.dir.as_deref();
    let loaded_cad = load_setup_cad_doc(session.doc(), 0, proj_dir).ok();

    let dest_path = match args.output {
        Some(out) => out,
        None => {
            if chip_project::is_chipz_path(&args.project) {
                return Err(
                    "Input is a .chipz archive; pass `-o <out.chip.toml>` to write the fixed project."
                        .into(),
                );
            }
            args.project.clone()
        }
    };

    let machine = match args.machine.as_deref() {
        Some(mid) => resolve_machine_definition_cli_override(mid, proj_dir)?,
        None => resolve_machine_definition(session.doc().effective_machine_id(), proj_dir)
            .unwrap_or_else(|_| builtin_generic_machine()),
    };

    let before_full = analyze_project_machinability(session.doc(), &machine, loaded_cad.as_ref());
    let before = filter_machinability_report(
        before_full,
        args.setup_filter.as_deref(),
        args.op_filter.as_deref(),
    )?;

    let mut applied_fixes = Vec::new();
    let mut invalidated_op_ids = Vec::new();
    let apply_non_critical = args.all || args.op_filter.is_some();

    // Converge across up to 4 fix-and-reanalyze passes, applying at most one fix per operation per
    // pass so interacting recommendations (e.g., RPM clamping vs. stepdown reduction) never overwrite
    // a tighter limit with stale pre-fix values.
    let mut current_report = before.clone();
    for _pass in 0..4 {
        let mut applied_in_pass = 0usize;
        for setup_rep in &current_report.setups {
            let Some(setup_idx) = session
                .doc()
                .setups
                .iter()
                .position(|s| s.id == setup_rep.setup_id)
            else {
                continue;
            };
            for op_rep in &setup_rep.operations {
                if op_rep.suppressed {
                    continue;
                }
                let Some(op_idx) = session.doc().setups[setup_idx]
                    .operations
                    .iter()
                    .position(|o| o.id == op_rep.op_id)
                else {
                    continue;
                };
                if let Some(finding) = op_rep.findings.iter().find(|f| {
                    (apply_non_critical || f.severity == MachinabilitySeverity::Critical)
                        && f.suggested_fix.is_some()
                }) && let Some(ref fix) = finding.suggested_fix
                {
                    match session.execute(ProjectCommand::ApplyMachinabilityFix {
                        setup_idx,
                        op_idx,
                        fix: fix.clone(),
                    }) {
                        Ok(CommandOutcome::MachinabilityFixApplied {
                            applied: true,
                            fix_label,
                            invalidated_op_ids: inv,
                            ..
                        }) => {
                            applied_in_pass += 1;
                            for id in inv {
                                if !invalidated_op_ids.contains(&id) {
                                    invalidated_op_ids.push(id);
                                }
                            }
                            applied_fixes.push(AppliedFixRecordJson {
                                setup_id: setup_rep.setup_id.clone(),
                                setup_name: setup_rep.setup_name.clone(),
                                op_id: op_rep.op_id.clone(),
                                op_name: op_rep.op_name.clone(),
                                finding_title: finding.title.clone(),
                                finding_severity: finding.severity,
                                fix_label,
                            });
                        }
                        Ok(_) | Err(CommandError::OperationSuppressed { .. }) => {}
                        Err(e) => return Err(e.into()),
                    }
                }
            }
        }
        if applied_in_pass == 0 {
            break;
        }
        let next_full = analyze_project_machinability(session.doc(), &machine, loaded_cad.as_ref());
        current_report = filter_machinability_report(
            next_full,
            args.setup_filter.as_deref(),
            args.op_filter.as_deref(),
        )?;
    }

    let proj_doc = session.into_document();
    if let Some(parent) = dest_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    proj_doc.save_to_path(&dest_path)?;

    let after = current_report;

    let report = AdvisorFixReportJson {
        project_name: proj_doc.project_name.clone(),
        output_path: dest_path.display().to_string(),
        applied_count: applied_fixes.len(),
        before_critical_count: before.critical_count,
        before_warning_count: before.warning_count,
        after_critical_count: after.critical_count,
        after_warning_count: after.warning_count,
        applied_fixes,
        invalidated_op_ids,
        after_report: after,
    };

    if args.json {
        crate::cli_println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        crate::cli_println!(
            "=== Machinability Advisor Fix: '{}' ===",
            report.project_name
        );
        for rec in &report.applied_fixes {
            crate::cli_println!(
                "  [FIXED] {}/{} ({}): {}",
                rec.setup_name,
                rec.op_name,
                rec.finding_title,
                rec.fix_label
            );
        }
        crate::cli_println!(
            "Applied {} fix(es): critical {} -> {}, warnings {} -> {}. Saved to {}",
            report.applied_count,
            report.before_critical_count,
            report.after_critical_count,
            report.before_warning_count,
            report.after_warning_count,
            report.output_path
        );
    }

    Ok(CliExitCode::SUCCESS)
}
