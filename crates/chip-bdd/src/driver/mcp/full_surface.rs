//! Decomposed atomic MCP surface implementations on [`McpDriver`] for
//! `behavior/automation/mcp_full_surface_and_resources.feature`.
//!
//! Every helper function executes a single cohesive MCP workflow (`<= 5` tool/RPC calls per
//! function body, satisfying `driver_call_fanout_ceiling`).

use std::{io::Cursor, path::Path};

use chip_mcp::{
    HeadlessMcpBackend, HeadlessMcpConfig, McpServer,
    catalog::resources::{
        URI_MACHINES, URI_MATERIALS, URI_POSTS, URI_PROJECT_MANIFEST, URI_PROJECT_SUMMARY,
        URI_SAMPLES, URI_TOOLS_GLOBAL,
    },
    serve_stdio_with_io,
};
use chip_project::{ProjectDocument, ProjectValidationReport};
use serde_json::{Value, json};

use crate::{
    driver::{
        McpPromptsCapture, McpReadOnlySecurityCapture, McpResourcesCapture,
        McpStdioTransportCapture, McpSurfaceAction, McpSurfaceActionCapture, TempWorkspacePool,
        mcp::{McpDriver, McpSession},
    },
    registry::StepError,
    steps::params::McpResourceKind,
};

impl McpDriver {
    fn prepare_surface_workspace(
        &mut self,
        prefix: &str,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<
        (
            std::path::PathBuf,
            std::path::PathBuf,
            std::path::PathBuf,
            std::path::PathBuf,
        ),
        StepError,
    > {
        let dir = self.alloc_workspace(prefix)?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create MCP cfg_dir: {e}")))?;

        let mut proj_copy = project.clone();
        let step_rel = proj_copy
            .primary_part_model()
            .map(|m| m.path.clone())
            .filter(|p| !p.trim().is_empty())
            .unwrap_or_else(|| "part.step".to_string());
        let step_bytes = match model_bytes {
            Some((_, b)) => b.to_vec(),
            None => chip_fixtures::sample_machined_plate_step()
                .map_err(|e| StepError::Execution(format!("generate fallback STEP: {e}")))?
                .into_bytes(),
        };
        let step_path = TempWorkspacePool::write_file(&dir, &step_rel, &step_bytes)?;
        if let Some(m) = proj_copy.models.iter_mut().find(|m| m.role.is_part()) {
            m.path = step_rel;
            m.sha256 = chip_project::compute_sha256_hex(&step_bytes);
        }
        let proj_path = dir.join("job.chip.toml");
        proj_copy
            .save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save MCP surface project: {e}")))?;
        Ok((dir, cfg_dir, proj_path, step_path))
    }

    pub(super) fn mcp_run_surface_action_impl(
        &mut self,
        action: McpSurfaceAction,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        match action {
            McpSurfaceAction::ProjectNewPure2d => {
                self.surface_project_new_pure2d(project, model_bytes)
            }
            McpSurfaceAction::ProjectSave => self.surface_project_save(project, model_bytes),
            McpSurfaceAction::ProjectSwapMachine => {
                self.surface_project_swap_machine(project, model_bytes)
            }
            McpSurfaceAction::CadInspect => self.surface_cad_inspect(project, model_bytes),
            McpSurfaceAction::MeasureEntities => {
                self.surface_measure_entities(project, model_bytes)
            }
            McpSurfaceAction::ReachAnalysis => self.surface_reach_analysis(project, model_bytes),
            McpSurfaceAction::SampleCatalogList => {
                self.surface_sample_catalog_list(project, model_bytes)
            }
            McpSurfaceAction::SetupInspect => self.surface_setup_inspect(project, model_bytes),
            McpSurfaceAction::SetupDuplicate => self.surface_setup_duplicate(project, model_bytes),
            McpSurfaceAction::SetupRenameSecondary => {
                self.surface_setup_rename_secondary(project, model_bytes)
            }
            McpSurfaceAction::SetupRemoveSecondary => {
                self.surface_setup_remove_secondary(project, model_bytes)
            }
            McpSurfaceAction::SketchCreateAndList => {
                self.surface_sketch_create_list(project, model_bytes)
            }
            McpSurfaceAction::WorkholdingViseAdd => {
                self.surface_workholding_vise_add(project, model_bytes)
            }
            McpSurfaceAction::WorkholdingViseRemove => {
                self.surface_workholding_vise_remove(project, model_bytes)
            }
            McpSurfaceAction::KeepoutAdd => self.surface_keepout_add(project, model_bytes),
            McpSurfaceAction::KeepoutRemove => self.surface_keepout_remove(project, model_bytes),
            McpSurfaceAction::ShopCatalogsList => {
                self.surface_shop_catalogs_list(project, model_bytes)
            }
            McpSurfaceAction::ProjectToolAdd => self.surface_project_tool_add(project, model_bytes),
            McpSurfaceAction::ProjectToolRemoveSpare => {
                self.surface_project_tool_remove_spare(project, model_bytes)
            }
            McpSurfaceAction::OperationAddFacing => {
                self.surface_operation_add_facing(project, model_bytes)
            }
            McpSurfaceAction::OperationEditFacing => {
                self.surface_operation_edit_facing(project, model_bytes)
            }
            McpSurfaceAction::OperationRemoveFacing => {
                self.surface_operation_remove_facing(project, model_bytes)
            }
            McpSurfaceAction::AdvisorAndValidate => {
                self.surface_advisor_and_validate(project, model_bytes)
            }
            McpSurfaceAction::VerifyGcodeValid => self.surface_verify_gcode(project, model_bytes),
            McpSurfaceAction::BundleSeedPacked => {
                self.surface_bundle_seed_packed(project, model_bytes)
            }
            McpSurfaceAction::BundlePack => self.surface_bundle_pack(project, model_bytes),
            McpSurfaceAction::BundleUnpack => self.surface_bundle_unpack(project, model_bytes),
            McpSurfaceAction::ProbeReadOnlyMutations => {
                self.surface_probe_readonly_mutations(project, model_bytes)
            }
            McpSurfaceAction::ProbePathTraversalEscapes => {
                self.surface_probe_path_traversal(project, model_bytes)
            }
        }
    }

    fn surface_project_new_pure2d(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_pnew", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let mut cap = McpSurfaceActionCapture::default();

        let scratch_path = dir.join("scratch_new.chip.toml");
        let _ = sess.call_tool_ok(
            "project_new",
            json!({
                "output_path": scratch_path.display().to_string(),
                "name": "Scratch New Job",
                "pure_2d": true,
                "stock_x": 80.0,
                "stock_y": 50.0,
                "stock_z": 8.0,
            }),
        )?;
        let exists = scratch_path.is_file();
        cap.completed_tools.insert("project_new".to_string());
        cap.passed = exists;
        cap.detail = format!("scratch_project_exists={exists}");
        Ok(cap)
    }

    fn surface_project_save(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_psave", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path.clone()), Some(cfg_dir), true)?;
        let mut cap = McpSurfaceActionCapture::default();

        let saved = sess.call_tool_ok(
            "project_save",
            json!({ "output_path": proj_path.display().to_string() }),
        )?;
        let saved_ok = saved["saved"].as_bool() == Some(true) && proj_path.is_file();
        cap.completed_tools.insert("project_save".to_string());
        cap.passed = saved_ok;
        cap.detail = format!("saved={saved_ok}");
        Ok(cap)
    }

    fn surface_project_swap_machine(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_pswap", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let mut cap = McpSurfaceActionCapture::default();

        let swap = sess.call_tool_ok(
            "project_swap_machine",
            json!({ "machine": "milo-1.5", "dry_run": false, "sync_setups": true }),
        )?;
        let swapped_id = swap["target_machine_id"].as_str().unwrap_or("");
        cap.completed_tools
            .insert("project_swap_machine".to_string());
        cap.passed = swapped_id == "milo-1.5";
        cap.detail = format!("target_machine_id={swapped_id}");
        Ok(cap)
    }

    fn surface_cad_inspect(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_cad", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), false)?;
        let mut cap = McpSurfaceActionCapture::default();

        let models = sess.call_tool_ok("project_models", json!({ "action": "list" }))?;
        let model_count = models["models"].as_array().map_or(0, Vec::len);
        cap.completed_tools.insert("project_models".to_string());

        let cad = sess.call_tool_ok(
            "cad_inspect",
            json!({ "path": step_path.display().to_string() }),
        )?;
        let cad_faces = cad["face_count"].as_u64().unwrap_or(0);
        cap.completed_tools.insert("cad_inspect".to_string());

        cap.cad_face_count = cad_faces;
        cap.model_count = model_count;
        cap.passed = model_count > 0 && cad_faces > 0;
        cap.detail = format!("models={model_count} cad_faces={cad_faces}");
        Ok(cap)
    }

    fn surface_measure_entities(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_meas", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), false)?;
        let mut cap = McpSurfaceActionCapture::default();

        let meas = sess.call_tool_ok("measure", json!({ "mode": "entities" }))?;
        let meas_faces = meas["face_count"].as_u64().unwrap_or(0);
        cap.completed_tools.insert("measure".to_string());

        cap.cad_face_count = meas_faces;
        cap.passed = meas_faces > 0;
        cap.detail = format!("measure_faces={meas_faces}");
        Ok(cap)
    }

    fn surface_reach_analysis(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_reach", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let mut cap = McpSurfaceActionCapture::default();

        let tools_proj = sess.call_tool_ok("tools_list", json!({ "scope": "project" }))?;
        let first_tool_id = if let Some(id) = tools_proj["tools"]
            .as_array()
            .and_then(|a| a.first())
            .and_then(|t| t["id"].as_str())
        {
            id.to_string()
        } else {
            let added = sess.call_tool_ok(
                "tools_manage",
                json!({
                    "action": "add",
                    "scope": "project",
                    "name": "Reach Check 6mm Flat",
                    "kind": "flat",
                    "diameter_mm": 6.0,
                    "flute_length_mm": 18.0,
                    "overall_length_mm": 50.0,
                    "flutes": 3,
                }),
            )?;
            added["added_tool_id"]
                .as_str()
                .or_else(|| added["tool_id"].as_str())
                .or_else(|| added["id"].as_str())
                .ok_or_else(|| {
                    StepError::Execution(format!("tools_manage(add) missing id: {added}"))
                })?
                .to_string()
        };
        let reach = sess.call_tool_ok("reach_analyze", json!({ "tool": first_tool_id }))?;
        let dia = reach["tool_diameter_mm"].as_f64().unwrap_or(0.0);
        cap.completed_tools.insert("reach_analyze".to_string());
        cap.passed = dia > 0.0;
        cap.detail = format!("tool_diameter_mm={dia:.3}");
        Ok(cap)
    }

    fn surface_sample_catalog_list(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_samples", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), false)?;
        let mut cap = McpSurfaceActionCapture::default();

        let samples = sess.call_tool_ok("samples_manage", json!({ "action": "list" }))?;
        let count = samples["count"].as_u64().unwrap_or(0);
        cap.completed_tools.insert("samples_manage".to_string());
        cap.passed = count > 0;
        cap.detail = format!("sample_count={count}");
        Ok(cap)
    }

    fn surface_setup_inspect(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_sinsp", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), false)?;
        let mut cap = McpSurfaceActionCapture::default();

        let s_list = sess.call_tool_ok("setup_list", json!({}))?;
        let setup_id = s_list["setups"]
            .as_array()
            .and_then(|a| a.first())
            .and_then(|s| s["id"].as_str())
            .ok_or_else(|| StepError::Assertion(format!("setup_list empty: {s_list}")))?
            .to_string();
        cap.completed_tools.insert("setup_list".to_string());

        let s_insp = sess.call_tool_ok("setup_inspect", json!({ "setup": setup_id }))?;
        let has_wcs = s_insp.get("wcs_frame").is_some();
        cap.completed_tools.insert("setup_inspect".to_string());

        cap.passed = has_wcs;
        cap.detail = format!("setup_id={setup_id} has_wcs={has_wcs}");
        Ok(cap)
    }

    fn surface_setup_duplicate(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_sdup", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let mut cap = McpSurfaceActionCapture::default();

        let setup_id = project
            .setups
            .first()
            .map(|s| s.id.clone())
            .unwrap_or_else(|| "setup_1".to_string());
        let dup = sess.call_tool_ok(
            "setup_manage",
            json!({ "action": "duplicate", "setup": setup_id }),
        )?;
        let dup_id = dup["setup_id"]
            .as_str()
            .or_else(|| dup["duplicated_setup_id"].as_str())
            .or_else(|| dup["id"].as_str())
            .unwrap_or("")
            .to_string();
        cap.completed_tools.insert("setup_manage".to_string());

        let s_list = sess.call_tool_ok("setup_list", json!({}))?;
        let count = s_list["setups"].as_array().map_or(0, Vec::len);
        cap.completed_tools.insert("setup_list".to_string());

        cap.passed = !dup_id.is_empty() && count == 2;
        cap.detail = format!("dup_id={dup_id} setup_count={count}");
        Ok(cap)
    }

    fn surface_setup_rename_secondary(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_sren", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let mut cap = McpSurfaceActionCapture::default();

        let sec_id = project
            .setups
            .get(1)
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState("secondary setup".to_string()))?;
        let _ = sess.call_tool_ok(
            "setup_manage",
            json!({ "action": "rename", "setup": sec_id, "name": "Temp Setup 2" }),
        )?;
        cap.completed_tools.insert("setup_manage".to_string());

        let s_list = sess.call_tool_ok("setup_list", json!({}))?;
        let renamed = s_list["setups"].as_array().is_some_and(|arr| {
            arr.iter().any(|s| {
                s["id"].as_str() == Some(sec_id.as_str())
                    && s["name"].as_str() == Some("Temp Setup 2")
            })
        });
        cap.completed_tools.insert("setup_list".to_string());

        cap.passed = renamed;
        cap.detail = format!("sec_id={sec_id} renamed={renamed}");
        Ok(cap)
    }

    fn surface_setup_remove_secondary(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_srem", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let mut cap = McpSurfaceActionCapture::default();

        let sec_id = project
            .setups
            .get(1)
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState("secondary setup".to_string()))?;
        let _ = sess.call_tool_ok(
            "setup_manage",
            json!({ "action": "remove", "setup": sec_id }),
        )?;
        cap.completed_tools.insert("setup_manage".to_string());

        let s_list = sess.call_tool_ok("setup_list", json!({}))?;
        let count = s_list["setups"].as_array().map_or(0, Vec::len);
        let absent = s_list["setups"].as_array().is_some_and(|arr| {
            arr.iter()
                .all(|s| s["id"].as_str() != Some(sec_id.as_str()))
        });
        cap.completed_tools.insert("setup_list".to_string());

        cap.passed = count == 1 && absent;
        cap.detail = format!("removed={sec_id} setup_count={count} absent={absent}");
        Ok(cap)
    }

    fn surface_sketch_create_list(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_sketch", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let mut cap = McpSurfaceActionCapture::default();

        let setup_id = project
            .setups
            .first()
            .map(|s| s.id.clone())
            .unwrap_or_else(|| "setup_1".to_string());
        let sk = sess.call_tool_ok(
            "sketch_manage",
            json!({ "action": "create", "setup": setup_id, "name": "Workflow Sketch" }),
        )?;
        let sk_id = sk["created_sketch_id"]
            .as_str()
            .ok_or_else(|| StepError::Assertion(format!("sketch_manage(create) missing id: {sk}")))?
            .to_string();
        let _ = sess.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "add_rect",
                "sketch": sk_id,
                "width": "stock_x * 0.5",
                "height": "stock_y * 0.5",
            }),
        )?;
        cap.completed_tools.insert("sketch_manage".to_string());

        let sk_list = sess.call_tool_ok("sketch_list", json!({}))?;
        let listed = sk_list["sketches"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|s| s["id"].as_str() == Some(sk_id.as_str())));
        cap.completed_tools.insert("sketch_list".to_string());

        cap.passed = listed;
        cap.detail = format!("sketch_id={sk_id} listed={listed}");
        Ok(cap)
    }

    fn surface_workholding_vise_add(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_wh_add", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let mut cap = McpSurfaceActionCapture::default();

        let setup_id = project
            .setups
            .first()
            .map(|s| s.id.clone())
            .unwrap_or_else(|| "setup_1".to_string());
        let wh_add = sess.call_tool_ok(
            "workholding_add",
            json!({ "kind": "vise", "setup": setup_id, "name": "Workflow Vise" }),
        )?;
        let fix_id = wh_add["fixture_id"]
            .as_str()
            .ok_or_else(|| {
                StepError::Assertion(format!("workholding_add missing fixture_id: {wh_add}"))
            })?
            .to_string();
        cap.completed_tools.insert("workholding_add".to_string());

        let wh_list = sess.call_tool_ok("workholding_list", json!({ "setup": setup_id }))?;
        let listed = wh_list["setups"].as_array().is_some_and(|setups| {
            setups.iter().any(|s| {
                s["fixtures"]
                    .as_array()
                    .is_some_and(|fx| fx.iter().any(|f| f["id"].as_str() == Some(fix_id.as_str())))
            })
        });
        cap.completed_tools.insert("workholding_list".to_string());

        cap.passed = listed;
        cap.detail = format!("fixture_id={fix_id} listed={listed}");
        Ok(cap)
    }

    fn surface_workholding_vise_remove(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_wh_rem", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let mut cap = McpSurfaceActionCapture::default();

        let setup = project
            .setups
            .first()
            .ok_or_else(|| StepError::MissingState("primary setup".to_string()))?;
        let setup_id = setup.id.clone();
        let fix_id = setup
            .fixtures
            .first()
            .map(|f| f.id.clone())
            .ok_or_else(|| StepError::MissingState("seeded vise fixture".to_string()))?;

        let wh_rem = sess.call_tool_ok(
            "workholding_remove",
            json!({ "setup": setup_id, "fixture": fix_id }),
        )?;
        let removed_ok = wh_rem["removed_fixture_id"].as_str() == Some(fix_id.as_str());
        cap.completed_tools.insert("workholding_remove".to_string());

        let wh_list = sess.call_tool_ok("workholding_list", json!({ "setup": setup_id }))?;
        let fixture_count: usize = wh_list["setups"]
            .as_array()
            .map(|setups| {
                setups
                    .iter()
                    .map(|s| s["fixtures"].as_array().map_or(0, Vec::len))
                    .sum()
            })
            .unwrap_or(usize::MAX);
        cap.completed_tools.insert("workholding_list".to_string());

        cap.passed = removed_ok && fixture_count == 0;
        cap.detail =
            format!("removed={fix_id} removed_ok={removed_ok} fixture_count={fixture_count}");
        Ok(cap)
    }

    fn surface_keepout_add(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_ko_add", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let mut cap = McpSurfaceActionCapture::default();

        let ko_add = sess.call_tool_ok(
            "keepout_manage",
            json!({ "action": "add", "name": "Workflow Clamp Zone", "clearance_mm": 2.0 }),
        )?;
        let ko_id = ko_add["id"]
            .as_str()
            .or_else(|| ko_add["keepout_id"].as_str())
            .ok_or_else(|| {
                StepError::Assertion(format!("keepout_manage(add) missing id: {ko_add}"))
            })?
            .to_string();
        let ko_list = sess.call_tool_ok("keepout_manage", json!({ "action": "list" }))?;
        let listed = ko_list["keepouts"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|k| k["id"].as_str() == Some(ko_id.as_str())));
        cap.completed_tools.insert("keepout_manage".to_string());

        cap.passed = listed;
        cap.detail = format!("keepout_id={ko_id} listed={listed}");
        Ok(cap)
    }

    fn surface_keepout_remove(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_ko_rem", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let mut cap = McpSurfaceActionCapture::default();

        let ko_id = project
            .avoid_regions
            .first()
            .map(|k| k.id.clone())
            .ok_or_else(|| StepError::MissingState("seeded shared keep-out".to_string()))?;
        let _ = sess.call_tool_ok("keepout_manage", json!({ "action": "remove", "id": ko_id }))?;
        let ko_list = sess.call_tool_ok("keepout_manage", json!({ "action": "list" }))?;
        let count = ko_list["keepouts"].as_array().map_or(usize::MAX, Vec::len);
        cap.completed_tools.insert("keepout_manage".to_string());

        cap.passed = count == 0;
        cap.detail = format!("removed={ko_id} keepout_count={count}");
        Ok(cap)
    }

    fn surface_shop_catalogs_list(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_cat", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), false)?;
        let mut cap = McpSurfaceActionCapture::default();

        let mats = sess.call_tool_ok("materials_list", json!({}))?;
        let mat_count = mats["materials"].as_array().map_or(0, Vec::len);
        cap.completed_tools.insert("materials_list".to_string());

        let machines = sess.call_tool_ok("machines_manage", json!({ "action": "list" }))?;
        let mach_count = machines["machines"].as_array().map_or(0, Vec::len);
        cap.completed_tools.insert("machines_manage".to_string());

        let posts = sess.call_tool_ok("posts_manage", json!({ "action": "list" }))?;
        let post_count = posts["posts"].as_array().map_or(0, Vec::len);
        cap.completed_tools.insert("posts_manage".to_string());

        cap.material_count = mat_count;
        cap.machine_count = mach_count;
        cap.post_count = post_count;
        cap.passed = mat_count >= 13 && mach_count > 0 && post_count > 0;
        cap.detail = format!("materials={mat_count} machines={mach_count} posts={post_count}");
        Ok(cap)
    }

    fn surface_project_tool_add(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_tadd", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let mut cap = McpSurfaceActionCapture::default();

        let added_tool = sess.call_tool_ok(
            "tools_manage",
            json!({
                "action": "add",
                "scope": "project",
                "name": "Workflow Temp 6mm Flat",
                "kind": "flat",
                "diameter_mm": 6.0,
                "flute_length_mm": 18.0,
                "overall_length_mm": 50.0,
                "flutes": 3,
            }),
        )?;
        let temp_tool_id = added_tool["added_tool_id"]
            .as_str()
            .or_else(|| added_tool["tool_id"].as_str())
            .or_else(|| added_tool["id"].as_str())
            .ok_or_else(|| {
                StepError::Assertion(format!("tools_manage(add) missing tool_id: {added_tool}"))
            })?
            .to_string();
        cap.completed_tools.insert("tools_manage".to_string());

        let listed = sess.call_tool_ok("tools_list", json!({ "scope": "project" }))?;
        let found = listed["tools"].as_array().is_some_and(|arr| {
            arr.iter()
                .any(|t| t["id"].as_str() == Some(temp_tool_id.as_str()))
        });
        cap.completed_tools.insert("tools_list".to_string());

        cap.passed = found;
        cap.detail = format!("tool_id={temp_tool_id} listed={found}");
        Ok(cap)
    }

    fn surface_project_tool_remove_spare(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_trem", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let mut cap = McpSurfaceActionCapture::default();

        let spare_id = project
            .tools
            .iter()
            .find(|t| t.id.0 == "spare_unused_mill")
            .or_else(|| project.tools.last())
            .map(|t| t.id.0.clone())
            .ok_or_else(|| StepError::MissingState("seeded spare project tool".to_string()))?;

        let _ = sess.call_tool_ok(
            "tools_manage",
            json!({ "action": "remove", "scope": "project", "tool": spare_id }),
        )?;
        cap.completed_tools.insert("tools_manage".to_string());

        let listed = sess.call_tool_ok("tools_list", json!({ "scope": "project" }))?;
        let absent = listed["tools"].as_array().is_some_and(|arr| {
            arr.iter()
                .all(|t| t["id"].as_str() != Some(spare_id.as_str()))
        });
        cap.completed_tools.insert("tools_list".to_string());

        cap.passed = absent;
        cap.detail = format!("removed={spare_id} absent={absent}");
        Ok(cap)
    }

    fn surface_operation_add_facing(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_op_add", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let mut cap = McpSurfaceActionCapture::default();

        let setup_id = project
            .setups
            .first()
            .map(|s| s.id.clone())
            .unwrap_or_else(|| "setup_1".to_string());
        let op_added = sess.call_tool_ok(
            "op_add",
            json!({
                "setup": setup_id,
                "strategy": "facing",
                "name": "Workflow Facing",
            }),
        )?;
        let op_id = op_added["op_id"]
            .as_str()
            .ok_or_else(|| StepError::Assertion(format!("op_add missing op_id: {op_added}")))?
            .to_string();
        cap.completed_tools.insert("op_add".to_string());

        let op_insp = sess.call_tool_ok("op_inspect", json!({ "setup": setup_id, "op": op_id }))?;
        let insp_matched = op_insp["operation"]["id"].as_str() == Some(op_id.as_str());
        cap.completed_tools.insert("op_inspect".to_string());

        cap.passed = insp_matched;
        cap.detail = format!("op_id={op_id} inspected={insp_matched}");
        Ok(cap)
    }

    fn surface_operation_edit_facing(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_op_edit", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let mut cap = McpSurfaceActionCapture::default();

        let setup = project
            .setups
            .first()
            .ok_or_else(|| StepError::MissingState("primary setup".to_string()))?;
        let setup_id = setup.id.clone();
        let op_id = setup
            .operations
            .first()
            .map(|o| o.id.clone())
            .ok_or_else(|| StepError::MissingState("seeded facing operation".to_string()))?;

        let _ = sess.call_tool_ok(
            "op_edit",
            json!({ "setup": setup_id, "op": op_id, "name": "Workflow Facing Edited" }),
        )?;
        cap.completed_tools.insert("op_edit".to_string());

        let _ = sess.call_tool_ok(
            "op_select",
            json!({ "setup": setup_id, "op": op_id, "clear": true }),
        )?;
        cap.completed_tools.insert("op_select".to_string());

        let op_insp = sess.call_tool_ok("op_inspect", json!({ "setup": setup_id, "op": op_id }))?;
        let name_ok = op_insp["operation"]["name"].as_str() == Some("Workflow Facing Edited");
        cap.completed_tools.insert("op_inspect".to_string());

        cap.passed = name_ok;
        cap.detail = format!("op_id={op_id} name_ok={name_ok}");
        Ok(cap)
    }

    fn surface_operation_remove_facing(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_op_rem", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let mut cap = McpSurfaceActionCapture::default();

        let setup = project
            .setups
            .first()
            .ok_or_else(|| StepError::MissingState("primary setup".to_string()))?;
        let setup_id = setup.id.clone();
        let op_id = setup
            .operations
            .first()
            .map(|o| o.id.clone())
            .ok_or_else(|| StepError::MissingState("seeded facing operation".to_string()))?;

        let _ = sess.call_tool_ok(
            "op_manage",
            json!({ "action": "remove", "setup": setup_id, "op": op_id }),
        )?;
        cap.completed_tools.insert("op_manage".to_string());

        let op_list = sess.call_tool_ok("op_list", json!({ "setup": setup_id }))?;
        let count = op_list["operations"]
            .as_array()
            .map_or(usize::MAX, Vec::len);
        cap.completed_tools.insert("op_list".to_string());

        cap.passed = count == 0;
        cap.detail = format!("removed={op_id} op_count={count}");
        Ok(cap)
    }

    fn surface_advisor_and_validate(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_adv", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let mut cap = McpSurfaceActionCapture::default();

        let setup_id = project
            .setups
            .first()
            .map(|s| s.id.clone())
            .unwrap_or_else(|| "setup_1".to_string());
        let _ = sess.call_tool_ok(
            "op_add",
            json!({
                "setup": setup_id,
                "strategy": "facing",
                "name": "Advisor Facing",
            }),
        )?;
        let adv = sess.call_tool_ok("advisor_check", json!({ "setup": setup_id }))?;
        cap.completed_tools.insert("advisor_check".to_string());

        let val = sess.call_tool_ok("validate", json!({}))?;
        let diagnostics = serde_json::from_value(val["diagnostics"].clone()).unwrap_or_default();
        let val_report = ProjectValidationReport { diagnostics };
        let val_passed = val["passed"].as_bool().unwrap_or(false) && val_report.is_valid();
        cap.completed_tools.insert("validate".to_string());

        cap.advisor_ok = adv.is_object();
        cap.passed = cap.advisor_ok && val_passed;
        cap.detail = format!("advisor_ok={} validate_passed={val_passed}", cap.advisor_ok);
        cap.validation_report = Some(val_report);
        Ok(cap)
    }

    fn surface_verify_gcode(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_vg", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), false)?;
        let mut cap = McpSurfaceActionCapture::default();

        let gcode = "\
(T1 D=6.0 CR=0. - flat end mill)
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15
G1 Z-1.0 F300
G1 X20 Y0 F800
G0 Z15
M5
M30
";
        let bp = sess.call_tool_ok(
            "verify_gcode",
            json!({
                "gcode_text": gcode,
                "engine": "tri-dexel",
                "backend": "cpu",
            }),
        )?;
        let passed = bp["passed"].as_bool().unwrap_or(false);
        cap.completed_tools.insert("verify_gcode".to_string());
        cap.passed = passed;
        cap.detail = format!("verify_gcode_passed={passed}");
        Ok(cap)
    }

    fn surface_bundle_seed_packed(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_bseed", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path.clone()), Some(cfg_dir), true)?;
        let chipz_path = dir.join("workflow_bundle.chipz");
        let _ = sess.call_tool_ok(
            "project_save",
            json!({ "output_path": proj_path.display().to_string() }),
        )?;
        let _ = sess.call_tool_ok(
            "bundle_manage",
            json!({
                "action": "pack",
                "output_path": chipz_path.display().to_string(),
            }),
        )?;
        self.seed_dir = Some(dir);
        Ok(McpSurfaceActionCapture {
            passed: chipz_path.is_file(),
            detail: format!("seeded_bundle={}", chipz_path.display()),
            ..McpSurfaceActionCapture::default()
        })
    }

    fn surface_bundle_pack(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_s_bpack", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path.clone()), Some(cfg_dir), true)?;
        let mut cap = McpSurfaceActionCapture::default();

        let chipz_path = dir.join("workflow_bundle.chipz");
        let _ = sess.call_tool_ok(
            "project_save",
            json!({ "output_path": proj_path.display().to_string() }),
        )?;
        let _ = sess.call_tool_ok(
            "bundle_manage",
            json!({
                "action": "pack",
                "output_path": chipz_path.display().to_string(),
            }),
        )?;
        let exists = chipz_path.is_file();
        cap.completed_tools.insert("bundle_manage".to_string());
        cap.passed = exists;
        cap.detail = format!("packed_bundle_exists={exists}");
        Ok(cap)
    }

    fn surface_bundle_unpack(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let dir = self
            .seed_dir
            .clone()
            .ok_or_else(|| StepError::MissingState("seeded packed bundle directory".to_string()))?;
        let cfg_dir = dir.join("_cfg");
        let proj_path = dir.join("job.chip.toml");
        if !proj_path.is_file() {
            let _ = self.prepare_surface_workspace("bdd_mcp_s_bunpack", project, model_bytes)?;
        }
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let mut cap = McpSurfaceActionCapture::default();

        let chipz_path = dir.join("workflow_bundle.chipz");
        let unpack_dir = dir.join("workflow_unpacked");
        let unpacked = sess.call_tool_ok(
            "bundle_manage",
            json!({
                "action": "unpack",
                "source_path": chipz_path.display().to_string(),
                "output_path": unpack_dir.display().to_string(),
            }),
        )?;
        let unpacked_toml = unpacked["project_toml_path"].as_str().unwrap_or("");
        let exists = !unpacked_toml.is_empty() && Path::new(unpacked_toml).is_file();
        cap.completed_tools.insert("bundle_manage".to_string());
        cap.passed = exists;
        cap.detail = format!("unpacked_manifest_exists={exists}");
        Ok(cap)
    }

    fn surface_probe_readonly_mutations(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_p3_ro_mut", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), false)?;
        let original_manifest = sess.read_resource_text(URI_PROJECT_MANIFEST)?;

        let (edit_err, edit_payload) = sess.call_tool(
            "project_set_properties",
            json!({ "name": "Unauthorized Rename" }),
        )?;
        let (setup_err, setup_payload) = sess.call_tool(
            "setup_manage",
            json!({ "action": "add", "name": "Unauthorized Setup" }),
        )?;
        let edit_txt = edit_payload.to_string().to_ascii_lowercase();
        let setup_txt = setup_payload.to_string().to_ascii_lowercase();
        let manifest_after = sess.read_resource_text(URI_PROJECT_MANIFEST)?;

        let sec = McpReadOnlySecurityCapture {
            mutating_calls_refused: edit_err && setup_err,
            refused_with_write_guidance: (edit_txt.contains("allow-write")
                || edit_txt.contains("read-only")
                || edit_txt.contains("write"))
                && (setup_txt.contains("allow-write")
                    || setup_txt.contains("read-only")
                    || setup_txt.contains("write")),
            project_unmodified: manifest_after == original_manifest,
            ..McpReadOnlySecurityCapture::default()
        };
        Ok(McpSurfaceActionCapture {
            passed: sec.mutating_calls_refused
                && sec.refused_with_write_guidance
                && sec.project_unmodified,
            readonly_security: Some(sec),
            ..McpSurfaceActionCapture::default()
        })
    }

    fn surface_probe_path_traversal(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpSurfaceActionCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_p3_ro_esc", project, model_bytes)?;
        let outside_dir = self.alloc_workspace("bdd_mcp_outside_ws")?;
        let outside_nc = TempWorkspacePool::write_file(
            &outside_dir,
            "outside_secret.nc",
            b"G90 G21\nG0 X0 Y0 Z10\nM30\n",
        )?;

        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), false)?;
        let original_manifest = sess.read_resource_text(URI_PROJECT_MANIFEST)?;

        let (trav_err, _) = sess.call_tool(
            "verify_gcode",
            json!({ "gcode_path": "../../outside_traversal.nc" }),
        )?;
        let (escape_err, _) = sess.call_tool(
            "verify_gcode",
            json!({ "gcode_path": outside_nc.display().to_string() }),
        )?;
        let manifest_after = sess.read_resource_text(URI_PROJECT_MANIFEST)?;

        let sec = McpReadOnlySecurityCapture {
            traversal_path_refused: trav_err,
            sibling_escape_path_refused: escape_err,
            project_unmodified: manifest_after == original_manifest,
            ..McpReadOnlySecurityCapture::default()
        };
        Ok(McpSurfaceActionCapture {
            passed: sec.traversal_path_refused
                && sec.sibling_escape_path_refused
                && sec.project_unmodified,
            readonly_security: Some(sec),
            ..McpSurfaceActionCapture::default()
        })
    }

    pub(super) fn mcp_read_resources_impl(
        &mut self,
        kind: McpResourceKind,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        acc: &mut McpResourcesCapture,
    ) -> Result<(), StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_p2_resources", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), false)?;

        match kind {
            McpResourceKind::ProjectAndCatalog => {
                let listed = sess.rpc_ok("resources/list", json!({}))?;
                if let Some(arr) = listed["resources"].as_array() {
                    for r in arr {
                        if let Some(u) = r["uri"].as_str() {
                            acc.listed_static_uris.insert(u.to_string());
                        }
                    }
                }

                let manifest = sess.read_resource_text(URI_PROJECT_MANIFEST)?;
                acc.manifest_parsed_ok = ProjectDocument::from_toml_str(&manifest).is_ok();
                acc.read_static_uris
                    .insert(URI_PROJECT_MANIFEST.to_string());

                let summary: Value =
                    serde_json::from_str(&sess.read_resource_text(URI_PROJECT_SUMMARY)?)
                        .map_err(|e| StepError::Execution(format!("parse summary JSON: {e}")))?;
                acc.summary_has_project_name = summary["project_name"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty());
                acc.read_static_uris.insert(URI_PROJECT_SUMMARY.to_string());

                let mats: Value = serde_json::from_str(&sess.read_resource_text(URI_MATERIALS)?)
                    .map_err(|e| StepError::Execution(format!("parse materials JSON: {e}")))?;
                acc.material_count = mats.as_array().map_or(0, Vec::len);
                acc.read_static_uris.insert(URI_MATERIALS.to_string());

                let machs: Value = serde_json::from_str(&sess.read_resource_text(URI_MACHINES)?)
                    .map_err(|e| StepError::Execution(format!("parse machines JSON: {e}")))?;
                acc.machine_count = machs.as_array().map_or(0, Vec::len);
                acc.read_static_uris.insert(URI_MACHINES.to_string());

                let posts: Value = serde_json::from_str(&sess.read_resource_text(URI_POSTS)?)
                    .map_err(|e| StepError::Execution(format!("parse posts JSON: {e}")))?;
                acc.post_count = posts.as_array().map_or(0, Vec::len);
                acc.read_static_uris.insert(URI_POSTS.to_string());

                let tools: Value =
                    serde_json::from_str(&sess.read_resource_text(URI_TOOLS_GLOBAL)?)
                        .map_err(|e| StepError::Execution(format!("parse tools JSON: {e}")))?;
                acc.global_tool_count = tools.as_array().map_or(0, Vec::len);
                acc.read_static_uris.insert(URI_TOOLS_GLOBAL.to_string());

                let samples: Value =
                    serde_json::from_str(&sess.read_resource_text(URI_SAMPLES)?)
                        .map_err(|e| StepError::Execution(format!("parse samples JSON: {e}")))?;
                acc.sample_count = samples.as_array().map_or(0, Vec::len);
                acc.read_static_uris.insert(URI_SAMPLES.to_string());
            }
            McpResourceKind::SetupAndOperation => {
                let tpls = sess.rpc_ok("resources/templates/list", json!({}))?;
                if let Some(arr) = tpls["resourceTemplates"].as_array() {
                    for t in arr {
                        if let Some(u) = t["uriTemplate"].as_str() {
                            acc.listed_template_uris.insert(u.to_string());
                        }
                    }
                }

                let setup = project
                    .setups
                    .first()
                    .ok_or_else(|| StepError::Execution("project has no setup".to_string()))?;
                let op = setup
                    .operations
                    .first()
                    .ok_or_else(|| StepError::Execution("setup has no operation".to_string()))?;

                let setup_uri = format!("chipcutter://setup/{}", setup.id);
                let setup_val: Value = serde_json::from_str(&sess.read_resource_text(&setup_uri)?)
                    .map_err(|e| StepError::Execution(format!("parse setup resource JSON: {e}")))?;
                acc.setup_resource_id_matched = setup_val["id"].as_str() == Some(setup.id.as_str())
                    || setup_val["setup_id"].as_str() == Some(setup.id.as_str());

                let op_uri = format!("chipcutter://operation/{}/{}", setup.id, op.id);
                let op_val: Value = serde_json::from_str(&sess.read_resource_text(&op_uri)?)
                    .map_err(|e| {
                        StepError::Execution(format!("parse operation resource JSON: {e}"))
                    })?;
                acc.operation_resource_id_matched = op_val["operation"]["id"].as_str()
                    == Some(op.id.as_str())
                    || op_val["op_id"].as_str() == Some(op.id.as_str());
            }
        }
        Ok(())
    }

    pub(super) fn mcp_get_guided_prompts_impl(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpPromptsCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_p2_prompts", project, model_bytes)?;
        let mut sess = McpSession::start(Some(proj_path), Some(cfg_dir), false)?;
        let mut cap = McpPromptsCapture::default();

        let listed = sess.rpc_ok("prompts/list", json!({}))?;
        if let Some(arr) = listed["prompts"].as_array() {
            for p in arr {
                if let Some(name) = p["name"].as_str() {
                    cap.listed_prompt_names.insert(name.to_string());
                }
            }
        }

        let targets: &[(&str, Value, &str)] = &[
            (
                "setup-new-part",
                json!({ "model_path": "part.step", "machine": "milo-1.5", "material": "aluminum-6061-t6" }),
                "milo-1.5",
            ),
            (
                "diagnose-machinability",
                json!({ "setup": "setup_1", "op": "op_1" }),
                "setup_1",
            ),
            (
                "verify-and-post",
                json!({ "output_dir": "verified_gcode", "post": "grbl" }),
                "verified_gcode",
            ),
            (
                "two-sided-flip-setup",
                json!({ "method": "plate-flip-wizard", "flip_axis": "y" }),
                "plate-flip-wizard",
            ),
        ];

        let mut all_echo_ok = true;
        for (name, args, expected_needle) in targets {
            let res = sess.rpc_ok("prompts/get", json!({ "name": name, "arguments": args }))?;
            let msg_text = res["messages"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(|m| m["content"]["text"].as_str())
                .unwrap_or("")
                .to_string();
            if !msg_text.contains(expected_needle) {
                all_echo_ok = false;
            }
            cap.rendered_prompt_messages
                .push(((*name).to_string(), msg_text));
        }
        cap.parameter_echo_checks_passed = all_echo_ok;
        Ok(cap)
    }

    pub(super) fn mcp_probe_readonly_security_and_escapes_impl(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpReadOnlySecurityCapture, StepError> {
        let mut_res = self.surface_probe_readonly_mutations(project, model_bytes)?;
        let esc_res = self.surface_probe_path_traversal(project, model_bytes)?;
        let m = mut_res.readonly_security.unwrap_or_default();
        let e = esc_res.readonly_security.unwrap_or_default();
        Ok(McpReadOnlySecurityCapture {
            mutating_calls_refused: m.mutating_calls_refused,
            refused_with_write_guidance: m.refused_with_write_guidance,
            traversal_path_refused: e.traversal_path_refused,
            sibling_escape_path_refused: e.sibling_escape_path_refused,
            project_unmodified: m.project_unmodified && e.project_unmodified,
        })
    }

    pub(super) fn mcp_run_readonly_stdio_queries_impl(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<McpStdioTransportCapture, StepError> {
        let (_dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace("bdd_mcp_p3_stdio", project, model_bytes)?;
        let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
            initial_project: Some(proj_path),
            config_dir: Some(cfg_dir),
            allow_write: false,
        })
        .map_err(|e| StepError::Execution(format!("init stdio HeadlessMcpBackend: {e}")))?;
        let mut server = McpServer::new(backend);

        let frames = [
            json!({
                "jsonrpc": "2.0",
                "id": 101,
                "method": "initialize",
                "params": {
                    "protocolVersion": chip_mcp::MCP_PROTOCOL_VERSION,
                    "capabilities": {},
                    "clientInfo": { "name": "stdio-bdd-client", "version": "1.0" }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "method": "notifications/initialized"
            }),
            json!({ "jsonrpc": "2.0", "id": 102, "method": "tools/list" }),
            json!({ "jsonrpc": "2.0", "id": 103, "method": "resources/list" }),
            json!({ "jsonrpc": "2.0", "id": 104, "method": "prompts/list" }),
            json!({
                "jsonrpc": "2.0",
                "id": 105,
                "method": "tools/call",
                "params": { "name": "project_info", "arguments": {} }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 106,
                "method": "resources/read",
                "params": { "uri": URI_PROJECT_SUMMARY }
            }),
        ];
        let mut input_wire = String::new();
        for frame in &frames {
            input_wire.push_str(&frame.to_string());
            input_wire.push('\n');
        }

        let mut out_bytes = Vec::new();
        serve_stdio_with_io(
            &mut server,
            Cursor::new(input_wire.as_bytes()),
            &mut out_bytes,
        )
        .map_err(|e| StepError::Execution(format!("serve_stdio_with_io failed: {e}")))?;

        let out_text = String::from_utf8(out_bytes)
            .map_err(|e| StepError::Execution(format!("stdio output not UTF-8: {e}")))?;

        let mut cap = McpStdioTransportCapture {
            expected_project_name: project.project_name.clone(),
            ..McpStdioTransportCapture::default()
        };

        for line in out_text.lines().filter(|l| !l.trim().is_empty()) {
            let v: Value = serde_json::from_str(line)
                .map_err(|e| StepError::Execution(format!("parse stdio JSON line: {e}\n{line}")))?;
            let id = v["id"].as_i64().unwrap_or(0);
            if !v["error"].is_null() {
                return Err(StepError::Execution(format!(
                    "stdio JSON-RPC error for id={id}: {}",
                    v["error"]
                )));
            }
            let res = &v["result"];
            match id {
                101 => {
                    cap.initialize_ok = res["serverInfo"]["name"].as_str().is_some()
                        && res["protocolVersion"].as_str().is_some();
                }
                102 => cap.tools_count = res["tools"].as_array().map_or(0, Vec::len),
                103 => cap.resources_count = res["resources"].as_array().map_or(0, Vec::len),
                104 => cap.prompts_count = res["prompts"].as_array().map_or(0, Vec::len),
                105 => {
                    if let Some(txt) = res["content"][0]["text"].as_str()
                        && let Ok(info) = serde_json::from_str::<Value>(txt)
                    {
                        cap.project_info_name =
                            info["project_name"].as_str().unwrap_or("").to_string();
                    }
                }
                106 => {
                    if let Some(txt) = res["contents"][0]["text"].as_str()
                        && let Ok(summary) = serde_json::from_str::<Value>(txt)
                    {
                        cap.summary_resource_name =
                            summary["project_name"].as_str().unwrap_or("").to_string();
                    }
                }
                _ => {}
            }
        }
        Ok(cap)
    }
}
