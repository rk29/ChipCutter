use std::path::PathBuf;

use crate::io::CliExitCode;

use chip_cad::{TopologyGraph, load_model_bytes_cad_doc};
use chip_project::{
    BundleError, CadReloadReport, CommandError, CommandOutcome, OperationReloadOutcome,
    ProjectCommand, ProjectDocument, ProjectSession, QueryContext, builtin_sample_asset_filename,
    compute_sha256_hex, export_chipz_bundle, external_or_suspicious_assets_referenced,
    is_builtin_asset_uri, portable_model_path, read_project_asset_bytes, resolve_model_path,
    unpack_chipz_bundle,
};
use chip_tools::import_fusion_library_path;
use serde::Serialize;

#[derive(Debug, Serialize)]
struct ReloadStepReportJson {
    passed: bool,
    output_path: String,
    summary: String,
    #[serde(flatten)]
    report: CadReloadReport,
}

#[inline(never)]
pub fn run_reload_step(
    project: PathBuf,
    model_id: Option<String>,
    step: Option<PathBuf>,
    output: Option<PathBuf>,
    allow_needs_repick: bool,
    json: bool,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut session = ProjectSession::open_from_path(&project)?;
    let dest_proj = output.unwrap_or_else(|| project.clone());
    let part_idx = if let Some(ref mid) = model_id {
        session
            .doc()
            .models
            .iter()
            .position(|m| m.id == *mid)
            .ok_or_else(|| format!("model '{mid}' not found in project"))?
    } else {
        session.doc().primary_part_model_index().unwrap_or(0)
    };
    let target_entry = session.doc().models.get(part_idx).cloned();
    let (step_bytes, name, new_rel) = match step {
        Some(step_path) => {
            let bytes = std::fs::read(&step_path)?;
            let fname = step_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("model.step")
                .to_string();
            let rel = portable_model_path(Some(&project), &step_path);
            (bytes, fname, rel)
        }
        None => {
            let entry = target_entry
                .as_ref()
                .ok_or("project has no target part [[models]] entry")?;
            if is_builtin_asset_uri(&entry.path) {
                let bytes = read_project_asset_bytes(project.parent(), &entry.path)?;
                let fname = builtin_sample_asset_filename(&entry.path)
                    .unwrap_or("model.step")
                    .to_string();
                (bytes, fname, entry.path.clone())
            } else {
                let step_path = resolve_model_path(project.parent(), &entry.path);
                let bytes = std::fs::read(&step_path)?;
                let fname = step_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("model.step")
                    .to_string();
                let rel = portable_model_path(Some(&project), &step_path);
                (bytes, fname, rel)
            }
        }
    };
    let sha = compute_sha256_hex(&step_bytes);
    let unit_override = target_entry.as_ref().and_then(|m| m.unit_override);
    let raw_doc = load_model_bytes_cad_doc(&name, &step_bytes, unit_override)?;
    let existing_xf = target_entry
        .as_ref()
        .map_or(chip_cad::ModelTransform::IDENTITY, |m| m.transform);
    existing_xf.validate()?;
    let new_doc = if existing_xf.is_identity() {
        raw_doc
    } else {
        raw_doc.transformed(&existing_xf)
    };
    let topo = TopologyGraph::build(&new_doc);

    let qctx = QueryContext::empty()
        .with_primary_cad(&new_doc)
        .with_reload_topo(&topo);
    let (report, rejected) = match session.execute_with_context(
        ProjectCommand::ReloadModelCad {
            model_idx: part_idx,
            new_sha256: sha,
            new_stored_path: Some(new_rel),
            allow_needs_repick,
            undo_label: Some("CLI Reload Model CAD".to_string()),
        },
        &qctx,
    ) {
        Ok(CommandOutcome::ModelCadReloaded { report, .. }) => (report, false),
        Ok(_) => return Err("unexpected command outcome for ReloadModelCad".into()),
        Err(CommandError::ReloadNeedsRepickRejected { report, .. }) => (*report, true),
        Err(err) => return Err(Box::new(err)),
    };

    let passed = !rejected
        && !((report.needs_repick_count > 0 || !report.setup_wcs_warnings.is_empty())
            && !allow_needs_repick);

    if !rejected {
        session.save_to_path(&dest_proj, project.parent())?;
    }

    if json {
        let summary = report.summary_line();
        let payload = ReloadStepReportJson {
            passed,
            output_path: dest_proj.display().to_string(),
            summary,
            report,
        };
        crate::cli_println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        crate::cli_println!("=== ChipCutter Associative STEP Reload ===");
        crate::cli_println!("{}", report.summary_line());
        for w in &report.setup_wcs_warnings {
            crate::cli_println!("  [WCS WARN] {w}");
        }
        for out in &report.operation_outcomes {
            match out {
                OperationReloadOutcome::ReboundDirty {
                    setup_name,
                    op_name,
                    updated_indices,
                    ..
                } => {
                    crate::cli_println!(
                        "  [REBOUND ] {setup_name} -> {op_name} ({updated_indices} topology index update(s))"
                    );
                }
                OperationReloadOutcome::NeedsRepick {
                    setup_name,
                    op_name,
                    reason,
                    ..
                } => {
                    crate::cli_println!("  [REPICK! ] {setup_name} -> {op_name}: {reason}");
                }
                OperationReloadOutcome::SuppressedSkipped {
                    setup_name,
                    op_name,
                    ..
                } => {
                    crate::cli_println!("  [SKIPPED ] {setup_name} -> {op_name} (Suppressed)");
                }
            }
        }
        if rejected {
            crate::cli_println!(
                "Reload rejected (--allow-needs-repick not set); project file was not modified."
            );
        } else {
            crate::cli_println!("Saved updated project to {}", dest_proj.display());
        }
    }

    if passed {
        Ok(CliExitCode::SUCCESS)
    } else {
        Ok(CliExitCode::FAILURE)
    }
}

#[inline(never)]
pub fn run_bundle_pack(
    project: PathBuf,
    output: PathBuf,
    allow_external_assets: bool,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj_doc = ProjectDocument::load_from_path(&project)?;
    let flagged = external_or_suspicious_assets_referenced(&proj_doc, project.parent());
    if !flagged.is_empty() && !allow_external_assets {
        let first = flagged[0].display().to_string();
        return Err(Box::new(BundleError::ExternalAssetBlocked { path: first }));
    }
    let sum = export_chipz_bundle(&proj_doc, project.parent(), &[], &[], &output)?;
    crate::cli_println!(
        "Packed portable bundle '{}' ({} bytes, {} model(s), {} vector(s), {} custom post(s)).",
        output.display(),
        sum.archive_size_bytes,
        sum.model_files.len(),
        sum.vector_files.len(),
        sum.custom_post_files.len()
    );
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_bundle_unpack(
    archive: PathBuf,
    output_dir: PathBuf,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let unpacked = unpack_chipz_bundle(&archive, &output_dir)?;
    crate::cli_println!(
        "Unpacked '{}' ({} file(s)) -> '{}'.",
        unpacked.project.project_name,
        unpacked.extracted_files.len(),
        unpacked.project_toml_path.display()
    );
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_import_fusion(
    input: PathBuf,
    output: PathBuf,
    name: Option<String>,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let report = import_fusion_library_path(&input, name.as_deref())?;
    report.library.save_to_path(&output)?;
    crate::cli_println!(
        "Imported {} tool(s) and {} cutting preset(s) from '{}' -> '{}'.",
        report.imported_tool_count,
        report.imported_preset_count,
        input.display(),
        output.display()
    );
    for warn in &report.warnings {
        crate::cli_println!("  [WARN] {warn}");
    }
    Ok(CliExitCode::SUCCESS)
}
