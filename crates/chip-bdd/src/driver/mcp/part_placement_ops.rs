//! Phase 46 (`p46-m5`) `McpDriver` implementations routing through real JSON-RPC 2.0 MCP tools
//! (`setup_arrange_parts`, `setup_align_parts`, `setup_set_part_pose`, `sketch_manage`,
//! `cad_import_2d`).

use std::{collections::BTreeMap, path::Path};

use chip_project::ProjectDocument;
use serde_json::json;

use super::{McpDriver, McpSession};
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

fn start_mcp_on_project(
    dir: &Path,
    project: &ProjectDocument,
    model_files: &BTreeMap<String, Vec<u8>>,
) -> Result<(McpSession, std::path::PathBuf), StepError> {
    for (rel, bytes) in model_files {
        TempWorkspacePool::write_file(dir, rel, bytes)?;
    }
    let proj_path = dir.join("project.chip.toml");
    project.save_to_path(&proj_path).map_err(|e| {
        StepError::Execution(format!("save project '{}': {e}", proj_path.display()))
    })?;
    let cfg_dir = dir.join("cfg");
    std::fs::create_dir_all(&cfg_dir)
        .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
    let mut sess = McpSession::start(Some(proj_path.clone()), Some(cfg_dir), true)?;
    let _ = sess.call_tool_ok(
        "project_open",
        json!({ "path": proj_path.display().to_string() }),
    )?;
    Ok((sess, proj_path))
}

fn save_and_reload(
    sess: &mut McpSession,
    proj_path: &Path,
    project: &mut ProjectDocument,
) -> Result<(), StepError> {
    let _ = sess.call_tool_ok("project_save", json!({}))?;
    *project = ProjectDocument::load_from_path(proj_path).map_err(|e| {
        StepError::Execution(format!("reload project '{}': {e}", proj_path.display()))
    })?;
    Ok(())
}

impl McpDriver {
    pub(super) fn p46_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: PartPlacementRequest,
    ) -> Result<PartPlacementOutcome, StepError> {
        match req {
            PartPlacementRequest::ArrangeParts(r) => {
                let dir = self.alloc_workspace("bdd_mcp_p46_arrange")?;
                let (mut sess, proj_path) = start_mcp_on_project(&dir, project, model_files)?;
                let mut args = json!({
                    "setup": r.setup_id,
                    "gap_mm": r.gap_mm,
                });
                match r.mode {
                    P46ArrangeMode::LinearX => {
                        args["mode"] = json!("linear_x");
                    }
                    P46ArrangeMode::LinearY => {
                        args["mode"] = json!("linear_y");
                    }
                    P46ArrangeMode::GridXY { max_row_width_mm } => {
                        args["mode"] = json!("grid_xy");
                        args["max_row_width_mm"] = json!(max_row_width_mm);
                    }
                }
                args["ground_z"] = match r.ground_z {
                    P46ZGroundMode::Zero => json!("zero"),
                    P46ZGroundMode::StockBottom => json!("stock_bottom"),
                    P46ZGroundMode::CustomZ(z) => json!(z),
                };
                if !r.part_selectors.is_empty() {
                    args["parts"] = json!(r.part_selectors);
                }
                let val = sess.call_tool_ok("setup_arrange_parts", args)?;
                save_and_reload(&mut sess, &proj_path, project)?;
                let setup_idx = find_setup_idx(project, &r.setup_id)?;
                let part_cads = load_part_cads(project, model_files)?;
                let stock_bottom_z = resolve_setup_stock_bottom_z(project, setup_idx, &part_cads);
                let row_count = val["row_count"].as_u64().unwrap_or(1) as usize;
                let parts = collect_setup_part_bounds(project, setup_idx, &part_cads);
                Ok(PartPlacementOutcome::Arrange(P46ArrangeReport {
                    row_count,
                    stock_bottom_z,
                    parts,
                }))
            }
            PartPlacementRequest::AlignParts(r) => {
                let dir = self.alloc_workspace("bdd_mcp_p46_align")?;
                let (mut sess, proj_path) = start_mcp_on_project(&dir, project, model_files)?;
                let mut args = json!({
                    "setup": r.setup_id,
                    "align": match r.mode {
                        P46AlignMode::Bottoms => "bottoms",
                        P46AlignMode::Tops => "tops",
                        P46AlignMode::CenterX => "center_x",
                        P46AlignMode::CenterY => "center_y",
                    },
                });
                if let Some(ref ref_part) = r.reference {
                    args["reference_part"] = json!(ref_part);
                }
                if !r.part_selectors.is_empty() {
                    args["parts"] = json!(r.part_selectors);
                }
                let _ = sess.call_tool_ok("setup_align_parts", args)?;
                save_and_reload(&mut sess, &proj_path, project)?;
                let setup_idx = find_setup_idx(project, &r.setup_id)?;
                let part_cads = load_part_cads(project, model_files)?;
                Ok(PartPlacementOutcome::Align(P46AlignReport {
                    parts: collect_setup_part_bounds(project, setup_idx, &part_cads),
                }))
            }
            PartPlacementRequest::SetPartPose(r) => {
                let dir = self.alloc_workspace("bdd_mcp_p46_pose")?;
                let (mut sess, proj_path) = start_mcp_on_project(&dir, project, model_files)?;
                let mut args = json!({
                    "setup": r.setup_id,
                    "part": r.part_selector,
                    "drop_z0": r.drop_z0,
                });
                if let Some(face) = r.lay_flat_face {
                    args["lay_flat_face"] = json!(face);
                }
                if let (Some(ax), Some(ang)) = (r.rot_axis, r.rot_angle_deg) {
                    args["rot_axis"] = json!(ax);
                    args["rot_angle_deg"] = json!(ang);
                }
                let _ = sess.call_tool_ok("setup_set_part_pose", args)?;
                save_and_reload(&mut sess, &proj_path, project)?;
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
                let dir = self.alloc_workspace("bdd_mcp_p46_sketch_xf")?;
                let (mut sess, proj_path) = start_mcp_on_project(&dir, project, model_files)?;
                let mut args = json!({
                    "action": "transform",
                    "sketch": r.sketch_id,
                    "dx_mm": r.translate_mm.0,
                    "dy_mm": r.translate_mm.1,
                    "rotation_deg": r.rotation_deg,
                    "center_origin": r.center_at_origin,
                    "anchor": if r.anchor_origin { "origin" } else { "group_center" },
                });
                if r.fit_width_mm.is_none() && r.fit_height_mm.is_none() {
                    args["scale_x"] = json!(r.scale_xy.0);
                    args["scale_y"] = json!(r.scale_xy.1);
                }
                if let Some(w) = r.fit_width_mm {
                    args["fit_width_mm"] = json!(w);
                }
                if let Some(h) = r.fit_height_mm {
                    args["fit_height_mm"] = json!(h);
                }
                let _ = sess.call_tool_ok("sketch_manage", args)?;
                save_and_reload(&mut sess, &proj_path, project)?;
                let idx = find_sketch_idx(project, &r.sketch_id)?;
                Ok(PartPlacementOutcome::Sketch(summarize_sketch(
                    &project.sketches[idx],
                )))
            }
            PartPlacementRequest::Import2dTransformed(r) => {
                let dir = self.alloc_workspace("bdd_mcp_p46_import2d")?;
                let (mut sess, proj_path) = start_mcp_on_project(&dir, project, model_files)?;
                let mut args = json!({
                    "path": r.file_path.display().to_string(),
                    "setup": r.setup_id,
                    "units": "auto",
                    "center_origin": r.center_at_origin,
                    "rotation_deg": r.rotation_deg,
                });
                if let Some(s) = r.scale {
                    args["scale"] = json!(s);
                }
                if let Some(w) = r.fit_width_mm {
                    args["fit_width_mm"] = json!(w);
                }
                if let Some(h) = r.fit_height_mm {
                    args["fit_height_mm"] = json!(h);
                }
                let _ = sess.call_tool_ok("cad_import_2d", args)?;
                save_and_reload(&mut sess, &proj_path, project)?;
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
