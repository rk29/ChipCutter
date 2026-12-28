//! Validation, project opening, single/multi-setup simulation, G-code posting/build, and
//! `.chipz` bundle pack/unpack CLI actions.

use std::{collections::BTreeMap, fs, path::Path};

use chip_cad::CadDocument;
use chip_cli::CliRunOutput;
use chip_machines::{MachineDefinition, export_machine_to_path};
use chip_post::PostOutputFile;
use chip_project::{ProjectDocument, ProjectValidationReport};

use crate::{
    driver::{
        DriverAllSetupsSimRequest, DriverBundleErrorKind, DriverBundleRoundtripOutcome,
        DriverPostRequest, DriverProjectOpenOutcome, DriverSimResult, DriverSimSetupRequest,
        DriverUnsafeBundleError, TempWorkspacePool,
        cli::{
            CliDriver, cli_error_text,
            json_dto::{
                BuildSummaryCliJson, ClExportBundleCliJson, ClExportOperationCliJson,
                ClExportSetupCliJson, ProjectSimReportCliJson, ValidateReportCliJson,
                convert_sim_report, sim_engine_cli_arg, sim_resolution_cli_arg,
            },
            parse_cli_json, reload_project, require_project_model_bytes, run_cli, run_cli_json,
            run_cli_ok, setup_id_at,
        },
    },
    registry::StepError,
};

impl CliDriver {
    pub(super) fn validate_project_impl(
        &mut self,
        project: &ProjectDocument,
        project_dir: Option<&Path>,
        _cad_doc: Option<&CadDocument>,
        model_bytes: Option<(&str, &[u8])>,
        machine_override: Option<&MachineDefinition>,
    ) -> Result<ProjectValidationReport, StepError> {
        let (dir, proj_path) = if let Some(existing_dir) = project_dir {
            let p = existing_dir.join("cli_validate.chip.toml");
            project
                .save_to_path(&p)
                .map_err(|e| StepError::Execution(format!("save project for CLI validate: {e}")))?;
            (existing_dir.to_path_buf(), p)
        } else {
            self.write_project_and_optional_model("bdd_cli_validate", project, model_bytes)?
        };

        let proj_arg = proj_path.to_string_lossy();
        let mut machine_arg_owned = None;

        if let Some(m) = machine_override {
            // Exercise `chipcutter machines list` and `chipcutter machines inspect <id>` for built-ins.
            if m.is_builtin {
                let list_out = run_cli(&["machines", "list"]);
                if !list_out.success() || !list_out.stdout.contains(&m.id) {
                    return Err(StepError::Assertion(format!(
                        "`chipcutter machines list` did not list built-in machine '{}'",
                        m.id
                    )));
                }
                let insp_out = run_cli(&["machines", "inspect", &m.id]);
                if !insp_out.success() || !insp_out.stdout.contains(&m.name) {
                    return Err(StepError::Assertion(format!(
                        "`chipcutter machines inspect {}` did not report machine name '{}'",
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

        let mut args = vec!["validate", proj_arg.as_ref(), "--json"];
        if let Some(ref m_arg) = machine_arg_owned {
            args.push("--machine");
            args.push(m_arg.as_str());
        }

        let out = run_cli(&args);
        let parsed: ValidateReportCliJson = parse_cli_json(&out, "validate --json")?;
        if out.success() != parsed.passed {
            return Err(StepError::Assertion(format!(
                "`chipcutter validate --json` exit_code={} disagrees with passed={}",
                out.exit_code, parsed.passed
            )));
        }
        Ok(ProjectValidationReport {
            diagnostics: parsed.diagnostics,
        })
    }

    pub(super) fn open_project_file_impl(
        &mut self,
        path: &Path,
    ) -> Result<DriverProjectOpenOutcome, StepError> {
        let path_arg = path.to_string_lossy();
        let out = run_cli(&["project", "info", &path_arg, "--json"]);
        if out.success() {
            let _val: serde_json::Value = parse_cli_json(&out, "project info --json")?;
            let loaded = reload_project(path, "validated project")?;
            return Ok(DriverProjectOpenOutcome::Loaded(Box::new(loaded)));
        }
        let msg = cli_error_text(&out);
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
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_cli_sim_setup",
            req.project,
            req.model_bytes,
            req.extra_model_files,
        )?;
        let report_path = dir.join("sim_report.json");
        let setup_id = setup_id_at(req.project, req.setup_idx)?;
        let tol_mm = req.tolerance_mm.unwrap_or(req.verify_config.gouge_tol_mm);
        let stl_export_path = req.export_stock_stl.then(|| dir.join("exported_stock.stl"));

        let mut owned_args = vec![
            "simulate".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--setup".to_string(),
            setup_id.clone(),
        ];
        if let Some(engine) = req.engine {
            owned_args.push("--engine".to_string());
            owned_args.push(sim_engine_cli_arg(engine).to_string());
        }
        if let Some(resolution) = req.resolution {
            owned_args.push("--resolution".to_string());
            owned_args.push(sim_resolution_cli_arg(resolution).to_string());
        }
        if let Some(backend_choice) = req.backend_choice {
            let backend_arg = match backend_choice {
                chip_sim::SimComputeBackendChoice::Cpu => "cpu",
                chip_sim::SimComputeBackendChoice::Auto => "auto",
                chip_sim::SimComputeBackendChoice::Gpu => "gpu",
            };
            owned_args.push("--backend".to_string());
            owned_args.push(backend_arg.to_string());
        }
        if req.tolerance_mm.is_some() || (req.verify_config.gouge_tol_mm - 0.05).abs() > 1e-6 {
            owned_args.push("--tolerance".to_string());
            owned_args.push(tol_mm.to_string());
        }
        owned_args.push("--report".to_string());
        owned_args.push(report_path.to_string_lossy().into_owned());
        owned_args.push("--json".to_string());
        if let Some(ref stl_p) = stl_export_path {
            owned_args.push("--export-stock-stl".to_string());
            owned_args.push(stl_p.to_string_lossy().into_owned());
        }
        if req.initial_stock_from_part {
            owned_args.push("--initial-stock-from-part".to_string());
        }
        if req.smooth_preview {
            owned_args.push("--smooth-preview".to_string());
        }
        if req.surface_finish {
            owned_args.push("--surface-finish".to_string());
        }
        if (req.verify_config.gouge_tol_mm - 0.05).abs() > 1e-6 {
            owned_args.push("--gouge-tol".to_string());
            owned_args.push(req.verify_config.gouge_tol_mm.to_string());
        }
        if let Some(cl_ops) = req.cl_override {
            let setup = &req.project.setups[req.setup_idx];
            let mut ops_map = BTreeMap::new();
            let mut op_ids = Vec::with_capacity(cl_ops.len());
            for (op_id, tp) in cl_ops {
                let op_meta = setup.operations.iter().find(|o| &o.id == op_id);
                let op_name = op_meta.map_or_else(|| op_id.clone(), |o| o.name.clone());
                let op_kind =
                    op_meta.map_or_else(|| "Custom".to_string(), |o| o.kind.label().to_string());
                op_ids.push(op_id.clone());
                ops_map.insert(
                    op_id.clone(),
                    ClExportOperationCliJson {
                        setup_id: setup.id.clone(),
                        setup_name: setup.name.clone(),
                        op_id: op_id.clone(),
                        op_name,
                        op_kind,
                        toolpath: tp.clone(),
                    },
                );
            }
            let bundle = ClExportBundleCliJson {
                schema_version: 1,
                project_name: req.project.project_name.clone(),
                setups: vec![ClExportSetupCliJson {
                    setup_id: setup.id.clone(),
                    setup_name: setup.name.clone(),
                    operation_ids: op_ids,
                }],
                operations: ops_map,
            };
            let cl_json = serde_json::to_string_pretty(&bundle)
                .map_err(|e| StepError::Execution(format!("serialize cl_override bundle: {e}")))?;
            let cl_path =
                TempWorkspacePool::write_file(&dir, "cl_override.json", cl_json.as_bytes())?;
            owned_args.push("--cl-bundle".to_string());
            owned_args.push(cl_path.to_string_lossy().into_owned());
        }

        let arg_refs: Vec<&str> = owned_args.iter().map(String::as_str).collect();
        let out = run_cli(&arg_refs);

        let parsed: ProjectSimReportCliJson = parse_cli_json(&out, "simulate --json")?;
        if out.success() != parsed.passed {
            return Err(StepError::Assertion(format!(
                "`chipcutter simulate --json` exit_code={} disagrees with passed={}",
                out.exit_code, parsed.passed
            )));
        }
        let report_raw = fs::read_to_string(&report_path).map_err(|e| {
            StepError::Assertion(format!(
                "`chipcutter simulate --report` did not write readable JSON report file: {e}"
            ))
        })?;
        let report_file_parsed: ProjectSimReportCliJson = serde_json::from_str(&report_raw)
            .map_err(|e| {
                StepError::Assertion(format!(
                    "`chipcutter simulate --report` wrote invalid JSON: {e}"
                ))
            })?;
        if report_file_parsed.passed != parsed.passed {
            return Err(StepError::Assertion(
                "`chipcutter simulate --report` file disagrees with stdout `--json`".to_string(),
            ));
        }

        let setup_rep = parsed.setups.into_iter().next().ok_or_else(|| {
            StepError::Assertion(format!(
                "`chipcutter simulate --setup {setup_id} --json` returned 0 setup reports"
            ))
        })?;
        if let Some(err_rep) = &setup_rep.error_report {
            if err_rep.total_error_volume_mm3 < 0.0 || err_rep.rms_error_mm < 0.0 {
                return Err(StepError::Assertion(format!(
                    "`chipcutter simulate --json` emitted negative error metrics: {err_rep:?}"
                )));
            }
            if !req.project.setups[req.setup_idx].operations.is_empty()
                && req.cl_override.is_none()
                && err_rep.per_operation.is_empty()
            {
                return Err(StepError::Assertion(
                    "`chipcutter simulate --json` error_report missing `per_operation` entries"
                        .to_string(),
                ));
            }
        }
        self.record_cli_sim_report(
            &setup_rep,
            super::json_dto::CliCachedSimMeta {
                engine: setup_rep
                    .engine
                    .or(req.engine)
                    .unwrap_or(chip_sim::SimEngineKind::Heightmap),
                resolution: req.resolution.unwrap_or(chip_sim::SimResolution::Standard),
                backend: req
                    .backend_choice
                    .unwrap_or(chip_sim::SimComputeBackendChoice::Auto),
                initial_stock_from_part: req.initial_stock_from_part,
            },
        );
        let mut converted = convert_sim_report(setup_rep);
        if let Some(ref stl_p) = stl_export_path {
            let stl_bytes = fs::read(stl_p).map_err(|e| {
                StepError::Assertion(format!(
                    "`chipcutter simulate --export-stock-stl` did not write readable STL file: {e}"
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
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_cli_sim_all",
            req.project,
            req.model_bytes,
            req.extra_model_files,
        )?;
        let has_carryover = req
            .project
            .setups
            .iter()
            .any(|s| s.carryover_from_setup_id.is_some());

        let mut base_args = vec![
            "simulate".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--all-setups".to_string(),
        ];
        if let Some(engine) = req.engine {
            base_args.push("--engine".to_string());
            base_args.push(sim_engine_cli_arg(engine).to_string());
        } else if has_carryover {
            base_args.push("--engine".to_string());
            base_args.push("tri-dexel".to_string());
        }
        if let Some(resolution) = req.resolution {
            base_args.push("--resolution".to_string());
            base_args.push(sim_resolution_cli_arg(resolution).to_string());
        }
        if let Some(backend) = req.backend_choice {
            let backend_arg = match backend {
                chip_sim::SimComputeBackendChoice::Cpu => "cpu",
                chip_sim::SimComputeBackendChoice::Auto => "auto",
                chip_sim::SimComputeBackendChoice::Gpu => "gpu",
            };
            base_args.push("--backend".to_string());
            base_args.push(backend_arg.to_string());
        }
        if (req.verify_config.gouge_tol_mm - 0.05).abs() > 1e-6 {
            base_args.push("--gouge-tol".to_string());
            base_args.push(req.verify_config.gouge_tol_mm.to_string());
        }

        // 1. JSON mode with `--all-setups`
        let mut json_args = base_args.clone();
        json_args.push("--json".to_string());
        let json_refs: Vec<&str> = json_args.iter().map(String::as_str).collect();
        let parsed: ProjectSimReportCliJson =
            run_cli_json(&json_refs, "simulate --all-setups --json")?;
        if !parsed.passed {
            return Err(StepError::Assertion(
                "`simulate --all-setups --json` reported passed=false".to_string(),
            ));
        }
        if has_carryover && parsed.cumulative_error_report.is_none() {
            return Err(StepError::Assertion(
                "`simulate --all-setups --json` missing `cumulative_error_report`".to_string(),
            ));
        }

        // 2. Human-readable text mode with `--all-setups` when carryover is active
        if has_carryover {
            let txt_refs: Vec<&str> = base_args.iter().map(String::as_str).collect();
            let txt_out = run_cli(&txt_refs);
            if !txt_out.success()
                || !txt_out.stdout.contains("carried over from")
                || !txt_out.stdout.contains("Cumulative Multi-Setup Metrology")
                || !txt_out.stdout.contains("Error Volume:")
                || !txt_out.stdout.contains("RMS=")
            {
                return Err(StepError::Assertion(format!(
                    "`simulate --all-setups` text output missing expected carryover/metrology headers:\n{}",
                    txt_out.stdout
                )));
            }
        }

        let eff_engine = req.engine.unwrap_or(if has_carryover {
            chip_sim::SimEngineKind::TriDexel
        } else {
            chip_sim::SimEngineKind::Heightmap
        });
        let eff_res = req.resolution.unwrap_or(chip_sim::SimResolution::Standard);
        let eff_backend = req
            .backend_choice
            .unwrap_or(chip_sim::SimComputeBackendChoice::Auto);
        for rep in &parsed.setups {
            self.record_cli_sim_report(
                rep,
                super::json_dto::CliCachedSimMeta {
                    engine: rep.engine.unwrap_or(eff_engine),
                    resolution: eff_res,
                    backend: eff_backend,
                    initial_stock_from_part: false,
                },
            );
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
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_cli_build",
            req.project,
            req.model_bytes,
            req.extra_model_files,
        )?;
        let out_dir = dir.join("gcode_out");

        // Write custom post profile to a `.post.toml` file when not built-in (or modified clone).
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
        let proj_arg = proj_path.to_string_lossy();
        let out_arg = out_dir.to_string_lossy();

        let out = run_cli(&[
            "build",
            &proj_arg,
            "-o",
            &out_arg,
            "--setup",
            &setup_id,
            "--post",
            &post_arg,
            "--allow-warnings",
        ]);
        if !out.success() {
            return Ok(Err(cli_error_text(&out)));
        }

        let summary_text = fs::read_to_string(out_dir.join("build_summary.json")).map_err(|e| {
            StepError::Assertion(format!(
                "`chipcutter build` succeeded but did not write build_summary.json: {e}"
            ))
        })?;
        let summary: BuildSummaryCliJson = serde_json::from_str(&summary_text)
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

    pub(super) fn run_cli_build_on_disk_impl(
        &mut self,
        project_path: &Path,
        output_dir: &Path,
    ) -> Result<CliRunOutput, StepError> {
        let proj_arg = project_path.to_string_lossy();
        let out_arg = output_dir.to_string_lossy();
        Ok(run_cli(&["build", &proj_arg, "-o", &out_arg]))
    }

    pub(super) fn pack_and_unpack_bundle_impl(
        &mut self,
        _project: &ProjectDocument,
        src_dir: &Path,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<DriverBundleRoundtripOutcome, StepError> {
        let proj_path = src_dir.join("job.chip.toml");
        let proj_arg = proj_path.to_string_lossy();
        let archive_arg = archive_path.to_string_lossy();
        let extract_arg = extract_dir.to_string_lossy();

        run_cli_ok(
            &["bundle", "pack", &proj_arg, "-o", &archive_arg],
            "bundle pack",
        )?;

        // Validate directly against the packed `.chipz` archive.
        let val_chipz = run_cli(&["validate", &archive_arg]);
        if !val_chipz.success() {
            return Err(StepError::Assertion(format!(
                "`chipcutter validate <archive.chipz>` failed (exit {}):\nstdout:\n{}\nstderr:\n{}",
                val_chipz.exit_code, val_chipz.stdout, val_chipz.stderr
            )));
        }

        run_cli_ok(
            &["bundle", "unpack", &archive_arg, "-o", &extract_arg],
            "bundle unpack",
        )?;

        let unpacked_project = reload_project(
            &extract_dir.join("project.chip.toml"),
            "unpacked project.chip.toml",
        )?;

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
        let archive_arg = archive_path.to_string_lossy();
        let extract_arg = extract_dir.to_string_lossy();
        let out = run_cli(&["bundle", "unpack", &archive_arg, "-o", &extract_arg]);
        if out.success() {
            return Ok(Ok(()));
        }
        let msg = cli_error_text(&out);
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
        let tmp = crate::driver::backplot_shared::ScopedBackplotTempDir::new("cli")?;
        let nc_path = tmp.0.join(format!("{}.nc", req.label.replace(' ', "_")));
        fs::write(&nc_path, req.gcode_text)
            .map_err(|e| StepError::Execution(format!("write temp G-code: {e}")))?;

        let engine_arg = match req.engine {
            chip_sim::SimEngineKind::Heightmap => "heightmap",
            chip_sim::SimEngineKind::TriDexel => "tri-dexel",
        };
        let backend_arg = match req.backend_choice {
            chip_sim::SimComputeBackendChoice::Cpu => "cpu",
            chip_sim::SimComputeBackendChoice::Auto => "auto",
            chip_sim::SimComputeBackendChoice::Gpu => "gpu",
        };
        let res_arg = match req.resolution {
            chip_sim::SimResolution::Standard => "standard",
            chip_sim::SimResolution::Fine => "fine",
            chip_sim::SimResolution::Ultra => "ultra",
        };

        let mut argv: Vec<String> = vec![
            "chipcutter".to_string(),
            "verify-gcode".to_string(),
            nc_path.display().to_string(),
            "--engine".to_string(),
            engine_arg.to_string(),
            "--backend".to_string(),
            backend_arg.to_string(),
            "--resolution".to_string(),
            res_arg.to_string(),
            "--json".to_string(),
        ];
        for spec in req.cli_tool_specs {
            argv.push("--tool".to_string());
            argv.push(spec.clone());
        }
        if let Some(lib) = req.tool_library {
            let lib_path = tmp.0.join("backplot_tools.toml");
            let lib_toml = toml::to_string_pretty(lib)
                .map_err(|e| StepError::Execution(format!("serialize tool library: {e}")))?;
            fs::write(&lib_path, lib_toml)
                .map_err(|e| StepError::Execution(format!("write tool library: {e}")))?;
            argv.push("--tool-library".to_string());
            argv.push(lib_path.display().to_string());
        }
        match req.stock {
            chip_project::BackplotStockSpec::AutoFit { .. } => {}
            chip_project::BackplotStockSpec::BoxCentered { size_mm, z_top_mm } => {
                argv.push("--stock-box".to_string());
                argv.push(format!(
                    "{:.4},{:.4},{:.4},{:.4}",
                    size_mm.x, size_mm.y, size_mm.z, z_top_mm
                ));
            }
            chip_project::BackplotStockSpec::Box { min_wcs, max_wcs } => {
                let sz = max_wcs - min_wcs;
                argv.push("--stock-box".to_string());
                argv.push(format!(
                    "{:.4},{:.4},{:.4},{:.4}",
                    sz.x, sz.y, sz.z, max_wcs.z
                ));
            }
            chip_project::BackplotStockSpec::Cylinder {
                axis,
                diameter_mm,
                length_mm,
                ..
            } => {
                let ax = match axis {
                    chip_cam::StockAxis::X => "x",
                    chip_cam::StockAxis::Y => "y",
                    chip_cam::StockAxis::Z => "z",
                };
                argv.push("--stock-cyl".to_string());
                argv.push(format!("{diameter_mm:.4},{length_mm:.4},{ax}"));
            }
        }
        if let Some(mid) = req.machine_id {
            argv.push("--machine".to_string());
            argv.push(mid.to_string());
        }
        if let Some(bytes) = req.target_stl_bytes {
            let p = tmp.0.join("ref_target.stl");
            fs::write(&p, bytes)
                .map_err(|e| StepError::Execution(format!("write temp STL: {e}")))?;
            argv.push("--target".to_string());
            argv.push(p.display().to_string());
        }

        let out = chip_cli::run_from_args(argv);
        let json: serde_json::Value = serde_json::from_str(&out.stdout).map_err(|e| {
            StepError::Execution(format!(
                "verify-gcode --json returned non-JSON (exit={}): {e}\nstdout={}\nstderr={}",
                out.exit_code, out.stdout, out.stderr
            ))
        })?;
        crate::driver::backplot_shared::parse_cli_json_observation(req.label, &json, out.exit_code)
    }

    pub(super) fn attempt_open_invalid_gcode_file_impl(
        &mut self,
        path: &Path,
    ) -> Result<Option<String>, StepError> {
        let out = chip_cli::run_from_args(vec![
            "chipcutter".to_string(),
            "verify-gcode".to_string(),
            path.display().to_string(),
            "--json".to_string(),
        ]);
        if out.exit_code == 0 {
            Ok(None)
        } else {
            let msg = if !out.stderr.trim().is_empty() {
                out.stderr
            } else {
                out.stdout
            };
            Ok(Some(msg))
        }
    }
}
