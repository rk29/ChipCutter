//! Phase 54 (`p54-m5`) `CliDriver` implementations invoking real `chipcutter` CLI commands
//! (`inspect --json`, `measure --json`, `setup inspect --json`, `op inspect-toolpath --json`,
//! `sketch inspect --json`, `tools inspect --json`, `simulate --json`, `op edit --bottom`)
//! over scoped temporary disk workspaces.

use std::{collections::BTreeMap, path::PathBuf};

use chip_cad::CadDocument;
use chip_cam::{HeightReference, HeightSpec};
use chip_cli::CliRunOutput;
use chip_project::{CommandError, CommandOutcome, ProjectDocument, QueryError, ToolpathCache};

use super::{
    CliDriver, cli_error_text,
    json_dto::{
        ClBundleJson, ClBundleOpJson, ClBundleSetupJson, CliCachedSimMeta, CliCadInspectWrapper,
        CliErrJson, CliMeasureReportWrapper, CliSetupInspectWrapper, CliSketchInspectWrapper,
        CliStockProbeWrapper, CliToolInspectWrapper, ProjectSimReportCliJson,
        SetupSimReportCliJson, cli_setup_report_to_metrics, sim_engine_cli_arg,
        sim_resolution_cli_arg,
    },
    parse_cli_json, reload_project, run_cli,
};
use crate::{
    driver::{
        DriverKind, TempWorkspacePool, not_applicable,
        p54_types::{
            CadMeasureTargetSpec, CadMeasurementReport, CadModelInspectionReport,
            MultiSetupSimulationMetrics, P54QueryEnv, SetOperationBottomHeightRequest,
            SetupClearanceReport, SetupInspectionReport, SetupToolpathSummaryReport,
            SimulationMetricsReport, SketchInspectionReport, StockCaliperProbe, StockCaliperReport,
            ToolProfileReport, ToolpathInspectionReport, parse_query_error_code,
        },
    },
    registry::StepError,
};

fn parse_cli_query_error(out: &CliRunOutput) -> QueryError {
    if let Ok(err_json) = serde_json::from_str::<CliErrJson>(&out.stdout)
        && (!err_json.error_code.is_empty() || !err_json.error.is_empty())
    {
        return parse_query_error_code(&err_json.error_code, &err_json.error);
    }
    let detail = cli_error_text(out);
    parse_query_error_code(&detail, &detail)
}

fn write_cl_bundle_for_env(
    dir: &std::path::Path,
    project: &ProjectDocument,
    cache: &ToolpathCache,
    cad_revision: u64,
) -> Result<Option<PathBuf>, StepError> {
    let mut setups = Vec::new();
    let mut operations = BTreeMap::new();
    for (si, setup) in project.setups.iter().enumerate() {
        let mut op_ids = Vec::new();
        for (oi, op) in setup.operations.iter().enumerate() {
            if let Some((_, tp)) = cache.get_for_operation(project, si, oi, cad_revision) {
                op_ids.push(op.id.clone());
                operations.insert(
                    op.id.clone(),
                    ClBundleOpJson {
                        setup_id: setup.id.clone(),
                        setup_name: setup.name.clone(),
                        op_id: op.id.clone(),
                        op_name: op.name.clone(),
                        op_kind: op.kind.label().to_string(),
                        toolpath: (*tp).clone(),
                    },
                );
            }
        }
        setups.push(ClBundleSetupJson {
            setup_id: setup.id.clone(),
            setup_name: setup.name.clone(),
            operation_ids: op_ids,
        });
    }
    if operations.is_empty() {
        return Ok(None);
    }
    let bundle = ClBundleJson {
        schema_version: 1,
        project_name: project.project_name.clone(),
        setups,
        operations,
    };
    let text = serde_json::to_string(&bundle)
        .map_err(|e| StepError::Execution(format!("serialize CL bundle for CLI query: {e}")))?;
    let path = TempWorkspacePool::write_file(dir, "cached_cl.json", text.as_bytes())?;
    Ok(Some(path))
}

impl CliDriver {
    fn materialize_query_project(
        &mut self,
        prefix: &str,
        env: &P54QueryEnv<'_>,
    ) -> Result<(PathBuf, PathBuf), StepError> {
        let project = env
            .project
            .ok_or_else(|| StepError::MissingState("project".into()))?;
        let extra = (!env.model_files.is_empty()).then_some(env.model_files);
        self.write_project_and_models(prefix, project, env.primary_model_bytes, extra)
    }

    pub(super) fn query_cad_inspection_impl(
        &mut self,
        env: &P54QueryEnv<'_>,
        model_key: Option<&str>,
        include_topology: bool,
        expansion_seed_face: Option<u32>,
    ) -> Result<Result<CadModelInspectionReport, QueryError>, StepError> {
        let target_path: PathBuf = if let Some(key) = model_key {
            let dir = self.alloc_workspace("bdd_cli_p54_cad_key")?;
            if let Some(bytes) = env.model_files.get(key) {
                TempWorkspacePool::write_file(&dir, key, bytes)?
            } else if let Some(proj) = env.project
                && let Some(entry) = proj.models.iter().find(|m| m.id == key || m.path == key)
                && let Some(bytes) = env.model_files.get(&entry.path)
            {
                TempWorkspacePool::write_file(&dir, &entry.path, bytes)?
            } else {
                return Ok(Err(QueryError::ModelNotFound {
                    model_key: Some(key.to_string()),
                }));
            }
        } else if let Some(proj) = env.project
            && !proj.models.is_empty()
        {
            let (_dir, proj_path) = self.materialize_query_project("bdd_cli_p54_cad_proj", env)?;
            proj_path
        } else if let Some((fname, bytes)) = env.primary_model_bytes {
            let dir = self.alloc_workspace("bdd_cli_p54_cad")?;
            TempWorkspacePool::write_file(&dir, fname, bytes)?
        } else {
            return Ok(Err(QueryError::ModelNotFound { model_key: None }));
        };

        let mut args = vec![
            "inspect".to_string(),
            target_path.to_string_lossy().into_owned(),
        ];
        if include_topology {
            args.push("--topology".to_string());
        }
        if let Some(seed) = expansion_seed_face {
            args.push("--expand".to_string());
            args.push(format!("all:{seed}"));
        }
        args.push("--json".to_string());

        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = run_cli(&refs);
        if !out.success() {
            return Ok(Err(parse_cli_query_error(&out)));
        }
        let parsed: CliCadInspectWrapper = parse_cli_json(&out, "inspect --json")?;
        Ok(Ok(parsed.cad_report))
    }

    pub(super) fn query_cad_measure_impl(
        &mut self,
        env: &P54QueryEnv<'_>,
        setup_idx: Option<usize>,
        target_a: CadMeasureTargetSpec,
        target_b: Option<CadMeasureTargetSpec>,
    ) -> Result<Result<CadMeasurementReport, QueryError>, StepError> {
        let target_path = if env.project.is_some() {
            let (_dir, proj_path) = self.materialize_query_project("bdd_cli_p54_meas", env)?;
            proj_path
        } else if let Some((fname, bytes)) = env.primary_model_bytes {
            let dir = self.alloc_workspace("bdd_cli_p54_meas_cad")?;
            TempWorkspacePool::write_file(&dir, fname, bytes)?
        } else {
            return Ok(Err(QueryError::ModelNotFound { model_key: None }));
        };

        let mut args = vec![
            "measure".to_string(),
            target_path.to_string_lossy().into_owned(),
        ];
        if let Some(si) = setup_idx {
            args.push("--setup".to_string());
            args.push(si.to_string());
        }

        match (&target_a, &target_b) {
            (CadMeasureTargetSpec::CylindricalFace { face_id: a }, None) => {
                args.push("--bore".to_string());
                args.push(a.to_string());
            }
            (
                CadMeasureTargetSpec::CylindricalFace { face_id: a },
                Some(CadMeasureTargetSpec::CylindricalFace { face_id: b }),
            ) => {
                args.push("--bores".to_string());
                args.push(format!("{a},{b}"));
            }
            (
                CadMeasureTargetSpec::Face { face_id: a }
                | CadMeasureTargetSpec::PlanarFace { face_id: a },
                None,
            ) => {
                args.push("--face".to_string());
                args.push(a.to_string());
            }
            (
                CadMeasureTargetSpec::Face { face_id: a }
                | CadMeasureTargetSpec::PlanarFace { face_id: a },
                Some(
                    CadMeasureTargetSpec::Face { face_id: b }
                    | CadMeasureTargetSpec::PlanarFace { face_id: b },
                ),
            ) => {
                args.push("--faces".to_string());
                args.push(format!("{a},{b}"));
            }
            (CadMeasureTargetSpec::Edge { edge_id: a }, None) => {
                args.push("--edge".to_string());
                args.push(a.to_string());
            }
            (
                CadMeasureTargetSpec::Edge { edge_id: a },
                Some(CadMeasureTargetSpec::Edge { edge_id: b }),
            ) => {
                args.push("--edges".to_string());
                args.push(format!("{a},{b}"));
            }
            (CadMeasureTargetSpec::Vertex { vertex_idx: a }, None) => {
                args.push("--vertex".to_string());
                args.push(a.to_string());
            }
            (
                CadMeasureTargetSpec::Vertex { vertex_idx: a },
                Some(CadMeasureTargetSpec::Vertex { vertex_idx: b }),
            ) => {
                args.push("--vertices".to_string());
                args.push(format!("{a},{b}"));
            }
            (
                CadMeasureTargetSpec::SketchEntity {
                    sketch_id,
                    entity_idx: a,
                },
                Some(CadMeasureTargetSpec::SketchEntity { entity_idx: b, .. }),
            ) => {
                args.push("--sketch-pair".to_string());
                args.push(format!("{sketch_id}:{a},{b}"));
            }
            (CadMeasureTargetSpec::MeshPoint { point_world, .. }, None) => {
                args.push("--mesh-point".to_string());
                args.push(format!(
                    "{},{},{}",
                    point_world[0], point_world[1], point_world[2]
                ));
            }
            _ => {
                return Ok(Err(QueryError::IncompatibleMeasurePair {
                    reason: format!(
                        "CLI measure does not support pair ({target_a:?}, {target_b:?})"
                    ),
                }));
            }
        }
        args.push("--json".to_string());

        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = run_cli(&refs);
        if !out.success() {
            return Ok(Err(parse_cli_query_error(&out)));
        }
        let parsed: CliMeasureReportWrapper = parse_cli_json(&out, "measure --json")?;
        Ok(Ok(parsed.report))
    }

    pub(super) fn query_setup_inspection_impl(
        &mut self,
        env: &P54QueryEnv<'_>,
        setup_idx: usize,
    ) -> Result<Result<SetupInspectionReport, QueryError>, StepError> {
        let (_dir, proj_path) = self.materialize_query_project("bdd_cli_p54_setup", env)?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let idx_str = setup_idx.to_string();
        let out = run_cli(&["setup", "inspect", &proj_arg, "--setup", &idx_str, "--json"]);
        if !out.success() {
            return Ok(Err(parse_cli_query_error(&out)));
        }
        let parsed: CliSetupInspectWrapper = parse_cli_json(&out, "setup inspect --json")?;
        match parsed.inspection {
            Some(rep) => Ok(Ok(rep)),
            None => Ok(Err(QueryError::SetupResolutionFailed {
                setup_id: idx_str,
                reason: "CLI setup inspect omitted canonical inspection payload".into(),
            })),
        }
    }

    pub(super) fn query_toolpath_summary_impl(
        &mut self,
        env: &P54QueryEnv<'_>,
        setup_idx: usize,
        op_idx: Option<usize>,
    ) -> Result<Result<SetupToolpathSummaryReport, QueryError>, StepError> {
        let project = env
            .project
            .ok_or_else(|| StepError::MissingState("project".into()))?;
        let Some(setup) = project.setups.get(setup_idx) else {
            return Ok(Err(QueryError::SetupOutOfRange {
                setup_idx,
                setup_count: project.setups.len(),
            }));
        };
        let (dir, proj_path) = self.materialize_query_project("bdd_cli_p54_tpsum", env)?;
        let cl_bundle =
            write_cl_bundle_for_env(&dir, project, env.toolpath_cache, env.cad_revision)?;

        let target_op_indices: Vec<usize> = match op_idx {
            Some(oi) => {
                if oi >= setup.operations.len() {
                    return Ok(Err(QueryError::OperationOutOfRange {
                        setup_idx,
                        op_idx: oi,
                        op_count: setup.operations.len(),
                    }));
                }
                vec![oi]
            }
            None => setup
                .operations
                .iter()
                .enumerate()
                .filter_map(|(oi, o)| (!o.suppressed).then_some(oi))
                .collect(),
        };

        let mut operations = Vec::new();
        let mut total_cut = 0.0;
        let mut total_rapid = 0.0;
        let mut total_time = 0.0;

        for oi in target_op_indices {
            match self.run_op_inspect_cli(&proj_path, setup_idx, oi, false, cl_bundle.as_deref())? {
                Ok(rep) => {
                    total_cut += rep.summary.cutting_distance_mm;
                    total_rapid += rep.summary.rapid_distance_mm;
                    total_time += rep.summary.total_est_time_sec;
                    operations.push(rep.summary);
                }
                Err(err) => {
                    if op_idx.is_some() {
                        return Ok(Err(err));
                    }
                }
            }
        }

        Ok(Ok(SetupToolpathSummaryReport {
            setup_idx,
            setup_id: setup.id.clone(),
            setup_name: setup.name.clone(),
            operations,
            total_cutting_distance_mm: total_cut,
            total_rapid_distance_mm: total_rapid,
            total_est_time_sec: total_time,
        }))
    }

    fn run_op_inspect_cli(
        &self,
        proj_path: &std::path::Path,
        setup_idx: usize,
        op_idx: usize,
        include_clearances: bool,
        cl_bundle: Option<&std::path::Path>,
    ) -> Result<Result<ToolpathInspectionReport, QueryError>, StepError> {
        let mut args = vec![
            "op".to_string(),
            "inspect-toolpath".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--setup".to_string(),
            setup_idx.to_string(),
            "--op".to_string(),
            op_idx.to_string(),
        ];
        if include_clearances {
            args.push("--clearances".to_string());
        }
        if let Some(cl_p) = cl_bundle {
            args.push("--cl-bundle".to_string());
            args.push(cl_p.to_string_lossy().into_owned());
        } else {
            args.push("--require-generated".to_string());
        }
        args.push("--json".to_string());

        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = run_cli(&refs);
        if !out.success() {
            return Ok(Err(parse_cli_query_error(&out)));
        }
        let parsed: ToolpathInspectionReport = parse_cli_json(&out, "op inspect-toolpath --json")?;
        Ok(Ok(parsed))
    }

    pub(super) fn query_toolpath_inspection_impl(
        &mut self,
        env: &P54QueryEnv<'_>,
        setup_idx: usize,
        op_idx: usize,
        include_clearances: bool,
    ) -> Result<Result<ToolpathInspectionReport, QueryError>, StepError> {
        let project = env
            .project
            .ok_or_else(|| StepError::MissingState("project".into()))?;
        let (dir, proj_path) = self.materialize_query_project("bdd_cli_p54_tpinsp", env)?;
        let cl_bundle =
            write_cl_bundle_for_env(&dir, project, env.toolpath_cache, env.cad_revision)?;
        self.run_op_inspect_cli(
            &proj_path,
            setup_idx,
            op_idx,
            include_clearances,
            cl_bundle.as_deref(),
        )
    }

    pub(super) fn query_simulation_metrics_impl(
        &mut self,
        env: &P54QueryEnv<'_>,
        setup_idx: Option<usize>,
        include_multi_setup: bool,
        include_surface_finish: bool,
    ) -> Result<Result<SimulationMetricsReport, QueryError>, StepError> {
        let project = env
            .project
            .ok_or_else(|| StepError::MissingState("project".into()))?;

        // Check out-of-range setup index via real CLI measure/setup error path
        let target_idx = match setup_idx {
            Some(idx) if idx >= project.setups.len() => {
                let (_dir, proj_path) =
                    self.materialize_query_project("bdd_cli_p54_sim_oob", env)?;
                let proj_arg = proj_path.to_string_lossy().into_owned();
                let idx_str = idx.to_string();
                let out = run_cli(&[
                    "measure",
                    &proj_arg,
                    "--setup",
                    &idx_str,
                    "--simulated-stock",
                    "--stock-point",
                    "0,0,0",
                    "--require-existing-sim",
                    "--json",
                ]);
                return Ok(Err(parse_cli_query_error(&out)));
            }
            Some(idx) => idx,
            None => project
                .setups
                .iter()
                .rposition(|s| self.cached_sim_metrics.contains_key(&s.id))
                .unwrap_or(0),
        };

        let Some(setup) = project.setups.get(target_idx) else {
            return Ok(Err(QueryError::SetupOutOfRange {
                setup_idx: target_idx,
                setup_count: project.setups.len(),
            }));
        };

        if !env.has_simulated_setup && !self.cached_sim_metrics.contains_key(&setup.id) {
            let (_dir, proj_path) = self.materialize_query_project("bdd_cli_p54_sim_unsim", env)?;
            let proj_arg = proj_path.to_string_lossy().into_owned();
            let idx_str = target_idx.to_string();
            let out = run_cli(&[
                "measure",
                &proj_arg,
                "--setup",
                &idx_str,
                "--simulated-stock",
                "--stock-point",
                "0,0,0",
                "--require-existing-sim",
                "--json",
            ]);
            return Ok(Err(parse_cli_query_error(&out)));
        }

        if let Some(cached) = self.cached_sim_metrics.get(&setup.id).cloned()
            && (!include_surface_finish || cached.surface_finish_report.is_some())
        {
            let mut rep = cached;
            if include_multi_setup && rep.multi_setup.is_none() {
                rep.multi_setup = self.build_cached_multi_setup_metrics(project);
            }
            return Ok(Ok(rep));
        }

        // Run real `chipcutter simulate --json` when cache wasn't populated (e.g. prefix restore)
        let (_dir, proj_path) = self.materialize_query_project("bdd_cli_p54_sim_q", env)?;
        let mut args = vec![
            "simulate".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--backend".to_string(),
            "cpu".to_string(),
            "--json".to_string(),
        ];
        if !include_multi_setup {
            args.push("--setup".to_string());
            args.push(setup.id.clone());
        }
        if include_surface_finish {
            args.push("--surface-finish".to_string());
        }
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = run_cli(&refs);
        let parsed: ProjectSimReportCliJson = parse_cli_json(&out, "simulate --json")?;
        for item in &parsed.setups {
            let m = cli_setup_report_to_metrics(item);
            self.cached_sim_metrics.insert(m.setup_id.clone(), m);
        }
        if let Some(mut rep) = self.cached_sim_metrics.get(&setup.id).cloned() {
            if include_multi_setup {
                rep.multi_setup = self.build_cached_multi_setup_metrics(project);
            }
            Ok(Ok(rep))
        } else {
            Ok(Err(QueryError::SimulationNotAvailable {
                setup_id: setup.id.clone(),
            }))
        }
    }

    fn build_cached_multi_setup_metrics(
        &self,
        project: &ProjectDocument,
    ) -> Option<MultiSetupSimulationMetrics> {
        let ordered: Vec<&SimulationMetricsReport> = project
            .setups
            .iter()
            .filter_map(|s| self.cached_sim_metrics.get(&s.id))
            .collect();
        let first = ordered.first()?;
        let last = ordered.last()?;
        let mut total_time_sec = 0.0;
        let mut total_cutting_time_sec = 0.0;
        let mut total_rapid_time_sec = 0.0;
        let mut total_tool_change_time_sec = 0.0;
        let mut cumulative_removed_volume_mm3 = 0.0;
        let mut total_critical_errors = 0;
        let mut total_warnings = 0;
        let mut all_passed = true;
        for r in &ordered {
            total_time_sec += r.total_time_sec;
            total_cutting_time_sec += r.cutting_time_sec;
            total_rapid_time_sec += r.rapid_time_sec;
            total_tool_change_time_sec += r.tool_change_time_sec;
            cumulative_removed_volume_mm3 += r.removed_volume_mm3.max(0.0);
            total_critical_errors += r.critical_error_count;
            total_warnings += r.warning_count;
            all_passed &= r.passed;
        }
        Some(MultiSetupSimulationMetrics {
            setup_count: ordered.len(),
            setup_ids: ordered.iter().map(|r| r.setup_id.clone()).collect(),
            all_passed,
            total_time_sec,
            total_cutting_time_sec,
            total_rapid_time_sec,
            total_tool_change_time_sec,
            initial_stock_volume_mm3: first.initial_stock_volume_mm3,
            final_remaining_volume_mm3: last.remaining_stock_volume_mm3,
            cumulative_removed_volume_mm3,
            total_critical_errors,
            total_warnings,
            final_max_gouge_mm: last.error_report.as_ref().map(|e| e.max_gouge_mm),
            final_rms_error_mm: last.error_report.as_ref().map(|e| e.rms_error_mm),
            final_in_tolerance_surface_pct: last
                .error_report
                .as_ref()
                .map(|e| e.in_tolerance_surface_pct),
            final_error_report: last.error_report.clone(),
        })
    }

    pub(super) fn probe_simulated_stock_impl(
        &mut self,
        env: &P54QueryEnv<'_>,
        setup_idx: usize,
        probe: StockCaliperProbe,
    ) -> Result<Result<StockCaliperReport, QueryError>, StepError> {
        let project = env
            .project
            .ok_or_else(|| StepError::MissingState("project".into()))?;
        let (_dir, proj_path) = self.materialize_query_project("bdd_cli_p54_probe", env)?;
        let mut args = vec![
            "measure".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--setup".to_string(),
            setup_idx.to_string(),
            "--simulated-stock".to_string(),
        ];

        if let Some(setup) = project.setups.get(setup_idx)
            && let Some(&meta) = self.cached_sim_meta.get(&setup.id)
        {
            args.push("--engine".to_string());
            args.push(sim_engine_cli_arg(meta.engine).to_string());
            args.push("--resolution".to_string());
            args.push(sim_resolution_cli_arg(meta.resolution).to_string());
            args.push("--backend".to_string());
            let backend_arg = match meta.backend {
                chip_sim::SimComputeBackendChoice::Cpu => "cpu",
                chip_sim::SimComputeBackendChoice::Gpu => "gpu",
                chip_sim::SimComputeBackendChoice::Auto => "auto",
            };
            args.push(backend_arg.to_string());
            if meta.initial_stock_from_part {
                args.push("--initial-stock-from-part".to_string());
            }
        }

        if !env.has_simulated_setup {
            args.push("--require-existing-sim".to_string());
        }

        match &probe {
            StockCaliperProbe::Point { point_wcs } => {
                args.push("--stock-point".to_string());
                args.push(format!(
                    "{},{},{}",
                    point_wcs[0], point_wcs[1], point_wcs[2]
                ));
            }
            StockCaliperProbe::Ray {
                origin_wcs,
                dir_wcs,
            } => {
                args.push("--stock-ray".to_string());
                args.push(format!(
                    "{},{},{},{},{},{}",
                    origin_wcs[0], origin_wcs[1], origin_wcs[2], dir_wcs[0], dir_wcs[1], dir_wcs[2]
                ));
            }
            StockCaliperProbe::VerifyTabs => {
                args.push("--verify-tabs".to_string());
            }
            StockCaliperProbe::GrooveSection {
                start_xy_wcs,
                end_xy_wcs,
                z_ref_wcs,
            } => {
                args.push("--groove-section".to_string());
                args.push(format!(
                    "{},{},{},{},{}",
                    start_xy_wcs[0], start_xy_wcs[1], end_xy_wcs[0], end_xy_wcs[1], z_ref_wcs
                ));
            }
            StockCaliperProbe::RotaryUZones {
                zones,
                tolerance_mm,
            } => {
                for z in zones {
                    args.push("--rotary-u-zone".to_string());
                    args.push(format!("{},{}", z.u_min_mm, z.u_max_mm));
                }
                args.push("--tolerance".to_string());
                args.push(tolerance_mm.to_string());
            }
        }
        args.push("--json".to_string());

        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = run_cli(&refs);
        if !out.success() {
            return Ok(Err(parse_cli_query_error(&out)));
        }
        let parsed: CliStockProbeWrapper =
            parse_cli_json(&out, "measure --simulated-stock --json")?;
        Ok(Ok(parsed.probe))
    }

    pub(super) fn query_setup_clearances_impl(
        &mut self,
        env: &P54QueryEnv<'_>,
        setup_idx: usize,
    ) -> Result<Result<SetupClearanceReport, QueryError>, StepError> {
        let (_dir, proj_path) = self.materialize_query_project("bdd_cli_p54_clr", env)?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let idx_str = setup_idx.to_string();
        let out = run_cli(&[
            "measure",
            &proj_arg,
            "--setup",
            &idx_str,
            "--setup-clearances",
            "--json",
        ]);
        if !out.success() {
            return Ok(Err(parse_cli_query_error(&out)));
        }
        let parsed: SetupClearanceReport =
            parse_cli_json(&out, "measure --setup-clearances --json")?;
        Ok(Ok(parsed))
    }

    pub(super) fn query_sketch_inspection_impl(
        &mut self,
        env: &P54QueryEnv<'_>,
        sketch_id: &str,
        measure_pair: Option<(usize, usize)>,
        setup_idx: Option<usize>,
    ) -> Result<Result<SketchInspectionReport, QueryError>, StepError> {
        let (_dir, proj_path) = self.materialize_query_project("bdd_cli_p54_sketch", env)?;
        let mut args = vec![
            "sketch".to_string(),
            "inspect".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--sketch".to_string(),
            sketch_id.to_string(),
        ];
        if let Some(si) = setup_idx {
            args.push("--setup".to_string());
            args.push(si.to_string());
        }
        if let Some((a, b)) = measure_pair {
            args.push("--measure-pair".to_string());
            args.push(format!("{a},{b}"));
        }
        args.push("--json".to_string());
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = run_cli(&refs);
        if !out.success() {
            return Ok(Err(parse_cli_query_error(&out)));
        }
        let parsed: CliSketchInspectWrapper = parse_cli_json(&out, "sketch inspect --json")?;
        Ok(Ok(parsed.inspection))
    }

    pub(super) fn query_tool_profile_impl(
        &mut self,
        env: &P54QueryEnv<'_>,
        tool_id: &str,
        probe_dz_mm: &[f64],
    ) -> Result<Result<ToolProfileReport, QueryError>, StepError> {
        let mut args = vec!["tools".to_string(), "inspect".to_string()];
        if env.project.is_some() {
            let (_dir, proj_path) = self.materialize_query_project("bdd_cli_p54_tool", env)?;
            args.push(proj_path.to_string_lossy().into_owned());
            args.push("--tool".to_string());
            args.push(tool_id.to_string());
        } else {
            args.push(tool_id.to_string());
        }
        for &dz in probe_dz_mm {
            args.push("--at-z".to_string());
            args.push(dz.to_string());
        }
        args.push("--json".to_string());
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = run_cli(&refs);
        if !out.success() {
            return Ok(Err(parse_cli_query_error(&out)));
        }
        let parsed: CliToolInspectWrapper = parse_cli_json(&out, "tools inspect --json")?;
        Ok(Ok(parsed.profile))
    }

    pub(super) fn apply_measured_operation_bottom_height_impl(
        &mut self,
        project: &mut ProjectDocument,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &ToolpathCache,
        req: SetOperationBottomHeightRequest,
    ) -> Result<Result<CommandOutcome, CommandError>, StepError> {
        if !req.z_wcs.is_finite() {
            return Ok(Err(CommandError::NonFiniteCoordinate { field: "z_wcs" }));
        }
        let Some(setup) = project.setups.get(req.setup_idx) else {
            return Ok(Err(CommandError::SetupOutOfRange {
                setup_idx: req.setup_idx,
                setup_count: project.setups.len(),
            }));
        };
        let Some(op) = setup.operations.get(req.op_idx) else {
            return Ok(Err(CommandError::OperationOutOfRange {
                setup_idx: req.setup_idx,
                op_idx: req.op_idx,
                op_count: setup.operations.len(),
            }));
        };
        let old_bottom_height = op.heights.bottom.clone();
        let setup_id = setup.id.clone();
        let op_id = op.id.clone();

        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p54_botz", project, None, None)?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let bottom_spec = format!("wcs:{}", req.z_wcs);
        let out = run_cli(&[
            "op",
            "edit",
            &proj_arg,
            "--setup",
            &setup_id,
            "--op",
            &op_id,
            "--bottom",
            &bottom_spec,
        ]);
        if !out.success() {
            return Err(StepError::Execution(format!(
                "CLI `op edit --bottom` failed: {}",
                cli_error_text(&out)
            )));
        }
        let reloaded = reload_project(&proj_path, "op edit --bottom")?;
        let new_bottom_height = HeightSpec::new(HeightReference::WcsOrigin, req.z_wcs);
        let changed = old_bottom_height != new_bottom_height;
        *project = reloaded;
        Ok(Ok(CommandOutcome::OperationBottomHeightUpdated {
            setup_idx: req.setup_idx,
            op_idx: req.op_idx,
            op_id,
            old_bottom_height,
            new_bottom_height,
            changed,
            invalidated_op_ids: Vec::new(),
        }))
    }

    pub(super) fn undo_measured_operation_bottom_height_impl(
        &mut self,
        _project: &mut ProjectDocument,
    ) -> Result<Option<String>, StepError> {
        Err(not_applicable(
            DriverKind::Cli,
            "standalone CLI invocations are stateless and do not maintain an interactive Undo stack",
        ))
    }

    /// Records the latest simulation metrics & engine/resolution metadata parsed from
    /// `chipcutter simulate --json` so subsequent CLI metrology/caliper queries stay faithful.
    pub(super) fn record_cli_sim_report(
        &mut self,
        report: &SetupSimReportCliJson,
        meta: CliCachedSimMeta,
    ) {
        let metrics = cli_setup_report_to_metrics(report);
        self.cached_sim_meta.insert(metrics.setup_id.clone(), meta);
        self.cached_sim_metrics
            .insert(metrics.setup_id.clone(), metrics);
    }
}
