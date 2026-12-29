//! Phase 46 (`p46-m5`) `CliDriver` implementations routing through real `chipcutter` CLI
//! subcommands (`setup arrange-parts`, `setup align-parts`, `setup set-part-pose`,
//! `sketch transform`, `sketch import-2d`).

use std::{collections::BTreeMap, path::Path};

use chip_project::ProjectDocument;

use super::{CliDriver, reload_project, run_cli_json};
use crate::{
    driver::{
        TempWorkspacePool,
        in_process::part_placement_ops::{
            collect_setup_part_bounds, find_setup_idx, find_sketch_idx, load_part_cads,
            resolve_setup_stock_bottom_z, summarize_sketch,
        },
        part_placement_types::{
            P46AlignMode, P46AlignReport, P46ArrangeMode, P46ArrangeReport, P46PoseReport,
            P46ZGroundMode, PartPlacementOutcome, PartPlacementRequest,
        },
    },
    registry::StepError,
};

fn materialize_project_and_models(
    dir: &Path,
    project: &ProjectDocument,
    model_files: &BTreeMap<String, Vec<u8>>,
) -> Result<std::path::PathBuf, StepError> {
    for (rel, bytes) in model_files {
        TempWorkspacePool::write_file(dir, rel, bytes)?;
    }
    let proj_path = dir.join("project.chip.toml");
    project.save_to_path(&proj_path).map_err(|e| {
        StepError::Execution(format!("save project '{}': {e}", proj_path.display()))
    })?;
    Ok(proj_path)
}

impl CliDriver {
    pub(super) fn p46_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: PartPlacementRequest,
    ) -> Result<PartPlacementOutcome, StepError> {
        match req {
            PartPlacementRequest::ArrangeParts(r) => {
                let dir = self.alloc_workspace("bdd_cli_p46_arrange")?;
                let proj_path = materialize_project_and_models(&dir, project, model_files)?;
                let proj_str = proj_path.to_string_lossy().into_owned();
                let mut args: Vec<String> = vec![
                    "setup".into(),
                    "arrange-parts".into(),
                    proj_str.clone(),
                    "--setup".into(),
                    r.setup_id.clone(),
                    "--gap".into(),
                    format!("{:.6}", r.gap_mm),
                ];
                match r.mode {
                    P46ArrangeMode::LinearX => {
                        args.push("--mode".into());
                        args.push("linear-x".into());
                    }
                    P46ArrangeMode::LinearY => {
                        args.push("--mode".into());
                        args.push("linear-y".into());
                    }
                    P46ArrangeMode::GridXY { max_row_width_mm } => {
                        args.push("--mode".into());
                        args.push("grid-xy".into());
                        args.push("--max-row-width".into());
                        args.push(format!("{max_row_width_mm:.6}"));
                    }
                }
                args.push("--ground-z".into());
                args.push(match r.ground_z {
                    P46ZGroundMode::Zero => "zero".into(),
                    P46ZGroundMode::StockBottom => "stock-bottom".into(),
                    P46ZGroundMode::CustomZ(z) => format!("{z:.6}"),
                });
                if !r.part_selectors.is_empty() {
                    args.push("--parts".into());
                    args.push(r.part_selectors.join(","));
                }
                args.push("--json".into());
                let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
                let val: serde_json::Value = run_cli_json(&arg_refs, "setup arrange-parts --json")?;
                *project = reload_project(&proj_path, "p46 cli")?;
                let setup_idx = find_setup_idx(project, &r.setup_id)?;
                let part_cads = load_part_cads(project, model_files)?;
                let stock_bottom_z = resolve_setup_stock_bottom_z(project, setup_idx, &part_cads);
                let row_count = val["report"]["row_count"].as_u64().unwrap_or(1) as usize;
                let parts = collect_setup_part_bounds(project, setup_idx, &part_cads);
                Ok(PartPlacementOutcome::Arrange(P46ArrangeReport {
                    row_count,
                    stock_bottom_z,
                    parts,
                }))
            }
            PartPlacementRequest::AlignParts(r) => {
                let dir = self.alloc_workspace("bdd_cli_p46_align")?;
                let proj_path = materialize_project_and_models(&dir, project, model_files)?;
                let proj_str = proj_path.to_string_lossy().into_owned();
                let mut args: Vec<String> = vec![
                    "setup".into(),
                    "align-parts".into(),
                    proj_str,
                    "--setup".into(),
                    r.setup_id.clone(),
                    "--align".into(),
                    match r.mode {
                        P46AlignMode::Bottoms => "bottoms",
                        P46AlignMode::Tops => "tops",
                        P46AlignMode::CenterX => "center-x",
                        P46AlignMode::CenterY => "center-y",
                    }
                    .into(),
                ];
                if let Some(ref ref_part) = r.reference {
                    args.push("--reference".into());
                    args.push(ref_part.clone());
                }
                if !r.part_selectors.is_empty() {
                    args.push("--parts".into());
                    args.push(r.part_selectors.join(","));
                }
                args.push("--json".into());
                let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
                let _: serde_json::Value = run_cli_json(&arg_refs, "setup align-parts --json")?;
                *project = reload_project(&proj_path, "p46 cli")?;
                let setup_idx = find_setup_idx(project, &r.setup_id)?;
                let part_cads = load_part_cads(project, model_files)?;
                Ok(PartPlacementOutcome::Align(P46AlignReport {
                    parts: collect_setup_part_bounds(project, setup_idx, &part_cads),
                }))
            }
            PartPlacementRequest::SetPartPose(r) => {
                let dir = self.alloc_workspace("bdd_cli_p46_pose")?;
                let proj_path = materialize_project_and_models(&dir, project, model_files)?;
                let proj_str = proj_path.to_string_lossy().into_owned();
                let mut args: Vec<String> = vec![
                    "setup".into(),
                    "set-part-pose".into(),
                    proj_str,
                    "--setup".into(),
                    r.setup_id.clone(),
                    "--part".into(),
                    r.part_selector.clone(),
                ];
                if let Some(face) = r.lay_flat_face {
                    args.push("--lay-flat-face".into());
                    args.push(face.to_string());
                }
                if let (Some(ax), Some(ang)) = (r.rot_axis, r.rot_angle_deg) {
                    args.push("--rot-axis".into());
                    args.push(format!("{:.6},{:.6},{:.6}", ax[0], ax[1], ax[2]));
                    args.push("--rot-angle".into());
                    args.push(format!("{ang:.6}"));
                }
                if r.drop_z0 {
                    args.push("--drop-z0".into());
                }
                args.push("--json".into());
                let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
                let _: serde_json::Value = run_cli_json(&arg_refs, "setup set-part-pose --json")?;
                *project = reload_project(&proj_path, "p46 cli")?;
                let setup_idx = find_setup_idx(project, &r.setup_id)?;
                let part_cads = load_part_cads(project, model_files)?;
                let all_bounds = collect_setup_part_bounds(project, setup_idx, &part_cads);
                let part = all_bounds
                    .into_iter()
                    .find(|p| p.part_key == r.part_selector)
                    .ok_or_else(|| {
                        StepError::MissingState(format!("part '{}'", r.part_selector))
                    })?;
                let other_setup_poses = project
                    .setups
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != setup_idx)
                    .map(|(_, s)| (s.model_transform.translate_mm, s.model_transform.rotate_deg))
                    .collect();
                Ok(PartPlacementOutcome::Pose(P46PoseReport {
                    part,
                    other_setup_poses,
                }))
            }
            PartPlacementRequest::InspectSetupParts { setup_id } => {
                let setup_idx = find_setup_idx(project, &setup_id)?;
                let part_cads = load_part_cads(project, model_files)?;
                Ok(PartPlacementOutcome::SetupParts(collect_setup_part_bounds(
                    project, setup_idx, &part_cads,
                )))
            }
            PartPlacementRequest::TransformSketch(r) => {
                let dir = self.alloc_workspace("bdd_cli_p46_sketch_xf")?;
                let proj_path = materialize_project_and_models(&dir, project, model_files)?;
                let proj_str = proj_path.to_string_lossy().into_owned();
                let mut args: Vec<String> = vec![
                    "sketch".into(),
                    "transform".into(),
                    proj_str,
                    "--sketch".into(),
                    r.sketch_id.clone(),
                    "--dx".into(),
                    format!("{:.6}", r.translate_mm.0),
                    "--dy".into(),
                    format!("{:.6}", r.translate_mm.1),
                    "--rotate".into(),
                    format!("{:.6}", r.rotation_deg),
                    "--anchor".into(),
                    if r.anchor_origin {
                        "origin"
                    } else {
                        "group-center"
                    }
                    .into(),
                ];
                if r.fit_width_mm.is_none() && r.fit_height_mm.is_none() {
                    args.push("--scale".into());
                    args.push(format!("{:.6}", r.scale_xy.0));
                }
                if let Some(w) = r.fit_width_mm {
                    args.push("--fit-width".into());
                    args.push(format!("{w:.6}"));
                }
                if let Some(h) = r.fit_height_mm {
                    args.push("--fit-height".into());
                    args.push(format!("{h:.6}"));
                }
                if r.center_at_origin {
                    args.push("--center-origin".into());
                }
                args.push("--json".into());
                let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
                let _: serde_json::Value = run_cli_json(&arg_refs, "sketch transform --json")?;
                *project = reload_project(&proj_path, "p46 cli")?;
                let idx = find_sketch_idx(project, &r.sketch_id)?;
                Ok(PartPlacementOutcome::Sketch(summarize_sketch(
                    &project.sketches[idx],
                )))
            }
            PartPlacementRequest::Import2dTransformed(r) => {
                let dir = self.alloc_workspace("bdd_cli_p46_import2d")?;
                let proj_path = materialize_project_and_models(&dir, project, model_files)?;
                let proj_str = proj_path.to_string_lossy().into_owned();
                let input_str = r.file_path.to_string_lossy().into_owned();
                let mut args: Vec<String> = vec![
                    "sketch".into(),
                    "import-2d".into(),
                    proj_str,
                    "--input".into(),
                    input_str,
                    "--setup".into(),
                    r.setup_id.clone(),
                    "--units".into(),
                    "auto".into(),
                    "--rotate".into(),
                    format!("{:.6}", r.rotation_deg),
                ];
                if let Some(s) = r.scale {
                    args.push("--scale".into());
                    args.push(format!("{s:.6}"));
                }
                if let Some(w) = r.fit_width_mm {
                    args.push("--fit-width".into());
                    args.push(format!("{w:.6}"));
                }
                if let Some(h) = r.fit_height_mm {
                    args.push("--fit-height".into());
                    args.push(format!("{h:.6}"));
                }
                if r.center_at_origin {
                    args.push("--center-origin".into());
                }
                args.push("--json".into());
                let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
                let _: serde_json::Value = run_cli_json(&arg_refs, "sketch import-2d --json")?;
                *project = reload_project(&proj_path, "p46 cli")?;
                let sk = project
                    .sketches
                    .last()
                    .ok_or_else(|| StepError::MissingState("imported sketch".into()))?;
                Ok(PartPlacementOutcome::Sketch(summarize_sketch(sk)))
            }
            PartPlacementRequest::InspectSketch { sketch_id } => {
                let idx = find_sketch_idx(project, &sketch_id)?;
                Ok(PartPlacementOutcome::Sketch(summarize_sketch(
                    &project.sketches[idx],
                )))
            }
        }
    }
}
