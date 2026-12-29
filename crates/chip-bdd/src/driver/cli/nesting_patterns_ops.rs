//! Phase 47 (`p47-m6`) `CliDriver` implementations exercising the real `chipcutter` CLI
//! (`setup pattern-parts`, `setup nest-sheet`, `validate --physics --json`).

use std::collections::BTreeMap;

use chip_cam::{GrainDirectionRule, MirrorPlane, PartPatternSpec, SheetNestReport};
use chip_machines::{builtin_generic_machine, resolve_machine_definition};
use chip_project::ProjectDocument;
use serde::Deserialize;

use super::{
    CliDriver, TempWorkspacePool, json_dto::ValidateReportCliJson, machine_cli_arg, parse_cli_json,
    run_cli, run_cli_ok,
};
use crate::{
    driver::{
        in_process::nesting_patterns_ops::{
            assemble_sample_audit_record, build_sheet_nest_outcome, find_setup_idx_p47,
            summarize_composed_setup_parts,
        },
        load_part_cads_from_files,
        nesting_patterns_types::{
            NestingPatternsOutcome, NestingPatternsRequest, P47ClearPatternOutcome,
            P47PatternOutcome, P47RejectedRequestOutcome,
        },
    },
    registry::StepError,
};

#[derive(Debug, Deserialize)]
struct CliPatternResp {
    pattern_id: String,
    #[serde(default)]
    placements: Vec<chip_cam::SetupPartPlacement>,
}

#[derive(Debug, Deserialize)]
struct CliClearPatternResp {
    removed_instance_count: usize,
}

fn materialize_p47_workspace(
    pool: &mut TempWorkspacePool,
    prefix: &str,
    project: &ProjectDocument,
    model_files: &BTreeMap<String, Vec<u8>>,
) -> Result<(std::path::PathBuf, std::path::PathBuf), StepError> {
    let dir = pool.alloc_dir(prefix)?;
    for (rel, bytes) in model_files {
        TempWorkspacePool::write_file(&dir, rel, bytes)?;
    }
    let proj_path = dir.join("project.chip.toml");
    project
        .save_to_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("save CLI project: {e}")))?;
    Ok((dir, proj_path))
}

fn build_pattern_cli_args(proj_arg: &str, setup_id: &str, spec: &PartPatternSpec) -> Vec<String> {
    let mut args = vec![
        "setup".to_string(),
        "pattern-parts".to_string(),
        proj_arg.to_string(),
        "--setup".to_string(),
        setup_id.to_string(),
        "--json".to_string(),
    ];
    match spec {
        PartPatternSpec::Rectangular2D {
            pattern_id,
            source,
            count_x,
            count_y,
            spacing_x_mm,
            spacing_y_mm,
            alternating_mirror_x,
        } => {
            args.extend([
                "--mode".into(),
                "rect".into(),
                "--pattern-id".into(),
                pattern_id.clone(),
                "--source-part".into(),
                source.to_selector_string(),
                "--count-x".into(),
                count_x.to_string(),
                "--count-y".into(),
                count_y.to_string(),
                "--spacing-x".into(),
                format!("{spacing_x_mm}"),
                "--spacing-y".into(),
                format!("{spacing_y_mm}"),
            ]);
            if *alternating_mirror_x {
                args.push("--alternating-mirror-x".into());
            }
        }
        PartPatternSpec::Polar2D {
            pattern_id,
            source,
            count,
            center_xy_mm,
            radius_mm,
            start_angle_deg,
            sweep_deg,
            rotate_instances,
        } => {
            args.extend([
                "--mode".into(),
                "polar".into(),
                "--pattern-id".into(),
                pattern_id.clone(),
                "--source-part".into(),
                source.to_selector_string(),
                "--count".into(),
                count.to_string(),
                "--center".into(),
                format!("{},{}", center_xy_mm[0], center_xy_mm[1]),
                "--radius".into(),
                format!("{radius_mm}"),
                "--start-angle".into(),
                format!("{start_angle_deg}"),
                "--sweep-deg".into(),
                format!("{sweep_deg}"),
                "--rotate-instances".into(),
                rotate_instances.to_string(),
            ]);
        }
        PartPatternSpec::Mirror {
            pattern_id,
            source,
            plane,
            offset_mm,
            keep_original,
        } => {
            let plane_tok = match plane {
                MirrorPlane::Yz => "yz",
                MirrorPlane::Xz => "xz",
            };
            args.extend([
                "--mode".into(),
                "mirror".into(),
                "--pattern-id".into(),
                pattern_id.clone(),
                "--source-part".into(),
                source.to_selector_string(),
                "--mirror-plane".into(),
                plane_tok.into(),
                "--offset".into(),
                format!("{offset_mm}"),
                "--keep-original".into(),
                keep_original.to_string(),
            ]);
        }
    }
    args
}

fn build_nest_cli_args(
    proj_arg: &str,
    setup_id: &str,
    spec: &chip_cam::SheetNestSpec,
) -> Vec<String> {
    let mut args = vec![
        "setup".to_string(),
        "nest-sheet".to_string(),
        proj_arg.to_string(),
        "--setup".to_string(),
        setup_id.to_string(),
        "--sheet-width".to_string(),
        format!("{}", spec.sheet_width_mm),
        "--sheet-height".to_string(),
        format!("{}", spec.sheet_height_mm),
        "--margin".to_string(),
        format!("{}", spec.border_margin_mm),
        "--part-spacing".to_string(),
        format!("{}", spec.part_spacing_mm),
        "--json".to_string(),
    ];
    if let Some(td) = spec.tool_diameter_mm {
        args.push("--tool-diameter".into());
        args.push(format!("{td}"));
    }
    match spec.grain_rule {
        GrainDirectionRule::Locked0 => {
            args.push("--grain".into());
            args.push("locked".into());
        }
        GrainDirectionRule::GrainParallel0Or180 => {
            args.push("--grain".into());
            args.push("parallel".into());
        }
        GrainDirectionRule::Orthogonal90 => {
            args.push("--grain".into());
            args.push("orthogonal".into());
        }
        GrainDirectionRule::FreeAngleStep { step_deg } => {
            args.push("--grain".into());
            args.push("free".into());
            args.push("--angle-step".into());
            args.push(format!("{step_deg}"));
        }
    }
    if spec.allow_mirror {
        args.push("--allow-mirror".into());
    }
    if spec.sync_stock {
        args.push("--sync-stock".into());
    }
    for q in &spec.quantities {
        args.push("--qty".into());
        args.push(format!("{}={}", q.part.to_selector_string(), q.quantity));
    }
    args
}

impl CliDriver {
    pub(super) fn p47_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: NestingPatternsRequest,
    ) -> Result<NestingPatternsOutcome, StepError> {
        match req {
            NestingPatternsRequest::ApplyPartPattern { setup_id, spec } => {
                self.cli_apply_part_pattern(project, model_files, &setup_id, &spec)
            }
            NestingPatternsRequest::ClearPartPattern {
                setup_id,
                pattern_id,
            } => self.cli_clear_part_pattern(project, model_files, &setup_id, pattern_id),
            NestingPatternsRequest::AttemptInvalidPartPattern { setup_id, spec } => {
                self.cli_attempt_invalid_part_pattern(project, model_files, &setup_id, &spec)
            }
            NestingPatternsRequest::NestSheet { setup_id, spec } => {
                self.cli_nest_sheet(project, model_files, &setup_id, &spec)
            }
            NestingPatternsRequest::AttemptInvalidSheetNest { setup_id, spec } => {
                self.cli_attempt_invalid_sheet_nest(project, model_files, &setup_id, &spec)
            }
            NestingPatternsRequest::AuditSample { slug, project_dir } => {
                self.cli_audit_sample(project, model_files, &slug, project_dir)
            }
        }
    }

    fn cli_apply_part_pattern(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_id: &str,
        spec: &PartPatternSpec,
    ) -> Result<NestingPatternsOutcome, StepError> {
        let (_dir, proj_path) = materialize_p47_workspace(
            &mut self.workspaces,
            "bdd_cli_p47_pat",
            project,
            model_files,
        )?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let owned = build_pattern_cli_args(&proj_arg, setup_id, spec);
        let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
        let out = run_cli_ok(&refs, "setup pattern-parts")?;
        let parsed: CliPatternResp = parse_cli_json(&out, "setup pattern-parts --json")?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let setup_idx = find_setup_idx_p47(project, setup_id)?;
        let part_cads = load_part_cads_from_files(project, model_files)?;
        let (composed_parts, all_outward_normals_valid) =
            summarize_composed_setup_parts(project, setup_idx, &part_cads)?;
        let placements = if parsed.placements.is_empty() {
            project.setups[setup_idx].part_placements.clone()
        } else {
            parsed.placements
        };
        Ok(NestingPatternsOutcome::PatternApplied(P47PatternOutcome {
            pattern_id: parsed.pattern_id,
            placements,
            composed_parts,
            all_outward_normals_valid,
        }))
    }

    fn cli_clear_part_pattern(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_id: &str,
        pattern_id: Option<String>,
    ) -> Result<NestingPatternsOutcome, StepError> {
        let (_dir, proj_path) = materialize_p47_workspace(
            &mut self.workspaces,
            "bdd_cli_p47_clr",
            project,
            model_files,
        )?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let mut owned = vec![
            "setup".to_string(),
            "pattern-parts".to_string(),
            proj_arg,
            "--setup".to_string(),
            setup_id.to_string(),
            "--clear".to_string(),
            "--json".to_string(),
        ];
        if let Some(pid) = pattern_id {
            owned.push("--pattern-id".into());
            owned.push(pid);
        }
        let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
        let out = run_cli_ok(&refs, "setup pattern-parts --clear")?;
        let parsed: CliClearPatternResp =
            parse_cli_json(&out, "setup pattern-parts --clear --json")?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let setup_idx = find_setup_idx_p47(project, setup_id)?;
        Ok(NestingPatternsOutcome::PatternCleared(
            P47ClearPatternOutcome {
                removed_instance_count: parsed.removed_instance_count,
                remaining_placements: project.setups[setup_idx].part_placements.clone(),
            },
        ))
    }

    fn cli_attempt_invalid_part_pattern(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_id: &str,
        spec: &PartPatternSpec,
    ) -> Result<NestingPatternsOutcome, StepError> {
        let setup_idx = find_setup_idx_p47(project, setup_id)?;
        let before = project.setups[setup_idx].part_placements.clone();
        let (_dir, proj_path) = materialize_p47_workspace(
            &mut self.workspaces,
            "bdd_cli_p47_badp",
            project,
            model_files,
        )?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let owned = build_pattern_cli_args(&proj_arg, setup_id, spec);
        let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
        let out = run_cli(&refs);
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let after = reloaded.setups[setup_idx].part_placements.clone();
        Ok(NestingPatternsOutcome::Rejected(
            P47RejectedRequestOutcome {
                rejected: !out.success(),
                error_message: format!("{}{}", out.stderr, out.stdout),
                placements_unchanged: before == after,
            },
        ))
    }

    fn cli_nest_sheet(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_id: &str,
        spec: &chip_cam::SheetNestSpec,
    ) -> Result<NestingPatternsOutcome, StepError> {
        let (_dir, proj_path) = materialize_p47_workspace(
            &mut self.workspaces,
            "bdd_cli_p47_nest",
            project,
            model_files,
        )?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let owned = build_nest_cli_args(&proj_arg, setup_id, spec);
        let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
        let out = run_cli_ok(&refs, "setup nest-sheet")?;
        let report: SheetNestReport = parse_cli_json(&out, "setup nest-sheet --json")?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let setup_idx = find_setup_idx_p47(project, setup_id)?;
        let part_cads = load_part_cads_from_files(project, model_files)?;
        Ok(NestingPatternsOutcome::SheetNested(
            build_sheet_nest_outcome(project, setup_idx, &part_cads, report),
        ))
    }

    fn cli_attempt_invalid_sheet_nest(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_id: &str,
        spec: &chip_cam::SheetNestSpec,
    ) -> Result<NestingPatternsOutcome, StepError> {
        let setup_idx = find_setup_idx_p47(project, setup_id)?;
        let before = project.setups[setup_idx].part_placements.clone();
        let (_dir, proj_path) = materialize_p47_workspace(
            &mut self.workspaces,
            "bdd_cli_p47_badn",
            project,
            model_files,
        )?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let owned = build_nest_cli_args(&proj_arg, setup_id, spec);
        let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
        let out = run_cli(&refs);
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let after = reloaded.setups[setup_idx].part_placements.clone();
        Ok(NestingPatternsOutcome::Rejected(
            P47RejectedRequestOutcome {
                rejected: !out.success(),
                error_message: format!("{}{}", out.stderr, out.stdout),
                placements_unchanged: before == after,
            },
        ))
    }

    fn cli_audit_sample(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        slug: &str,
        project_dir: Option<std::path::PathBuf>,
    ) -> Result<NestingPatternsOutcome, StepError> {
        let (dir, proj_path) = materialize_p47_workspace(
            &mut self.workspaces,
            "bdd_cli_p47_smp",
            project,
            model_files,
        )?;
        if let Some(src_dir) = project_dir.as_deref()
            && let Ok(entries) = std::fs::read_dir(src_dir)
        {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file()
                    && let Some(fname) = p.file_name()
                    && fname != "project.chip.toml"
                {
                    let dest = dir.join(fname);
                    if !dest.exists() {
                        let _ = std::fs::copy(&p, &dest);
                    }
                }
            }
        }
        let machine = resolve_machine_definition(project.effective_machine_id(), None)
            .unwrap_or_else(|_| builtin_generic_machine());
        let machine_arg = machine_cli_arg(&dir, &machine, "p47_sample_audit")?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let out = run_cli(&[
            "validate",
            &proj_arg,
            "--machine",
            &machine_arg,
            "--physics",
            "--json",
        ]);
        let parsed: ValidateReportCliJson =
            parse_cli_json(&out, "validate --physics --json (sample audit)")?;
        let val_report = chip_project::ProjectValidationReport {
            diagnostics: parsed.diagnostics,
        };
        let mach_report = parsed.physics.ok_or_else(|| {
            StepError::Assertion(format!(
                "CLI validate --physics --json omitted physics report for sample '{slug}'"
            ))
        })?;
        let part_cads = if model_files.is_empty() {
            BTreeMap::new()
        } else {
            load_part_cads_from_files(project, model_files).unwrap_or_default()
        };
        let primary_cad = project
            .primary_part_model()
            .and_then(|m| part_cads.get(&m.id));
        Ok(NestingPatternsOutcome::SampleAudited(
            assemble_sample_audit_record(slug, project, &val_report, &mach_report, primary_cad),
        ))
    }
}
