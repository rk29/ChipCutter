//! Validation, project opening, single/multi-setup simulation, G-code posting/build, and
//! `.chipz` bundle pack/unpack MCP driver implementations.

use std::{collections::BTreeMap, fs, path::Path};

use chip_cad::CadDocument;
use chip_machines::{MachineDefinition, export_machine_to_path};
use chip_post::PostOutputFile;
use chip_project::{ProjectDocument, ProjectValidationReport, ToolpathCache};
use serde_json::{Value, json};

use crate::{
    driver::{
        DriverBundleErrorKind, DriverBundleRoundtripOutcome, DriverPostRequest,
        DriverProjectOpenOutcome, DriverSimResult, DriverSimSetupRequest, DriverUnsafeBundleError,
        TempWorkspacePool,
        mcp::{
            McpDriver, McpSession, error_payload_text,
            json_dto::{
                BuildSummaryMcpJson, ClBundleMcpJson, ClBundleOpMcpJson, ProjectSimReportMcpJson,
                ValidateReportMcpJson, convert_sim_report, sim_engine_mcp_arg,
                sim_resolution_mcp_arg,
            },
            require_model_bytes, require_project_model_bytes, setup_id_at,
        },
    },
    registry::StepError,
};

impl McpDriver {
    pub(super) fn validate_project_impl(
        &mut self,
        project: &ProjectDocument,
        project_dir: Option<&Path>,
        _cad_doc: Option<&CadDocument>,
        model_bytes: Option<(&str, &[u8])>,
        machine_override: Option<&MachineDefinition>,
    ) -> Result<ProjectValidationReport, StepError> {
        let (dir, proj_path, cfg_dir) = if let Some(existing_dir) = project_dir {
            let p = existing_dir.join("mcp_validate.chip.toml");
            project
                .save_to_path(&p)
                .map_err(|e| StepError::Execution(format!("save project for MCP validate: {e}")))?;
            let cfg = self.alloc_config_dir("bdd_mcp_val_cfg")?;
            (existing_dir.to_path_buf(), p, cfg)
        } else {
            self.write_project_and_optional_model("bdd_mcp_validate", project, model_bytes)?
        };

        let mut session = McpSession::start(Some(proj_path), Some(cfg_dir), true)?;
        let mut machine_arg_owned = None;
        if let Some(m) = machine_override {
            if m.is_builtin {
                let list_val =
                    session.call_tool_ok("machines_manage", json!({ "action": "list" }))?;
                let listed = list_val["machines"]
                    .as_array()
                    .is_some_and(|arr| arr.iter().any(|item| item["id"].as_str() == Some(&m.id)));
                if !listed {
                    return Err(StepError::Assertion(format!(
                        "MCP `machines_manage(list)` did not list built-in machine '{}'",
                        m.id
                    )));
                }
                let insp_val = session.call_tool_ok(
                    "machines_manage",
                    json!({ "action": "inspect", "id": m.id }),
                )?;
                if insp_val["name"].as_str() != Some(m.name.as_str()) {
                    return Err(StepError::Assertion(format!(
                        "MCP `machines_manage(inspect)` for '{}' did not match name '{}'",
                        m.id, m.name
                    )));
                }
                machine_arg_owned = Some(m.id.clone());
            } else {
                let m_path = dir.join(format!("{}.machine.toml", m.id));
                export_machine_to_path(m, &m_path)
                    .map_err(|e| StepError::Execution(format!("export machine override: {e}")))?;
                machine_arg_owned = Some(m_path.to_string_lossy().into_owned());
            }
        }

        let mut args = json!({});
        if let Some(ref m_arg) = machine_arg_owned
            && let Some(obj) = args.as_object_mut()
        {
            obj.insert("machine".to_string(), json!(m_arg));
        }
        let parsed: ValidateReportMcpJson = session.call_tool_typed("validate", args)?;
        Ok(ProjectValidationReport {
            diagnostics: parsed.diagnostics,
        })
    }

    pub(super) fn open_project_file_impl(
        &mut self,
        path: &Path,
    ) -> Result<DriverProjectOpenOutcome, StepError> {
        let cfg_dir = self.alloc_config_dir("bdd_mcp_open_proj")?;
        let mut session = McpSession::start(None, Some(cfg_dir), true)?;
        let (is_err, payload) = session.call_tool(
            "project_open",
            json!({ "path": path.display().to_string() }),
        )?;
        if !is_err {
            let loaded = session.read_project_manifest()?;
            return Ok(DriverProjectOpenOutcome::Loaded(Box::new(loaded)));
        }
        let msg = error_payload_text(&payload);
        let lower = msg.to_ascii_lowercase();
        if lower.contains("unsupported") && lower.contains("schema version") {
            let found = msg
                .split("schema version")
                .nth(1)
                .and_then(|s| s.split_whitespace().next())
                .and_then(|tok| tok.parse::<u32>().ok());
            Ok(DriverProjectOpenOutcome::UnsupportedVersion {
                found,
                message: msg,
            })
        } else if lower.contains("parse") || lower.contains("toml") {
            Ok(DriverProjectOpenOutcome::ParseError(msg))
        } else {
            Ok(DriverProjectOpenOutcome::OtherError(msg))
        }
    }

    pub(super) fn simulate_setup_impl(
        &mut self,
        req: DriverSimSetupRequest<'_>,
    ) -> Result<DriverSimResult, StepError> {
        require_project_model_bytes(
            req.project,
            req.model_bytes,
            req.extra_model_files,
            "simulate_setup",
        )?;
        let (dir, _proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_sim_setup",
            req.project,
            req.model_bytes,
            req.extra_model_files,
        )?;
        let report_path = dir.join("sim_report.json");
        let setup_id = setup_id_at(req.project, req.setup_idx)?;
        let tol_mm = req.tolerance_mm.unwrap_or(req.verify_config.gouge_tol_mm);

        let backend_arg = match req.backend_choice {
            chip_sim::SimComputeBackendChoice::Cpu => "cpu",
            chip_sim::SimComputeBackendChoice::Auto => "auto",
            chip_sim::SimComputeBackendChoice::Gpu => "gpu",
        };
        let stl_export_path = req.export_stock_stl.then(|| dir.join("exported_stock.stl"));

        let mut args = json!({
            "setup": setup_id,
            "engine": sim_engine_mcp_arg(req.engine),
            "resolution": sim_resolution_mcp_arg(req.resolution),
            "backend": backend_arg,
            "tolerance_mm": tol_mm,
            "gouge_tol_mm": req.verify_config.gouge_tol_mm,
            "report_path": report_path.display().to_string(),
        });
        if let Some(ref stl_p) = stl_export_path
            && let Some(obj) = args.as_object_mut()
        {
            obj.insert(
                "export_stock_stl".to_string(),
                json!(stl_p.display().to_string()),
            );
        }
        if let Some(obj) = args.as_object_mut() {
            if req.initial_stock_from_part {
                obj.insert("initial_stock_from_part".to_string(), json!(true));
            }
            if req.smooth_preview {
                obj.insert("smooth_preview".to_string(), json!(true));
            }
            if req.surface_finish {
                obj.insert("surface_finish".to_string(), json!(true));
            }
            if req.verify_tabs {
                obj.insert("verify_tabs".to_string(), json!(true));
            }
            if !req.probe_rays.is_empty() {
                let rays: Vec<Value> = req
                    .probe_rays
                    .iter()
                    .map(|&(o, d)| {
                        json!({
                            "origin": [o.x, o.y, o.z],
                            "dir": [d.x, d.y, d.z],
                        })
                    })
                    .collect();
                obj.insert("probe_rays".to_string(), json!(rays));
            }
            if !req.rotary_u_zones.is_empty() {
                let zones: Vec<Value> = req
                    .rotary_u_zones
                    .iter()
                    .map(|&(lo, hi)| json!({ "u_min_mm": lo, "u_max_mm": hi }))
                    .collect();
                obj.insert("rotary_u_zones".to_string(), json!(zones));
            }
            if let Some(cl_ops) = req.cl_override {
                let setup = &req.project.setups[req.setup_idx];
                let mut ops_map = BTreeMap::new();
                for (op_id, tp) in cl_ops {
                    ops_map.insert(
                        op_id.clone(),
                        ClBundleOpMcpJson {
                            setup_id: setup.id.clone(),
                            op_id: op_id.clone(),
                            toolpath: tp.clone(),
                        },
                    );
                }
                let bundle = ClBundleMcpJson {
                    schema_version: 1,
                    project_name: req.project.project_name.clone(),
                    operations: ops_map,
                };
                let cl_json = serde_json::to_string_pretty(&bundle).map_err(|e| {
                    StepError::Execution(format!("serialize cl_override bundle: {e}"))
                })?;
                let cl_path =
                    TempWorkspacePool::write_file(&dir, "cl_override.json", cl_json.as_bytes())?;
                obj.insert(
                    "cl_bundle_path".to_string(),
                    json!(cl_path.display().to_string()),
                );
            }
        }

        let parsed: ProjectSimReportMcpJson = session.call_tool_typed("simulate", args)?;

        let report_raw = fs::read_to_string(&report_path).map_err(|e| {
            StepError::Assertion(format!(
                "MCP `simulate` with report_path did not write readable JSON file: {e}"
            ))
        })?;
        let report_file_parsed: ProjectSimReportMcpJson = serde_json::from_str(&report_raw)
            .map_err(|e| {
                StepError::Assertion(format!("MCP `simulate` wrote invalid report JSON: {e}"))
            })?;
        if report_file_parsed.passed != parsed.passed {
            return Err(StepError::Assertion(
                "MCP `simulate` report_path file disagrees with returned JSON".to_string(),
            ));
        }

        let setup_rep = parsed.setups.into_iter().next().ok_or_else(|| {
            StepError::Assertion(format!(
                "MCP `simulate` for setup '{setup_id}' returned 0 setup reports"
            ))
        })?;
        if let Some(err_rep) = &setup_rep.error_report {
            if err_rep.total_error_volume_mm3 < 0.0 || err_rep.rms_error_mm < 0.0 {
                return Err(StepError::Assertion(format!(
                    "MCP `simulate` emitted negative error metrics: {err_rep:?}"
                )));
            }
            if !req.project.setups[req.setup_idx].operations.is_empty()
                && req.cl_override.is_none()
                && err_rep.per_operation.is_empty()
            {
                return Err(StepError::Assertion(
                    "MCP `simulate` error_report missing `per_operation` entries".to_string(),
                ));
            }
        }
        let mut converted = convert_sim_report(setup_rep);
        if let Some(ref stl_p) = stl_export_path {
            let stl_bytes = fs::read(stl_p).map_err(|e| {
                StepError::Assertion(format!(
                    "MCP `simulate` with export_stock_stl did not write readable STL file: {e}"
                ))
            })?;
            converted.exported_stock_stl_bytes = Some(stl_bytes);
        }
        Ok(converted)
    }

    pub(super) fn simulate_all_setups_impl(
        &mut self,
        project: &mut ProjectDocument,
        _cad_doc: &CadDocument,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<Vec<DriverSimResult>, StepError> {
        let (model_name, bytes) = require_model_bytes(model_bytes, "simulate_all_setups")?;
        let (_dir, _proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_sim_all",
            project,
            Some((model_name, bytes)),
            None,
        )?;
        let parsed: ProjectSimReportMcpJson = session.call_tool_typed(
            "simulate",
            json!({
                "engine": "tri-dexel",
                "backend": "cpu",
                "all_setups": true,
            }),
        )?;
        if !parsed.passed {
            return Err(StepError::Assertion(
                "MCP `simulate(all_setups=true)` reported passed=false".to_string(),
            ));
        }
        if parsed.cumulative_error_report.is_none() {
            return Err(StepError::Assertion(
                "MCP `simulate(all_setups=true)` missing `cumulative_error_report`".to_string(),
            ));
        }
        Ok(parsed.setups.into_iter().map(convert_sim_report).collect())
    }

    pub(super) fn post_project_setup_impl(
        &mut self,
        req: DriverPostRequest<'_>,
    ) -> Result<Result<Vec<PostOutputFile>, String>, StepError> {
        require_project_model_bytes(
            req.project,
            req.model_bytes,
            req.extra_model_files,
            "post_project_setup",
        )?;
        let (dir, _proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_build",
            req.project,
            req.model_bytes,
            req.extra_model_files,
        )?;
        let out_dir = dir.join("gcode_out");

        let post_arg = if req.post_profile.is_builtin {
            req.post_profile.id.clone()
        } else {
            let toml_text = toml::to_string_pretty(req.post_profile)
                .map_err(|e| StepError::Execution(format!("serialize custom post profile: {e}")))?;
            let post_path = TempWorkspacePool::write_file(
                &dir,
                &format!("{}.post.toml", req.post_profile.id),
                toml_text.as_bytes(),
            )?;
            post_path.to_string_lossy().into_owned()
        };

        let setup_id = setup_id_at(req.project, req.setup_idx)?;
        let (is_err, payload) = session.call_tool(
            "build_gcode",
            json!({
                "output_dir": out_dir.display().to_string(),
                "setup": setup_id,
                "post": post_arg,
                "allow_warnings": true,
            }),
        )?;
        if is_err {
            return Ok(Err(error_payload_text(&payload)));
        }

        let summary_text = fs::read_to_string(out_dir.join("build_summary.json")).map_err(|e| {
            StepError::Assertion(format!(
                "MCP `build_gcode` succeeded but did not write build_summary.json: {e}"
            ))
        })?;
        let summary: BuildSummaryMcpJson = serde_json::from_str(&summary_text)
            .map_err(|e| StepError::Assertion(format!("parse build_summary.json failed: {e}")))?;

        let mut files = Vec::with_capacity(summary.files.len());
        for entry in summary.files {
            let content = fs::read_to_string(out_dir.join(&entry.filename)).map_err(|e| {
                StepError::Assertion(format!(
                    "read emitted G-code file '{}': {e}",
                    entry.filename
                ))
            })?;
            files.push(PostOutputFile {
                filename: entry.filename,
                content,
                line_count: entry.line_count,
                max_line_chars: entry.max_line_chars,
                tool_numbers: entry.tool_numbers,
                operation_names: entry.operation_names,
                est_time_sec: entry.est_time_sec,
                warnings: entry.warnings,
            });
        }

        Ok(Ok(files))
    }

    pub(super) fn pack_and_unpack_bundle_impl(
        &mut self,
        _project: &ProjectDocument,
        src_dir: &Path,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<DriverBundleRoundtripOutcome, StepError> {
        let cfg_dir = self.alloc_config_dir("bdd_mcp_bundle")?;
        let proj_path = src_dir.join("job.chip.toml");
        let mut session = McpSession::start(None, Some(cfg_dir), true)?;

        let _ = session.call_tool_ok(
            "bundle_manage",
            json!({
                "action": "pack",
                "source_path": proj_path.display().to_string(),
                "output_path": archive_path.display().to_string(),
            }),
        )?;

        // Open and validate directly from the packed `.chipz` archive via MCP.
        let _ = session.call_tool_ok(
            "project_open",
            json!({ "path": archive_path.display().to_string() }),
        )?;
        let val = session.call_tool_ok("validate", json!({}))?;
        if val["passed"].as_bool() != Some(true) {
            return Err(StepError::Assertion(format!(
                "MCP `validate` failed on packed .chipz archive: {val}"
            )));
        }

        let _ = session.call_tool_ok(
            "bundle_manage",
            json!({
                "action": "unpack",
                "source_path": archive_path.display().to_string(),
                "output_path": extract_dir.display().to_string(),
            }),
        )?;

        let unpacked_project = ProjectDocument::load_from_path(
            &extract_dir.join("project.chip.toml"),
        )
        .map_err(|e| StepError::Execution(format!("reload unpacked project.chip.toml: {e}")))?;

        let count_files = |sub: &str| -> usize {
            fs::read_dir(extract_dir.join(sub))
                .map(|rd| rd.filter_map(Result::ok).count())
                .unwrap_or(0)
        };

        Ok(DriverBundleRoundtripOutcome {
            model_count: count_files("models"),
            custom_post_count: count_files("posts"),
            custom_machine_count: count_files("machines"),
            unpacked_project,
            extract_dir: extract_dir.to_path_buf(),
        })
    }

    pub(super) fn attempt_unpack_bundle_impl(
        &mut self,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<Result<(), DriverUnsafeBundleError>, StepError> {
        let cfg_dir = self.alloc_config_dir("bdd_mcp_bundle_unsafe")?;
        let mut session = McpSession::start(None, Some(cfg_dir), true)?;
        let (is_err, payload) = session.call_tool(
            "bundle_manage",
            json!({
                "action": "unpack",
                "source_path": archive_path.display().to_string(),
                "output_path": extract_dir.display().to_string(),
            }),
        )?;
        if !is_err {
            return Ok(Ok(()));
        }
        let msg = error_payload_text(&payload);
        let lower = msg.to_ascii_lowercase();
        let is_unsafe_path = lower.contains("unsafe")
            || lower.contains("zip-slip")
            || lower.contains("traversal")
            || lower.contains("absolute path");
        let kind = DriverBundleErrorKind::classify_message(&msg);
        Ok(Err(DriverUnsafeBundleError {
            is_unsafe_path: is_unsafe_path || kind == DriverBundleErrorKind::UnsafePath,
            kind,
            message: msg,
        }))
    }
}
