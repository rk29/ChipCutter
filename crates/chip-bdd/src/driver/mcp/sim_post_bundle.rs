//! Validation, project opening, single/multi-setup simulation, G-code posting/build, and
//! `.chipz` bundle pack/unpack MCP driver implementations.

use std::{fs, path::Path};

use chip_cad::CadDocument;
use chip_machines::{MachineDefinition, export_machine_to_path};
use chip_post::PostOutputFile;
use chip_project::{
    BuildSummaryJson, ClExportBundle, ClExportOperation, ClExportSetup, ProjectDocument,
    ProjectSimReportJson, ProjectValidationReport,
};
use serde_json::json;

use crate::{
    driver::{
        DriverAllSetupsSimRequest, DriverBundleErrorKind, DriverBundleRoundtripOutcome,
        DriverPostRequest, DriverProjectOpenOutcome, DriverSimResult, DriverSimSetupRequest,
        DriverUnsafeBundleError, TempWorkspacePool,
        mcp::{
            McpDriver, McpSession, error_payload_text,
            json_dto::{ValidateReportMcpJson, sim_engine_mcp_arg, sim_resolution_mcp_arg},
            require_project_model_bytes, setup_id_at,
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
        let stl_export_path = req.export_stock_stl.then(|| dir.join("exported_stock.stl"));

        let mut args = json!({
            "setup": setup_id,
            "report_path": report_path.display().to_string(),
        });
        if let Some(obj) = args.as_object_mut() {
            if let Some(engine) = req.engine {
                obj.insert("engine".to_string(), json!(sim_engine_mcp_arg(engine)));
            }
            if let Some(resolution) = req.resolution {
                obj.insert(
                    "resolution".to_string(),
                    json!(sim_resolution_mcp_arg(resolution)),
                );
            }
            if let Some(backend_choice) = req.backend_choice {
                let backend_arg = match backend_choice {
                    chip_sim::SimComputeBackendChoice::Cpu => "cpu",
                    chip_sim::SimComputeBackendChoice::Auto => "auto",
                    chip_sim::SimComputeBackendChoice::Gpu => "gpu",
                };
                obj.insert("backend".to_string(), json!(backend_arg));
            }
            if req.tolerance_mm.is_some() || (req.verify_config.gouge_tol_mm - 0.05).abs() > 1e-6 {
                obj.insert("tolerance_mm".to_string(), json!(tol_mm));
            }
            if (req.verify_config.gouge_tol_mm - 0.05).abs() > 1e-6 {
                obj.insert(
                    "gouge_tol_mm".to_string(),
                    json!(req.verify_config.gouge_tol_mm),
                );
            }
        }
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
            if let Some(cl_ops) = req.cl_override {
                let setup = &req.project.setups[req.setup_idx];
                let mut bundle = ClExportBundle::new(req.project.project_name.clone());
                let mut op_ids = Vec::with_capacity(cl_ops.len());
                for (op_id, tp) in cl_ops {
                    let op_meta = setup.operations.iter().find(|o| &o.id == op_id);
                    let op_name = op_meta.map_or_else(|| op_id.clone(), |o| o.name.clone());
                    let op_kind = op_meta
                        .map_or_else(|| "Custom".to_string(), |o| o.kind.label().to_string());
                    op_ids.push(op_id.clone());
                    bundle.insert_operation(ClExportOperation {
                        setup_id: setup.id.clone(),
                        setup_name: setup.name.clone(),
                        op_id: op_id.clone(),
                        op_name,
                        op_kind,
                        toolpath: tp.clone(),
                    });
                }
                bundle.push_setup(ClExportSetup {
                    setup_id: setup.id.clone(),
                    setup_name: setup.name.clone(),
                    operation_ids: op_ids,
                });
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

        let parsed: ProjectSimReportJson = session.call_tool_typed("simulate", args)?;

        let report_raw = fs::read_to_string(&report_path).map_err(|e| {
            StepError::Assertion(format!(
                "MCP `simulate` with report_path did not write readable JSON file: {e}"
            ))
        })?;
        let report_file_parsed: ProjectSimReportJson =
            serde_json::from_str(&report_raw).map_err(|e| {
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
        self.last_sim_session = Some(session);
        let mut converted = DriverSimResult::from_report_json(setup_rep);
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
        req: DriverAllSetupsSimRequest<'_>,
    ) -> Result<Vec<DriverSimResult>, StepError> {
        require_project_model_bytes(
            req.project,
            req.model_bytes,
            req.extra_model_files,
            "simulate_all_setups",
        )?;
        let (_dir, _proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_sim_all",
            req.project,
            req.model_bytes,
            req.extra_model_files,
        )?;
        let has_carryover = req
            .project
            .setups
            .iter()
            .any(|s| s.carryover_from_setup_id.is_some());
        let mut args = json!({
            "all_setups": true,
        });
        if let Some(obj) = args.as_object_mut() {
            if let Some(engine) = req.engine {
                obj.insert("engine".to_string(), json!(sim_engine_mcp_arg(engine)));
            } else if has_carryover {
                obj.insert("engine".to_string(), json!("tri-dexel"));
            }
            if let Some(resolution) = req.resolution {
                obj.insert(
                    "resolution".to_string(),
                    json!(sim_resolution_mcp_arg(resolution)),
                );
            }
            if let Some(backend) = req.backend_choice {
                let backend_arg = match backend {
                    chip_sim::SimComputeBackendChoice::Cpu => "cpu",
                    chip_sim::SimComputeBackendChoice::Auto => "auto",
                    chip_sim::SimComputeBackendChoice::Gpu => "gpu",
                };
                obj.insert("backend".to_string(), json!(backend_arg));
            }
            if (req.verify_config.gouge_tol_mm - 0.05).abs() > 1e-6 {
                obj.insert(
                    "gouge_tol_mm".to_string(),
                    json!(req.verify_config.gouge_tol_mm),
                );
            }
        }
        let parsed: ProjectSimReportJson = session.call_tool_typed("simulate", args)?;
        if !parsed.passed {
            return Err(StepError::Assertion(
                "MCP `simulate(all_setups=true)` reported passed=false".to_string(),
            ));
        }
        if has_carryover && parsed.cumulative_error_report.is_none() {
            return Err(StepError::Assertion(
                "MCP `simulate(all_setups=true)` missing `cumulative_error_report`".to_string(),
            ));
        }
        self.last_sim_session = Some(session);
        Ok(parsed
            .setups
            .into_iter()
            .map(DriverSimResult::from_report_json)
            .collect())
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
        let summary: BuildSummaryJson = serde_json::from_str(&summary_text)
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

    pub(super) fn run_standalone_backplot_impl(
        &mut self,
        req: &crate::driver::DriverBackplotRequest<'_>,
    ) -> Result<crate::driver::BackplotRunObservation, StepError> {
        use chip_mcp::{
            HeadlessMcpBackend, HeadlessMcpConfig, JsonRpcId, JsonRpcRequest, McpDispatchOutcome,
            McpServer,
        };
        use chip_project::BackplotToolBinding;
        use serde_json::Value;

        let tmp = crate::driver::backplot_shared::ScopedBackplotTempDir::new("mcp")?;
        let nc_name = format!("{}.nc", req.label.replace(' ', "_"));
        let nc_path = tmp.0.join(&nc_name);
        fs::write(&nc_path, req.gcode_text)
            .map_err(|e| StepError::Execution(format!("write temp G-code: {e}")))?;

        let engine_str = match req.engine {
            chip_sim::SimEngineKind::Heightmap => "heightmap",
            chip_sim::SimEngineKind::TriDexel => "tri-dexel",
        };
        let backend_str = match req.backend_choice {
            chip_sim::SimComputeBackendChoice::Cpu => "cpu",
            chip_sim::SimComputeBackendChoice::Auto => "auto",
            chip_sim::SimComputeBackendChoice::Gpu => "gpu",
        };
        let resolution_str = match req.resolution {
            chip_sim::SimResolution::Standard => "standard",
            chip_sim::SimResolution::Fine => "fine",
            chip_sim::SimResolution::Ultra => "ultra",
        };

        let mut args = json!({
            "gcode_path": nc_name,
            "engine": engine_str,
            "backend": backend_str,
            "resolution": resolution_str,
        });
        if let Some(obj) = args.as_object_mut() {
            if !req.tool_overrides.is_empty() {
                let tools_arr: Vec<Value> = req
                    .tool_overrides
                    .iter()
                    .map(|(&tnum, binding)| match binding {
                        BackplotToolBinding::Spec {
                            diameter_mm,
                            flute_length_mm,
                            stickout_length_mm,
                            shank_diameter_mm,
                            corner_radius_mm,
                            is_ball,
                            is_tapered_ball,
                            is_drill,
                            is_chamfer,
                            tip_diameter_mm,
                            included_angle_deg,
                            taper_angle_deg,
                            name,
                        } => {
                            let kind = if *is_tapered_ball {
                                "tapered_ball"
                            } else if *is_ball {
                                "ball"
                            } else if *is_drill {
                                "drill"
                            } else if *is_chamfer {
                                "chamfer"
                            } else if corner_radius_mm.is_some_and(|r| r > 0.0) {
                                "bull"
                            } else {
                                "flat"
                            };
                            let mut entry = serde_json::Map::new();
                            entry.insert("tool_number".to_string(), json!(tnum));
                            entry.insert("diameter_mm".to_string(), json!(diameter_mm));
                            entry.insert("type".to_string(), json!(kind));
                            if let Some(v) = flute_length_mm {
                                entry.insert("flute_length_mm".to_string(), json!(v));
                            }
                            if let Some(v) = stickout_length_mm {
                                entry.insert("stickout_length_mm".to_string(), json!(v));
                            }
                            if let Some(v) = shank_diameter_mm {
                                entry.insert("shank_diameter_mm".to_string(), json!(v));
                            }
                            if let Some(v) = corner_radius_mm {
                                entry.insert("corner_radius_mm".to_string(), json!(v));
                            }
                            if let Some(v) = tip_diameter_mm {
                                entry.insert("tip_diameter_mm".to_string(), json!(v));
                            }
                            if let Some(v) = included_angle_deg {
                                entry.insert("included_angle_deg".to_string(), json!(v));
                            }
                            if let Some(v) = taper_angle_deg {
                                entry.insert("taper_angle_deg".to_string(), json!(v));
                            }
                            if let Some(n) = name {
                                entry.insert("name".to_string(), json!(n));
                            }
                            Value::Object(entry)
                        }
                        BackplotToolBinding::Tool(t) => {
                            let kind = match t.geometry {
                                chip_tools::CutterGeometry::BallEndmill { .. } => "ball",
                                chip_tools::CutterGeometry::TwistDrill { .. } => "drill",
                                chip_tools::CutterGeometry::ChamferMill { .. } => "chamfer",
                                chip_tools::CutterGeometry::BullNoseEndmill { .. } => "bull",
                                _ => "flat",
                            };
                            let mut entry = serde_json::Map::new();
                            entry.insert("tool_number".to_string(), json!(tnum));
                            entry.insert(
                                "diameter_mm".to_string(),
                                json!(t.geometry.cutting_diameter_mm()),
                            );
                            entry.insert(
                                "flute_length_mm".to_string(),
                                json!(t.geometry.flute_length_mm()),
                            );
                            entry.insert(
                                "stickout_length_mm".to_string(),
                                json!(t.stickout_length_mm),
                            );
                            entry.insert("type".to_string(), json!(kind));
                            entry.insert("name".to_string(), json!(t.name));
                            Value::Object(entry)
                        }
                    })
                    .collect();
                obj.insert("tools".to_string(), Value::Array(tools_arr));
            }
            if let Some(lib) = req.tool_library {
                let lib_name = "backplot_tools.toml";
                let lib_path = tmp.0.join(lib_name);
                let lib_toml = toml::to_string_pretty(lib)
                    .map_err(|e| StepError::Execution(format!("serialize tool library: {e}")))?;
                fs::write(&lib_path, lib_toml)
                    .map_err(|e| StepError::Execution(format!("write tool library: {e}")))?;
                obj.insert("tool_library_path".to_string(), json!(lib_name));
            }
            if let Some(mid) = req.machine_id {
                obj.insert("machine".to_string(), json!(mid));
            }
            match req.stock {
                chip_project::BackplotStockSpec::AutoFit { .. } => {}
                chip_project::BackplotStockSpec::Box { min_wcs, max_wcs } => {
                    obj.insert(
                        "stock".to_string(),
                        json!({
                            "mode": "box",
                            "min_wcs": [min_wcs.x, min_wcs.y, min_wcs.z],
                            "max_wcs": [max_wcs.x, max_wcs.y, max_wcs.z],
                        }),
                    );
                }
                chip_project::BackplotStockSpec::BoxCentered { size_mm, z_top_mm } => {
                    obj.insert(
                        "stock".to_string(),
                        json!({
                            "mode": "box_centered",
                            "size_mm": [size_mm.x, size_mm.y, size_mm.z],
                            "z_top_mm": z_top_mm,
                        }),
                    );
                }
                chip_project::BackplotStockSpec::Cylinder {
                    axis,
                    diameter_mm,
                    length_mm,
                    center_wcs,
                } => {
                    let ax = match axis {
                        chip_cam::StockAxis::X => "x",
                        chip_cam::StockAxis::Y => "y",
                        chip_cam::StockAxis::Z => "z",
                    };
                    obj.insert(
                        "stock".to_string(),
                        json!({
                            "mode": "cylinder",
                            "axis": ax,
                            "diameter_mm": diameter_mm,
                            "length_mm": length_mm,
                            "center_wcs": [center_wcs.x, center_wcs.y, center_wcs.z],
                        }),
                    );
                }
            }
            if let Some(bytes) = req.target_stl_bytes {
                let target_name = "ref_target.stl";
                let p = tmp.0.join(target_name);
                fs::write(&p, bytes)
                    .map_err(|e| StepError::Execution(format!("write temp STL: {e}")))?;
                obj.insert("target_path".to_string(), json!(target_name));
            }
        }

        let cfg_dir = tmp.0.join("_cfg");
        let mut backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
            initial_project: None,
            config_dir: Some(cfg_dir),
            allow_write: false,
        })
        .map_err(|e| StepError::Execution(format!("init MCP backplot backend: {e}")))?;
        backend.state_mut().context.project_dir = Some(tmp.0.clone());
        let mut server = McpServer::new(backend);
        let rpc = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(JsonRpcId::Number(1)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "verify_gcode",
                "arguments": args,
            })),
        };
        let resp = match server.handle_request(rpc) {
            McpDispatchOutcome::Response(r) => r,
            McpDispatchOutcome::NotificationAccepted => {
                return Err(StepError::Execution(
                    "MCP verify_gcode returned no JSON-RPC response".to_string(),
                ));
            }
        };
        if let Some(err) = resp.error {
            return Err(StepError::Execution(format!(
                "MCP verify_gcode JSON-RPC error: {} ({})",
                err.message, err.code
            )));
        }
        let result = resp
            .result
            .ok_or_else(|| StepError::Execution("MCP verify_gcode missing 'result'".to_string()))?;
        let is_err = result
            .get("isError")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let text = result["content"]
            .as_array()
            .and_then(|arr| arr.first())
            .and_then(|c| c.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if is_err {
            return Err(StepError::Execution(format!(
                "MCP verify_gcode tool error: {text}"
            )));
        }
        let payload: Value = serde_json::from_str(text).map_err(|e| {
            StepError::Execution(format!("MCP verify_gcode returned non-JSON: {e}\n{text}"))
        })?;
        let exit_code = if payload["passed"].as_bool().unwrap_or(false) {
            0
        } else {
            1
        };
        crate::driver::backplot_shared::parse_cli_json_observation(req.label, &payload, exit_code)
    }

    pub(super) fn attempt_open_invalid_gcode_file_impl(
        &mut self,
        path: &Path,
    ) -> Result<Option<String>, StepError> {
        use chip_mcp::{
            HeadlessMcpBackend, HeadlessMcpConfig, JsonRpcId, JsonRpcRequest, McpDispatchOutcome,
            McpServer,
        };
        use serde_json::Value;

        let parent = path
            .parent()
            .ok_or_else(|| StepError::Execution("invalid gcode path has no parent".to_string()))?
            .to_path_buf();
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| StepError::Execution("invalid gcode filename".to_string()))?
            .to_string();
        let cfg_dir = self.alloc_config_dir("bdd_mcp_invalid_gcode")?;
        let mut backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
            initial_project: None,
            config_dir: Some(cfg_dir),
            allow_write: false,
        })
        .map_err(|e| StepError::Execution(format!("init MCP backend: {e}")))?;
        backend.state_mut().context.project_dir = Some(parent);
        let mut server = McpServer::new(backend);
        let req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(JsonRpcId::Number(1)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "verify_gcode",
                "arguments": { "gcode_path": file_name },
            })),
        };
        match server.handle_request(req) {
            McpDispatchOutcome::Response(resp) => {
                if let Some(err) = resp.error {
                    Ok(Some(err.message))
                } else if let Some(res) = resp.result {
                    let is_err = res.get("isError").and_then(Value::as_bool).unwrap_or(false);
                    let text = res["content"]
                        .as_array()
                        .and_then(|a| a.first())
                        .and_then(|c| c.get("text"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    Ok(if is_err { Some(text) } else { None })
                } else {
                    Ok(None)
                }
            }
            McpDispatchOutcome::NotificationAccepted => Ok(None),
        }
    }
}
