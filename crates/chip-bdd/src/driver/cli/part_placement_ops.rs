//! Phase 46 (`p46-m5`) `CliDriver` implementations routing through real `chipcutter` CLI
//! subcommands (`setup arrange-parts`, `setup align-parts`, `setup set-part-pose`,
//! `sketch transform`, `sketch import-2d`).

use std::collections::BTreeMap;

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

impl CliDriver {
    fn run_p46_cli_reload(
        &mut self,
        prefix: &str,
        label: &str,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        build_args: impl FnOnce(String) -> Vec<String>,
    ) -> Result<serde_json::Value, StepError> {
        let dir = self.alloc_workspace(prefix)?;
        for (rel, bytes) in model_files {
            TempWorkspacePool::write_file(&dir, rel, bytes)?;
        }
        let proj_path = dir.join("project.chip.toml");
        project.save_to_path(&proj_path).map_err(|e| {
            StepError::Execution(format!("save project '{}': {e}", proj_path.display()))
        })?;
        let mut args = build_args(proj_path.to_string_lossy().into_owned());
        args.push("--json".to_string());
        let val: serde_json::Value = run_cli_json(&args, label)?;
        *project = reload_project(&proj_path, "p46 cli")?;
        Ok(val)
    }

    pub(super) fn p46_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: PartPlacementRequest,
    ) -> Result<PartPlacementOutcome, StepError> {
        match req {
            PartPlacementRequest::ArrangeParts(r) => {
                let val = self.run_p46_cli_reload(
                    "bdd_cli_p46_arrange",
                    "setup arrange-parts --json",
                    project,
                    model_files,
                    |p| {
                        let gap = format!("{:.6}", r.gap_mm);
                        let gz = match r.ground_z {
                            P46ZGroundMode::Zero => "zero".to_string(),
                            P46ZGroundMode::StockBottom => "stock-bottom".to_string(),
                            P46ZGroundMode::CustomZ(z) => format!("{z:.6}"),
                        };
                        let mut args = cli_args!("setup" "arrange-parts" p "--setup" (r.setup_id) "--gap" gap "--ground-z" gz);
                        match r.mode {
                            P46ArrangeMode::LinearX => push_args!(args; "--mode" "linear-x"),
                            P46ArrangeMode::LinearY => push_args!(args; "--mode" "linear-y"),
                            P46ArrangeMode::GridXY { max_row_width_mm } => {
                                push_args!(args; "--mode" "grid-xy" "--max-row-width" (format!("{max_row_width_mm:.6}")));
                            }
                        }
                        if !r.part_selectors.is_empty() {
                            push_args!(args; "--parts" (r.part_selectors.join(",")));
                        }
                        args
                    },
                )?;
                let setup_idx = find_setup_idx(project, &r.setup_id)?;
                let part_cads = load_part_cads(project, model_files)?;
                Ok(PartPlacementOutcome::Arrange(P46ArrangeReport {
                    row_count: val["report"]["row_count"].as_u64().unwrap_or(1) as usize,
                    stock_bottom_z: resolve_setup_stock_bottom_z(project, setup_idx, &part_cads),
                    parts: collect_setup_part_bounds(project, setup_idx, &part_cads),
                }))
            }
            PartPlacementRequest::AlignParts(r) => {
                let align = match r.mode {
                    P46AlignMode::Bottoms => "bottoms",
                    P46AlignMode::Tops => "tops",
                    P46AlignMode::CenterX => "center-x",
                    P46AlignMode::CenterY => "center-y",
                };
                self.run_p46_cli_reload(
                    "bdd_cli_p46_align",
                    "setup align-parts --json",
                    project,
                    model_files,
                    |p| {
                        let mut args = cli_args!("setup" "align-parts" p "--setup" (r.setup_id) "--align" align);
                        if let Some(ref ref_part) = r.reference {
                            push_args!(args; "--reference" ref_part);
                        }
                        if !r.part_selectors.is_empty() {
                            push_args!(args; "--parts" (r.part_selectors.join(",")));
                        }
                        args
                    },
                )?;
                let setup_idx = find_setup_idx(project, &r.setup_id)?;
                let part_cads = load_part_cads(project, model_files)?;
                Ok(PartPlacementOutcome::Align(P46AlignReport {
                    parts: collect_setup_part_bounds(project, setup_idx, &part_cads),
                }))
            }
            PartPlacementRequest::SetPartPose(r) => {
                self.run_p46_cli_reload(
                    "bdd_cli_p46_pose",
                    "setup set-part-pose --json",
                    project,
                    model_files,
                    |p| {
                        let mut args = cli_args!("setup" "set-part-pose" p "--setup" (r.setup_id) "--part" (r.part_selector));
                        if let Some(face) = r.lay_flat_face {
                            push_args!(args; "--lay-flat-face" face);
                        }
                        if let (Some(ax), Some(ang)) = (r.rot_axis, r.rot_angle_deg) {
                            push_args!(args; "--rot-axis" (format!("{:.6},{:.6},{:.6}", ax[0], ax[1], ax[2])) "--rot-angle" (format!("{ang:.6}")));
                        }
                        if r.drop_z0 {
                            args.push("--drop-z0".into());
                        }
                        args
                    },
                )?;
                let setup_idx = find_setup_idx(project, &r.setup_id)?;
                let part_cads = load_part_cads(project, model_files)?;
                let part = collect_setup_part_bounds(project, setup_idx, &part_cads)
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
                self.run_p46_cli_reload(
                    "bdd_cli_p46_sketch_xf",
                    "sketch transform --json",
                    project,
                    model_files,
                    |p| {
                        let anchor = if r.anchor_origin { "origin" } else { "group-center" };
                        let mut args = cli_args!("sketch" "transform" p "--sketch" (r.sketch_id) "--dx" (format!("{:.6}", r.translate_mm.0)) "--dy" (format!("{:.6}", r.translate_mm.1)) "--rotate" (format!("{:.6}", r.rotation_deg)) "--anchor" anchor);
                        if r.fit_width_mm.is_none() && r.fit_height_mm.is_none() {
                            push_args!(args; "--scale" (format!("{:.6}", r.scale_xy.0)));
                        }
                        if let Some(w) = r.fit_width_mm { push_args!(args; "--fit-width" (format!("{w:.6}"))); }
                        if let Some(h) = r.fit_height_mm { push_args!(args; "--fit-height" (format!("{h:.6}"))); }
                        if r.center_at_origin { args.push("--center-origin".into()); }
                        args
                    },
                )?;
                let idx = find_sketch_idx(project, &r.sketch_id)?;
                Ok(PartPlacementOutcome::Sketch(summarize_sketch(
                    &project.sketches[idx],
                )))
            }
            PartPlacementRequest::Import2dTransformed(r) => {
                self.run_p46_cli_reload(
                    "bdd_cli_p46_import2d",
                    "sketch import-2d --json",
                    project,
                    model_files,
                    |p| {
                        let input_str = r.file_path.to_string_lossy().into_owned();
                        let mut args = cli_args!("sketch" "import-2d" p "--input" input_str "--setup" (r.setup_id) "--units" "auto" "--rotate" (format!("{:.6}", r.rotation_deg)));
                        if let Some(s) = r.scale { push_args!(args; "--scale" (format!("{s:.6}"))); }
                        if let Some(w) = r.fit_width_mm { push_args!(args; "--fit-width" (format!("{w:.6}"))); }
                        if let Some(h) = r.fit_height_mm { push_args!(args; "--fit-height" (format!("{h:.6}"))); }
                        if r.center_at_origin { args.push("--center-origin".into()); }
                        args
                    },
                )?;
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
