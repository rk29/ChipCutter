//! Operation listing/inspection, physics advisor check, validation, parallel generation,
//! simulation, verified G-code build, `.chipz` bundle pack/unpack, and MCP resource readers.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use chip_demos::SAMPLE_CATALOG;
use chip_machines::load_available_machines_in;
use chip_post::{
    PostProfileSource, load_available_post_profiles_in, validate_safe_output_filename,
};
use chip_project::{
    AllSetupsSimRequest, BatchGenerationReport, GenerationScope, PostProfileRef, ProjectDocument,
    ProjectQuery, ProjectSession, QueryContext, QueryOutcome, SetupPostRequest, SetupSimRequest,
    ToolpathCache, analyze_project_machinability, compute_operation_input_hash,
    export_chipz_bundle, post_process_project_setup,
    reports::{
        BuildFileSummaryJson, BuildSummaryJson, ClExportBundle, ClExportOperation, ClExportSetup,
        GenerateErrorJson, GenerateOpSummaryJson, GenerateReportJson, ProjectSimReportJson,
        SetupSimReportJson, build_gcode_file_stem,
    },
    resolve_setup_kinematics, resolve_setup_post_profile_in, setup_requires_volumetric_sim,
    simulate_all_setups_with_parts, simulate_project_setup_with_parts, unpack_chipz_bundle,
    validate_project_with_machine_and_parts,
};
use chip_sim::{
    SetupSimulationResult, SimComputeBackendChoice, SimEngineKind, SimResolution,
    SimTimingBreakdown, SimVerificationConfig, SmoothPreviewReport, StockCaliperProbe,
    StockCaliperReport, evaluate_smooth_preview,
};
use chip_tools::builtin_workpiece_materials;
use serde_json::{Value, json};

use crate::{
    catalog::resources::{
        URI_MACHINES, URI_MATERIALS, URI_POSTS, URI_PROJECT_MANIFEST, URI_PROJECT_SUMMARY,
        URI_SAMPLES, URI_TOOLS_GLOBAL,
    },
    protocol::{McpError, ResourceContent},
};

use super::{
    LoadedCadAssets, McpSessionContext, arg_bool, arg_f64, arg_str, find_op_indices,
    find_setup_index, load_global_catalog_for_session, project_summary_json, req_str,
    resolve_machine_for_session,
};

pub(crate) fn tool_op_list(project: &ProjectDocument, args: &Value) -> Result<Value, String> {
    let setup_indices: Vec<usize> = if let Some(sf) = arg_str(args, "setup") {
        vec![find_setup_index(project, Some(sf))?]
    } else {
        (0..project.setups.len()).collect()
    };
    let mut ops = Vec::new();
    for si in setup_indices {
        let s = &project.setups[si];
        for (oi, o) in s.operations.iter().enumerate() {
            ops.push(json!({
                "setup_id": s.id,
                "setup_name": s.name,
                "index": oi,
                "id": o.id,
                "name": o.name,
                "kind": o.kind,
                "tool_id": o.tool_id.as_ref().map(|t| t.0.as_str()),
                "preset_id": o.preset_id,
                "suppressed": o.suppressed,
                "selection_count": o.selections.len(),
                "status": format!("{:?}", o.runtime_status),
            }));
        }
    }
    Ok(json!({ "count": ops.len(), "operations": ops }))
}

pub(crate) fn tool_op_inspect(project: &ProjectDocument, args: &Value) -> Result<Value, String> {
    let (si, oi) = find_op_indices(project, req_str(args, "op")?, arg_str(args, "setup"))?;
    let op = &project.setups[si].operations[oi];
    Ok(json!({
        "setup_id": project.setups[si].id,
        "index": oi,
        "operation": op,
    }))
}

pub(crate) fn tool_advisor_check(
    project: &ProjectDocument,
    assets: &LoadedCadAssets,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let machine = resolve_machine_for_session(project, ctx, arg_str(args, "machine"))?;
    let setup_filter = arg_str(args, "setup").or_else(|| arg_str(args, "setup_id"));
    let op_filter = arg_str(args, "op").or_else(|| arg_str(args, "op_id"));
    let full_report = analyze_project_machinability(project, &machine, Some(assets.primary_cad()));
    let report = full_report.filter_checked(setup_filter, op_filter)?;
    let strict = arg_bool(args, "strict").unwrap_or(false);
    let passed = !strict || report.critical_count == 0;
    Ok(json!({
        "passed": passed,
        "machine_id": machine.id,
        "critical_count": report.critical_count,
        "warning_count": report.warning_count,
        "info_count": report.info_count,
        "report": report,
    }))
}

pub(crate) fn tool_validate(
    session: &mut ProjectSession,
    assets: &LoadedCadAssets,
    cache: &mut ToolpathCache,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let explicit_machine_id = arg_str(args, "machine");
    let explicit_machine_file = arg_str(args, "machine_file");
    if explicit_machine_id.is_some() && explicit_machine_file.is_some() {
        return Err(
            "ambiguous machine reference: provide either `machine` or `machine_file`, not both"
                .to_string(),
        );
    }
    let explicit_machine_arg = explicit_machine_file.or(explicit_machine_id);
    let machine = resolve_machine_for_session(session.doc(), ctx, explicit_machine_arg)?;
    let report = validate_project_with_machine_and_parts(
        session.doc(),
        ctx.project_dir.as_deref(),
        Some(&assets.part_cads),
        explicit_machine_arg.map(|_| &machine),
    );
    let mut passed = report.is_valid();

    let gen_summary = if arg_bool(args, "generate").unwrap_or(false) {
        let gen_rep = session.generate_blocking_with_parts(
            &assets.part_cads,
            ctx.project_dir.as_deref(),
            cache,
            assets.cad_revision,
        );
        if !gen_rep.is_ok() {
            passed = false;
        }
        Some(json!({
            "generated_count": gen_rep.generated.len(),
            "error_count": gen_rep.errors.len(),
            "errors": gen_rep.errors,
        }))
    } else {
        None
    };

    let strict_physics = arg_bool(args, "strict_physics").unwrap_or(false);
    let physics = if strict_physics || arg_bool(args, "physics").unwrap_or(false) {
        let phys =
            analyze_project_machinability(session.doc(), &machine, Some(assets.primary_cad()));
        if strict_physics && phys.critical_count > 0 {
            passed = false;
        }
        Some(phys)
    } else {
        None
    };

    let drift_catalog = load_global_catalog_for_session(ctx, Some(machine.id.as_str()));
    let drift_report = chip_project::detect_machine_library_drift(
        session.doc(),
        &drift_catalog.library,
        Some(&machine),
    );
    let machine_library_drift = (!drift_report.is_empty()).then_some(drift_report);

    Ok(json!({
        "project_name": session.doc().project_name,
        "machine_id": machine.id,
        "passed": passed,
        "error_count": report.error_count(),
        "warning_count": report.warning_count(),
        "diagnostics": report.diagnostics,
        "generation": gen_summary,
        "physics": physics,
        "machine_library_drift": machine_library_drift,
    }))
}

/// Runs blocking parallel toolpath generation against `session` (Phase 1 of MCP `generate`),
/// honoring read-only `GenerationScope` filtering when `setup`/`setup_id` or `op`/`op_id` is
/// supplied so unrelated operations' `suppressed` flags and statuses stay untouched.
pub(crate) fn exec_generate_mutation(
    session: &mut ProjectSession,
    assets: &LoadedCadAssets,
    cache: &mut ToolpathCache,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<BatchGenerationReport, String> {
    let setup_filter = arg_str(args, "setup").or_else(|| arg_str(args, "setup_id"));
    let op_filter = arg_str(args, "op").or_else(|| arg_str(args, "op_id"));
    let scope = GenerationScope::from_filters(session.doc(), setup_filter, op_filter)
        .map_err(|e| e.to_string())?;
    if scope.is_all() {
        Ok(session.generate_blocking_with_parts(
            &assets.part_cads,
            ctx.project_dir.as_deref(),
            cache,
            assets.cad_revision,
        ))
    } else {
        Ok(session.generate_blocking_with_parts_filtered(
            &assets.part_cads,
            ctx.project_dir.as_deref(),
            cache,
            assets.cad_revision,
            &scope,
        ))
    }
}

/// Projects `generate` MCP JSON output via [`ProjectQuery::InspectToolpathSummary`] using the
/// canonical [`GenerateReportJson`] and [`ClExportBundle`] DTOs shared with CLI and GUI.
pub(crate) fn build_generate_response(
    session: &ProjectSession,
    assets: &LoadedCadAssets,
    cache: &ToolpathCache,
    args: &Value,
    rep: BatchGenerationReport,
) -> Result<Value, String> {
    let project = session.doc();
    let qctx = QueryContext::empty()
        .with_primary_cad(assets.primary_cad())
        .with_cad_docs(&assets.part_cads)
        .with_toolpath_cache(cache, assets.cad_revision);

    let mut ops_out: Vec<GenerateOpSummaryJson> = Vec::new();
    let mut errors_out: Vec<GenerateErrorJson> = Vec::new();
    let mut setup_summaries = Vec::new();
    let mut cl_bundle = ClExportBundle::new(project.project_name.clone());
    let mut total_est_sec = 0.0_f64;
    let mut warning_count = 0usize;

    let setup_filter = arg_str(args, "setup").or_else(|| arg_str(args, "setup_id"));
    let op_filter = arg_str(args, "op").or_else(|| arg_str(args, "op_id"));
    let want_cl = arg_str(args, "emit_cl_path").is_some();

    for (si, s) in project.setups.iter().enumerate() {
        if let Some(sf) = setup_filter
            && !s.id.eq_ignore_ascii_case(sf)
            && !s.name.eq_ignore_ascii_case(sf)
            && sf.parse::<usize>().ok() != Some(si)
        {
            continue;
        }
        let QueryOutcome::ToolpathSummary(summary) = session
            .query(
                ProjectQuery::InspectToolpathSummary {
                    setup_idx: si,
                    op_idx: None,
                },
                &qctx,
            )
            .map_err(|e| super::inspect_measure::format_query_error(&e))?
        else {
            return Err("unexpected query outcome for InspectToolpathSummary".to_string());
        };

        let mut summary_by_op: BTreeMap<String, _> = summary
            .operations
            .iter()
            .cloned()
            .map(|op_sum| (op_sum.op_id.clone(), op_sum))
            .collect();
        let mut setup_op_ids = Vec::new();

        for (oi, op) in s.operations.iter().enumerate() {
            if let Some(of) = op_filter
                && !op.id.eq_ignore_ascii_case(of)
                && !op.name.eq_ignore_ascii_case(of)
            {
                continue;
            }
            if op.suppressed {
                ops_out.push(GenerateOpSummaryJson::empty_with_status(
                    &s.id,
                    &s.name,
                    &op.id,
                    &op.name,
                    op.kind,
                    "suppressed",
                    None,
                ));
                continue;
            }
            if let Some(op_sum) = summary_by_op.remove(&op.id) {
                let tp = cache
                    .get_for_operation(project, si, oi, assets.cad_revision)
                    .map(|(_, tp)| tp);
                total_est_sec += op_sum.total_est_time_sec;
                warning_count += op_sum.warnings.len();
                ops_out.push(GenerateOpSummaryJson::from_toolpath_summary(
                    &s.id,
                    &s.name,
                    "ok",
                    op_sum,
                    tp.as_deref(),
                ));
                setup_op_ids.push(op.id.clone());
                if want_cl && let Some(tp_arc) = tp {
                    cl_bundle.insert_operation(ClExportOperation {
                        setup_id: s.id.clone(),
                        setup_name: s.name.clone(),
                        op_id: op.id.clone(),
                        op_name: op.name.clone(),
                        op_kind: op.kind.label().to_string(),
                        toolpath: (*tp_arc).clone(),
                    });
                }
            } else {
                let scope_label = format!("Setup '{}' -> Op '{}'", s.name, op.name);
                let hash_opt = compute_operation_input_hash(project, si, oi, assets.cad_revision);
                let cached_err = hash_opt
                    .and_then(|h| cache.get_error(&op.id, h))
                    .map(str::to_string);
                let msg = cached_err.unwrap_or_else(|| {
                    rep.errors
                        .iter()
                        .find(|(sc, _)| sc == &scope_label)
                        .map_or_else(
                            || "toolpath generation produced no output".to_string(),
                            |(_, m)| m.clone(),
                        )
                });
                errors_out.push(GenerateErrorJson::new(
                    Some(s.id.clone()),
                    Some(op.id.clone()),
                    scope_label,
                    msg.clone(),
                ));
                ops_out.push(GenerateOpSummaryJson::empty_with_status(
                    &s.id,
                    &s.name,
                    &op.id,
                    &op.name,
                    op.kind,
                    "error",
                    Some(msg),
                ));
            }
        }

        if !setup_op_ids.is_empty() {
            cl_bundle.push_setup(ClExportSetup {
                setup_id: s.id.clone(),
                setup_name: s.name.clone(),
                operation_ids: setup_op_ids,
            });
        }
        setup_summaries.push(summary);
    }

    for (scope, msg) in &rep.errors {
        if !errors_out
            .iter()
            .any(|e| &e.scope == scope && &e.message == msg)
        {
            errors_out.push(GenerateErrorJson::from_scope(scope.clone(), msg.clone()));
        }
    }

    let emitted_cl = if let Some(emit_path) = arg_str(args, "emit_cl_path") {
        let p = PathBuf::from(emit_path);
        if let Some(parent) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create directory: {e}"))?;
        }
        let text = serde_json::to_string_pretty(&cl_bundle).map_err(|e| e.to_string())?;
        std::fs::write(&p, text)
            .map_err(|e| format!("failed to write CL bundle '{}': {e}", p.display()))?;
        Some(p.display().to_string())
    } else {
        None
    };

    let executed_op_ids: Vec<String> = rep
        .generated
        .iter()
        .map(|(_, op_id, _)| op_id.clone())
        .collect();
    let report = GenerateReportJson {
        project_name: project.project_name.clone(),
        passed: rep.is_ok() && errors_out.is_empty(),
        generated_count: rep.generated.len(),
        cached_count: 0,
        error_count: errors_out.len(),
        warning_count,
        total_est_time_sec: total_est_sec,
        emitted_cl_path: emitted_cl,
        operations: ops_out,
        setup_summaries,
        executed_op_ids,
        errors: errors_out,
    };

    serde_json::to_value(&report).map_err(|e| e.to_string())
}

pub(crate) struct SimulatedSetupRunMeta {
    pub(crate) setup_idx: usize,
    pub(crate) smooth_preview: Option<SmoothPreviewReport>,
    pub(crate) exported_stl: Option<String>,
    pub(crate) exported_stl_triangles: Option<usize>,
}

pub(crate) struct SimulateRunMeta {
    pub(crate) all_setups: bool,
    pub(crate) surface_finish: bool,
    pub(crate) tolerance_mm: f64,
    pub(crate) setups: Vec<SimulatedSetupRunMeta>,
}

/// Runs simulation (Phase 1 of MCP `simulate`) and populates `sim_results[setup.id]` for every
/// simulated setup.
pub(crate) fn exec_simulate_mutation(
    session: &mut ProjectSession,
    assets: &LoadedCadAssets,
    cache: &mut ToolpathCache,
    sim_results: &mut BTreeMap<String, SetupSimulationResult>,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<SimulateRunMeta, String> {
    use super::sim_parity::{
        load_cl_bundle_into_cache, parse_probe_rays_arg, parse_rotary_u_zones_arg,
        simulate_setup_from_part_solid, write_stock_mesh_stl,
    };

    // Validate probe/zone arguments eagerly before spending compute on simulation.
    let _ = parse_probe_rays_arg(args)?;
    let _ = parse_rotary_u_zones_arg(args)?;

    let initial_stock_from_part = arg_bool(args, "initial_stock_from_part").unwrap_or(false);
    let smooth_preview_enabled = arg_bool(args, "smooth_preview").unwrap_or(false);
    let tolerance_mm = arg_f64(args, "tolerance_mm")
        .unwrap_or(0.05)
        .abs()
        .max(1e-4);

    if let Some(cl_path) = arg_str(args, "cl_bundle_path") {
        load_cl_bundle_into_cache(session.doc(), ctx, cl_path, assets.cad_revision, cache)?;
    } else {
        // Ensure toolpaths are generated before simulation.
        let gen_rep = session.generate_blocking_with_parts(
            &assets.part_cads,
            ctx.project_dir.as_deref(),
            cache,
            assets.cad_revision,
        );
        if !gen_rep.is_ok() {
            return Err(format!(
                "toolpath generation failed before simulation: {:?}",
                gen_rep.errors
            ));
        }
    }
    let project = session.doc();

    let mut engine = match arg_str(args, "engine") {
        Some(raw) => SimEngineKind::from_str_loose(raw)?,
        None => SimEngineKind::Heightmap,
    };
    if initial_stock_from_part {
        engine = SimEngineKind::TriDexel;
    }
    let backend = match arg_str(args, "backend") {
        Some(raw) => SimComputeBackendChoice::from_str_loose(raw)?,
        None => SimComputeBackendChoice::Auto,
    };
    let resolution = match arg_str(args, "resolution") {
        Some(raw) => SimResolution::from_str_loose(raw)?,
        None => SimResolution::Standard,
    };
    let mut verify_config = SimVerificationConfig::default();
    if let Some(gt) = arg_f64(args, "gouge_tol_mm") {
        verify_config.gouge_tol_mm = gt.abs().max(1e-4);
    }

    let surface_finish = arg_bool(args, "surface_finish").unwrap_or(false);
    let all_setups = arg_bool(args, "all_setups").unwrap_or(false);

    if all_setups {
        let mut all = if initial_stock_from_part {
            let mut sims = Vec::with_capacity(project.setups.len());
            for si in 0..project.setups.len() {
                let composed = assets.composed_setup_cad(project, si)?;
                sims.push(simulate_setup_from_part_solid(
                    project,
                    si,
                    &composed,
                    ctx.project_dir.as_deref(),
                    cache,
                    assets.cad_revision,
                    resolution,
                    backend,
                    verify_config,
                    surface_finish,
                )?);
            }
            sims
        } else {
            let mut req =
                AllSetupsSimRequest::new(project, assets.primary_cad(), assets.cad_revision, cache);
            req.project_dir = ctx.project_dir.as_deref();
            req.resolution = resolution;
            req.engine = engine;
            req.backend_choice = backend;
            req.verify_config = verify_config;
            req.evaluate_surface_finish = surface_finish;
            simulate_all_setups_with_parts(&req, &assets.part_cads)?
        };

        let sim_count = all.len();
        let mut meta_setups = Vec::with_capacity(sim_count);
        for (si, mut res) in all.drain(..).enumerate() {
            if (tolerance_mm - 0.05).abs() > 1e-6
                && let Some(recomputed) = res.compute_error_report_at_tolerance(tolerance_mm)
            {
                res.error_report = Some(recomputed);
            }
            let smooth_preview =
                smooth_preview_enabled.then(|| evaluate_smooth_preview(&res, tolerance_mm));
            let (exported_stl, exported_stl_triangles) = if let Some(stl_path) =
                arg_str(args, "export_stock_stl")
                && si + 1 == sim_count
            {
                let p = PathBuf::from(stl_path);
                let tris = write_stock_mesh_stl(&res, smooth_preview_enabled, &p)?;
                (Some(p.display().to_string()), Some(tris))
            } else {
                (None, None)
            };
            if let Some(setup_ref) = project.setups.get(si) {
                sim_results.insert(setup_ref.id.clone(), res);
            }
            meta_setups.push(SimulatedSetupRunMeta {
                setup_idx: si,
                smooth_preview,
                exported_stl,
                exported_stl_triangles,
            });
        }
        Ok(SimulateRunMeta {
            all_setups: true,
            surface_finish,
            tolerance_mm,
            setups: meta_setups,
        })
    } else {
        let si = find_setup_index(project, arg_str(args, "setup"))?;
        let explicit_engine = arg_str(args, "engine").is_some();
        let eff_engine = if initial_stock_from_part
            || (!explicit_engine && setup_requires_volumetric_sim(project, si))
        {
            SimEngineKind::TriDexel
        } else {
            engine
        };
        let mut res = if initial_stock_from_part {
            let composed = assets.composed_setup_cad(project, si)?;
            simulate_setup_from_part_solid(
                project,
                si,
                &composed,
                ctx.project_dir.as_deref(),
                cache,
                assets.cad_revision,
                resolution,
                backend,
                verify_config,
                surface_finish,
            )?
        } else {
            let mut req = SetupSimRequest::new(
                project,
                si,
                assets.primary_cad(),
                assets.cad_revision,
                cache,
            );
            req.project_dir = ctx.project_dir.as_deref();
            req.kinematics = resolve_setup_kinematics(project, si, ctx.project_dir.as_deref());
            req.resolution = resolution;
            req.engine = eff_engine;
            req.backend_choice = backend;
            req.verify_config = verify_config;
            req.evaluate_surface_finish = surface_finish;
            simulate_project_setup_with_parts(&req, &assets.part_cads)?
        };

        if (tolerance_mm - 0.05).abs() > 1e-6
            && let Some(recomputed) = res.compute_error_report_at_tolerance(tolerance_mm)
        {
            res.error_report = Some(recomputed);
        }

        let smooth_preview =
            smooth_preview_enabled.then(|| evaluate_smooth_preview(&res, tolerance_mm));
        let (exported_stl, exported_stl_triangles) =
            if let Some(stl_path) = arg_str(args, "export_stock_stl") {
                let p = PathBuf::from(stl_path);
                let tris = write_stock_mesh_stl(&res, smooth_preview_enabled, &p)?;
                (Some(p.display().to_string()), Some(tris))
            } else {
                (None, None)
            };

        sim_results.insert(project.setups[si].id.clone(), res);
        Ok(SimulateRunMeta {
            all_setups: false,
            surface_finish,
            tolerance_mm,
            setups: vec![SimulatedSetupRunMeta {
                setup_idx: si,
                smooth_preview,
                exported_stl,
                exported_stl_triangles,
            }],
        })
    }
}

/// Projects `simulate` MCP JSON response via [`ProjectQuery::QuerySimulationMetrics`] and
/// [`ProjectQuery::ProbeSimulatedStock`] using the canonical [`ProjectSimReportJson`] DTO.
pub(crate) fn build_simulate_response(
    session: &ProjectSession,
    assets: &LoadedCadAssets,
    cache: &ToolpathCache,
    sim_results: &BTreeMap<String, SetupSimulationResult>,
    ctx: &McpSessionContext,
    args: &Value,
    meta: SimulateRunMeta,
) -> Result<Value, String> {
    use super::sim_parity::{
        build_setup_sim_report, parse_probe_rays_arg, parse_rotary_u_zones_arg,
    };

    let project = session.doc();
    let parsed_rays = parse_probe_rays_arg(args)?;
    let parsed_rotary_zones = parse_rotary_u_zones_arg(args)?;
    let verify_tabs = arg_bool(args, "verify_tabs").unwrap_or(false);
    let catalog = load_global_catalog_for_session(ctx, Some(project.effective_machine_id()));
    let mut qctx = QueryContext::empty()
        .with_primary_cad(assets.primary_cad())
        .with_cad_docs(&assets.part_cads)
        .with_toolpath_cache(cache, assets.cad_revision)
        .with_sim_results(sim_results)
        .with_tool_library(&catalog.library);
    if let Some(dir) = ctx.project_dir.as_deref() {
        qctx = qctx.with_project_dir(dir);
    }

    let sim_count = meta.setups.len();
    let mut total_verified_tabs = 0usize;
    let mut multi_setup_summary = None;
    let mut setup_reports = Vec::with_capacity(sim_count);

    for (pos, entry) in meta.setups.iter().enumerate() {
        let si = entry.setup_idx;
        let is_last = pos + 1 == sim_count;
        let QueryOutcome::SimulationMetrics(mut metrics) = session
            .query(
                ProjectQuery::QuerySimulationMetrics {
                    setup_idx: Some(si),
                    include_multi_setup: meta.all_setups && is_last,
                    include_surface_finish: meta.surface_finish,
                },
                &qctx,
            )
            .map_err(|e| super::inspect_measure::format_query_error(&e))?
        else {
            return Err("unexpected query outcome for QuerySimulationMetrics".to_string());
        };

        let mut rays = Vec::with_capacity(parsed_rays.len());
        for &(origin, dir) in &parsed_rays {
            let QueryOutcome::StockCaliper(StockCaliperReport::Ray(ray_rep)) = session
                .query(
                    ProjectQuery::ProbeSimulatedStock {
                        setup_idx: si,
                        probe: StockCaliperProbe::Ray {
                            origin_wcs: [origin.x, origin.y, origin.z],
                            dir_wcs: [dir.x, dir.y, dir.z],
                        },
                    },
                    &qctx,
                )
                .map_err(|e| super::inspect_measure::format_query_error(&e))?
            else {
                return Err("unexpected query outcome for Ray probe".to_string());
            };
            rays.push(ray_rep);
        }

        let tv = if verify_tabs {
            let QueryOutcome::StockCaliper(StockCaliperReport::VerifyTabs(tab_rep)) = session
                .query(
                    ProjectQuery::ProbeSimulatedStock {
                        setup_idx: si,
                        probe: StockCaliperProbe::VerifyTabs,
                    },
                    &qctx,
                )
                .map_err(|e| super::inspect_measure::format_query_error(&e))?
            else {
                return Err("unexpected query outcome for VerifyTabs probe".to_string());
            };
            total_verified_tabs += tab_rep.total_tabs;
            Some(tab_rep)
        } else {
            None
        };

        let rz = if parsed_rotary_zones.is_empty() {
            None
        } else {
            match session.query(
                ProjectQuery::ProbeSimulatedStock {
                    setup_idx: si,
                    probe: StockCaliperProbe::RotaryUZones {
                        zones: parsed_rotary_zones.clone(),
                        tolerance_mm: meta.tolerance_mm,
                    },
                },
                &qctx,
            ) {
                Ok(QueryOutcome::StockCaliper(StockCaliperReport::RotaryUZones(rot_rep))) => {
                    Some(rot_rep)
                }
                // Preserve legacy behavior: non-cylindrical setups omit rotary_zone_metrics.
                Err(_) => None,
                Ok(_) => None,
            }
        };

        if let Some(ms) = metrics.multi_setup.take() {
            multi_setup_summary = Some(ms);
        }

        let sim_opt = project.setups.get(si).and_then(|s| sim_results.get(&s.id));
        let resolution = sim_opt.map_or(SimResolution::Standard, |s| s.resolution);
        let timing = sim_opt.map_or_else(SimTimingBreakdown::default, |s| s.timing);

        setup_reports.push(build_setup_sim_report(
            metrics,
            resolution,
            timing,
            entry.smooth_preview.clone(),
            rays,
            tv,
            rz,
            entry.exported_stl.clone(),
            entry.exported_stl_triangles,
        ));
    }

    let mut dto = ProjectSimReportJson::from_setups(
        project.project_name.clone(),
        setup_reports,
        meta.all_setups,
        multi_setup_summary,
    );
    if verify_tabs && total_verified_tabs == 0 {
        dto.passed = false;
    }

    let report = serde_json::to_value(&dto).map_err(|e| e.to_string())?;

    if let Some(rp) = arg_str(args, "report_path") {
        let p = PathBuf::from(rp);
        if let Some(parent) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create dir '{}': {e}", parent.display()))?;
        }
        let text = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
        std::fs::write(&p, text)
            .map_err(|e| format!("failed to write simulation report '{}': {e}", p.display()))?;
    }

    Ok(report)
}

/// Read-only `simulate(query_only = true)` handler backed strictly by cached `sim_results` and
/// [`ProjectQuery::QuerySimulationMetrics`] (plus optional [`ProjectQuery::ProbeSimulatedStock`]).
pub(crate) fn tool_simulate_query_only(
    session: &ProjectSession,
    assets: &LoadedCadAssets,
    cache: &ToolpathCache,
    sim_results: &BTreeMap<String, SetupSimulationResult>,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    use super::sim_parity::{
        build_setup_sim_report, parse_probe_rays_arg, parse_rotary_u_zones_arg,
    };

    let project = session.doc();
    let parsed_rays = parse_probe_rays_arg(args)?;
    let parsed_rotary_zones = parse_rotary_u_zones_arg(args)?;
    let verify_tabs = arg_bool(args, "verify_tabs").unwrap_or(false);
    let include_multi_setup = arg_bool(args, "all_setups")
        .or_else(|| arg_bool(args, "include_multi_setup"))
        .unwrap_or(false);
    let include_surface_finish = arg_bool(args, "surface_finish")
        .or_else(|| arg_bool(args, "include_surface_finish"))
        .unwrap_or(true);
    let tolerance_mm = arg_f64(args, "tolerance_mm")
        .unwrap_or(0.05)
        .abs()
        .max(1e-4);

    let setup_idx_opt = match super::inspect_measure::arg_selector(args, "setup") {
        Some(sel) => Some(super::inspect_measure::resolve_setup_idx_for_query(
            project,
            Some(&sel),
        )?),
        None => None,
    };

    let catalog = load_global_catalog_for_session(ctx, Some(project.effective_machine_id()));
    let mut qctx = QueryContext::empty()
        .with_primary_cad(assets.primary_cad())
        .with_cad_docs(&assets.part_cads)
        .with_toolpath_cache(cache, assets.cad_revision)
        .with_sim_results(sim_results)
        .with_tool_library(&catalog.library);
    if let Some(dir) = ctx.project_dir.as_deref() {
        qctx = qctx.with_project_dir(dir);
    }

    let QueryOutcome::SimulationMetrics(primary_metrics) = session
        .query(
            ProjectQuery::QuerySimulationMetrics {
                setup_idx: setup_idx_opt,
                include_multi_setup,
                include_surface_finish,
            },
            &qctx,
        )
        .map_err(|e| super::inspect_measure::format_query_error(&e))?
    else {
        return Err("unexpected query outcome for QuerySimulationMetrics".to_string());
    };

    let target_indices: Vec<usize> = if include_multi_setup && setup_idx_opt.is_none() {
        project
            .setups
            .iter()
            .enumerate()
            .filter_map(|(si, s)| sim_results.contains_key(&s.id).then_some(si))
            .collect()
    } else {
        let resolved_idx = setup_idx_opt.unwrap_or_else(|| {
            project
                .setups
                .iter()
                .position(|s| s.id == primary_metrics.setup_id)
                .unwrap_or(0)
        });
        vec![resolved_idx]
    };

    let mut total_verified_tabs = 0usize;
    let mut setup_reports = Vec::with_capacity(target_indices.len());

    for (pos, &si) in target_indices.iter().enumerate() {
        let is_last = pos + 1 == target_indices.len();
        let QueryOutcome::SimulationMetrics(metrics) = session
            .query(
                ProjectQuery::QuerySimulationMetrics {
                    setup_idx: Some(si),
                    include_multi_setup: include_multi_setup && is_last,
                    include_surface_finish,
                },
                &qctx,
            )
            .map_err(|e| super::inspect_measure::format_query_error(&e))?
        else {
            return Err("unexpected query outcome for QuerySimulationMetrics".to_string());
        };

        let mut rays = Vec::with_capacity(parsed_rays.len());
        for &(origin, dir) in &parsed_rays {
            let QueryOutcome::StockCaliper(StockCaliperReport::Ray(ray_rep)) = session
                .query(
                    ProjectQuery::ProbeSimulatedStock {
                        setup_idx: si,
                        probe: StockCaliperProbe::Ray {
                            origin_wcs: [origin.x, origin.y, origin.z],
                            dir_wcs: [dir.x, dir.y, dir.z],
                        },
                    },
                    &qctx,
                )
                .map_err(|e| super::inspect_measure::format_query_error(&e))?
            else {
                return Err("unexpected query outcome for Ray probe".to_string());
            };
            rays.push(ray_rep);
        }

        let tv = if verify_tabs {
            let QueryOutcome::StockCaliper(StockCaliperReport::VerifyTabs(tab_rep)) = session
                .query(
                    ProjectQuery::ProbeSimulatedStock {
                        setup_idx: si,
                        probe: StockCaliperProbe::VerifyTabs,
                    },
                    &qctx,
                )
                .map_err(|e| super::inspect_measure::format_query_error(&e))?
            else {
                return Err("unexpected query outcome for VerifyTabs probe".to_string());
            };
            total_verified_tabs += tab_rep.total_tabs;
            Some(tab_rep)
        } else {
            None
        };

        let rz = if parsed_rotary_zones.is_empty() {
            None
        } else {
            match session.query(
                ProjectQuery::ProbeSimulatedStock {
                    setup_idx: si,
                    probe: StockCaliperProbe::RotaryUZones {
                        zones: parsed_rotary_zones.clone(),
                        tolerance_mm,
                    },
                },
                &qctx,
            ) {
                Ok(QueryOutcome::StockCaliper(StockCaliperReport::RotaryUZones(rot_rep))) => {
                    Some(rot_rep)
                }
                _ => None,
            }
        };

        let sim_opt = project.setups.get(si).and_then(|s| sim_results.get(&s.id));
        let resolution = sim_opt.map_or(SimResolution::Standard, |s| s.resolution);
        let timing = sim_opt.map_or_else(SimTimingBreakdown::default, |s| s.timing);

        setup_reports.push(build_setup_sim_report(
            metrics, resolution, timing, None, rays, tv, rz, None, None,
        ));
    }

    let mut dto = ProjectSimReportJson::from_setups(
        project.project_name.clone(),
        setup_reports,
        include_multi_setup,
        primary_metrics.multi_setup.clone(),
    );
    if verify_tabs && total_verified_tabs == 0 {
        dto.passed = false;
    }

    let mut report = serde_json::to_value(&dto).map_err(|e| e.to_string())?;
    if let Some(map) = report.as_object_mut() {
        map.insert("query_only".to_string(), json!(true));
        map.insert("metrics".to_string(), json!(primary_metrics));
    }

    if let Some(rp) = arg_str(args, "report_path") {
        let p = PathBuf::from(rp);
        if let Some(parent) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create dir '{}': {e}", parent.display()))?;
        }
        let text = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
        std::fs::write(&p, text)
            .map_err(|e| format!("failed to write simulation report '{}': {e}", p.display()))?;
    }

    Ok(report)
}

pub(crate) fn tool_build_gcode(
    session: &mut ProjectSession,
    assets: &LoadedCadAssets,
    cache: &mut ToolpathCache,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let out_dir = PathBuf::from(req_str(args, "output_dir")?);
    let allow_warnings = arg_bool(args, "allow_warnings").unwrap_or(false);
    let post_id_arg = arg_str(args, "post").or_else(|| arg_str(args, "post_profile"));
    let post_file_arg = arg_str(args, "post_profile_file");
    let explicit_post_override = match (post_id_arg, post_file_arg) {
        (Some(id), Some(file)) => {
            return Err(chip_project::ProfileRefError::AmbiguousPostReference {
                context: "build_gcode".to_string(),
                preset_id: id.to_string(),
                file_path: file.to_string(),
            }
            .to_string());
        }
        (Some(id), None) => Some(PostProfileRef::preset_id(id).map_err(|e| e.to_string())?),
        (None, Some(file)) => {
            Some(PostProfileRef::explicit_file_arg(file).map_err(|e| e.to_string())?)
        }
        (None, None) => None,
    };
    let backend_choice = match arg_str(args, "backend") {
        Some(raw) => SimComputeBackendChoice::from_str_loose(raw)?,
        None => SimComputeBackendChoice::Auto,
    };

    // 1. Validate project
    let machine = resolve_machine_for_session(session.doc(), ctx, None)?;
    let val = validate_project_with_machine_and_parts(
        session.doc(),
        ctx.project_dir.as_deref(),
        Some(&assets.part_cads),
        Some(&machine),
    );
    if !val.is_valid() {
        return Err(format!(
            "build blocked: project validation failed with {} error(s): {:?}",
            val.error_count(),
            val.diagnostics
        ));
    }

    // 2. Generate toolpaths
    let gen_rep = session.generate_blocking_with_parts(
        &assets.part_cads,
        ctx.project_dir.as_deref(),
        cache,
        assets.cad_revision,
    );
    if !gen_rep.is_ok() {
        return Err(format!(
            "build blocked: generation failed: {:?}",
            gen_rep.errors
        ));
    }
    let project = session.doc();

    let setup_indices: Vec<usize> = if let Some(sf) = arg_str(args, "setup") {
        vec![find_setup_index(project, Some(sf))?]
    } else {
        (0..project.setups.len()).collect()
    };

    // When any setup carries over volumetric stock from an upstream setup, execute the full
    // multi-setup Tri-Dexel carryover chain once so downstream setups simulate on exact
    // carried-over stock rather than raw unmachined stock.
    let mut carryover_sims: Option<Vec<Option<SetupSimulationResult>>> = if project
        .setups
        .iter()
        .any(|s| s.carryover_from_setup_id.is_some())
    {
        let mut all_req =
            AllSetupsSimRequest::new(project, assets.primary_cad(), assets.cad_revision, cache);
        all_req.project_dir = ctx.project_dir.as_deref();
        all_req.resolution = SimResolution::Standard;
        all_req.engine = SimEngineKind::TriDexel;
        all_req.backend_choice = backend_choice;
        let all = simulate_all_setups_with_parts(&all_req, &assets.part_cads)?;
        Some(all.into_iter().map(Some).collect())
    } else {
        None
    };

    std::fs::create_dir_all(&out_dir).map_err(|e| {
        format!(
            "failed to create output directory '{}': {e}",
            out_dir.display()
        )
    })?;

    let mut emitted_files: Vec<BuildFileSummaryJson> = Vec::new();
    let mut sim_reports: Vec<SetupSimReportJson> = Vec::new();
    let mut build_warnings: Vec<String> = Vec::new();

    for si in setup_indices {
        // 3. Mandatory pre-post physical simulation gate
        let sim = if let Some(slot) = carryover_sims.as_mut().and_then(|v| v.get_mut(si))
            && let Some(precomputed) = slot.take()
        {
            precomputed
        } else {
            let engine = if setup_requires_volumetric_sim(project, si) {
                SimEngineKind::TriDexel
            } else {
                SimEngineKind::Heightmap
            };
            let mut sim_req = SetupSimRequest::new(
                project,
                si,
                assets.primary_cad(),
                assets.cad_revision,
                cache,
            );
            sim_req.project_dir = ctx.project_dir.as_deref();
            sim_req.kinematics = resolve_setup_kinematics(project, si, ctx.project_dir.as_deref());
            sim_req.engine = engine;
            sim_req.backend_choice = backend_choice;
            simulate_project_setup_with_parts(&sim_req, &assets.part_cads)?
        };

        let counts = sim.diagnostic_counts();
        if counts.has_critical_errors() {
            let criticals: Vec<_> = sim.critical_diagnostics().collect();
            return Err(format!(
                "build blocked on setup '{}': {} critical simulation crash/gouge(s) detected: {:?}",
                project.setups[si].name, counts.critical_errors, criticals
            ));
        }
        if counts.has_warnings() && !allow_warnings {
            let warnings: Vec<_> = sim.warning_diagnostics().collect();
            return Err(format!(
                "build blocked on setup '{}': {} simulation warning(s) detected (pass allow_warnings=true to override non-critical warnings): {:?}",
                project.setups[si].name, counts.warnings, warnings
            ));
        }

        // 4. Post-process verified CL-data to G-code files (applying machine preamble/postamble
        //    overrides unless an explicit post / post_profile_file override was supplied)
        let resolved_post = resolve_setup_post_profile_in(
            project,
            si,
            ctx.project_dir.as_deref(),
            ctx.user_machines_dir().as_deref(),
            ctx.user_posts_dir().as_deref(),
            explicit_post_override.as_ref(),
        )
        .map_err(|e| {
            format!(
                "failed to resolve post profile for setup '{}': {e}",
                project.setups[si].name
            )
        })?;
        let profile = resolved_post.profile;

        if profile.source == PostProfileSource::ProjectOrBundle {
            build_warnings.push(format!(
                "Setup '{}' uses custom post profile '{}' loaded from project/bundle directory; review emitted header/footer G-code before machining.",
                project.setups[si].name, profile.id
            ));
        }

        let stem = build_gcode_file_stem(&project.project_name, &project.setups[si].id);
        let composed_for_post = assets.composed_setup_cad(project, si)?;
        let post_req = SetupPostRequest {
            project,
            setup_idx: si,
            cad_doc: &composed_for_post,
            cad_revision: assets.cad_revision,
            cache,
            post_profile: &profile,
            project_label: &project.project_name,
            program_stem: &stem,
        };
        let post_files = post_process_project_setup(&post_req)?;
        for file in post_files {
            validate_safe_output_filename(&file.filename)
                .map_err(|e| format!("unsafe G-code filename '{}': {e}", file.filename))?;
            let dest = out_dir.join(&file.filename);
            std::fs::write(&dest, &file.content)
                .map_err(|e| format!("failed to write '{}': {e}", dest.display()))?;
            emitted_files.push(BuildFileSummaryJson {
                setup_id: project.setups[si].id.clone(),
                setup_name: project.setups[si].name.clone(),
                post_profile_id: profile.id.clone(),
                filename: file.filename,
                path: dest.display().to_string(),
                line_count: file.line_count,
                byte_count: file.content.len(),
                max_line_chars: file.max_line_chars,
                tool_numbers: file.tool_numbers,
                operation_names: file.operation_names,
                est_time_sec: file.est_time_sec,
                warnings: file.warnings,
            });
        }

        sim_reports.push(SetupSimReportJson::from_setup_result(
            &project.setups[si].id,
            &project.setups[si].name,
            &sim,
            false,
        ));
    }

    let summary = BuildSummaryJson::new(
        project.project_name.clone(),
        out_dir.display().to_string(),
        emitted_files,
        sim_reports,
        build_warnings,
    );
    let summary_path = out_dir.join("build_summary.json");
    let summary_text = serde_json::to_string_pretty(&summary).map_err(|e| e.to_string())?;
    std::fs::write(&summary_path, summary_text)
        .map_err(|e| format!("failed to write '{}': {e}", summary_path.display()))?;

    serde_json::to_value(&summary).map_err(|e| e.to_string())
}

pub(crate) fn tool_bundle_manage(
    project: &ProjectDocument,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let action = req_str(args, "action")?;
    let output_path = PathBuf::from(req_str(args, "output_path")?);
    match action {
        "pack" => {
            let allow_external_assets = arg_bool(args, "allow_external_assets").unwrap_or(false);
            let (pack_proj, pack_dir) = if let Some(src_path) = arg_str(args, "source_path") {
                let p = PathBuf::from(src_path);
                let loaded = ProjectDocument::load_from_path(&p)
                    .map_err(|e| format!("failed to load '{}': {e}", p.display()))?;
                (loaded, p.parent().map(Path::to_path_buf))
            } else {
                (project.clone(), ctx.project_dir.clone())
            };
            let flagged = chip_project::external_or_suspicious_assets_referenced(
                &pack_proj,
                pack_dir.as_deref(),
            );
            if !allow_external_assets && let Some(first) = flagged.first() {
                return Err(format!(
                    "bundle pack failed: {}",
                    chip_project::BundleError::ExternalAssetBlocked {
                        path: first.display().to_string(),
                    }
                ));
            }
            let summary =
                export_chipz_bundle(&pack_proj, pack_dir.as_deref(), &[], &[], &output_path)
                    .map_err(|e| format!("bundle pack failed: {e}"))?;
            Ok(json!({
                "action": "pack",
                "output_path": output_path.display().to_string(),
                "summary": format!("{summary:?}"),
            }))
        }
        "unpack" => {
            let src = PathBuf::from(req_str(args, "source_path")?);
            let unpacked = unpack_chipz_bundle(&src, &output_path)
                .map_err(|e| format!("bundle unpack failed: {e}"))?;
            Ok(json!({
                "action": "unpack",
                "output_dir": output_path.display().to_string(),
                "project_toml_path": unpacked.project_toml_path.display().to_string(),
            }))
        }
        other => Err(format!(
            "unsupported bundle_manage action '{other}'; expected 'pack' or 'unpack'"
        )),
    }
}

pub(crate) fn read_core_resource(
    project: &ProjectDocument,
    assets: &LoadedCadAssets,
    ctx: &McpSessionContext,
    uri: &str,
) -> Result<ResourceContent, McpError> {
    match uri {
        URI_PROJECT_MANIFEST => {
            let toml_text = project.to_toml_string().map_err(|e| {
                McpError::Internal(format!("failed to serialize project manifest: {e}"))
            })?;
            Ok(ResourceContent::text(uri, "application/toml", toml_text))
        }
        URI_PROJECT_SUMMARY => {
            let summary = project_summary_json(project, ctx);
            ResourceContent::json(uri, &summary)
        }
        URI_MATERIALS => {
            let mats = builtin_workpiece_materials();
            ResourceContent::json(uri, &mats)
        }
        URI_MACHINES => {
            let machines = load_available_machines_in(
                ctx.user_machines_dir().as_deref(),
                ctx.project_dir.as_deref(),
            );
            ResourceContent::json(uri, &machines)
        }
        URI_POSTS => {
            let posts = load_available_post_profiles_in(
                ctx.user_posts_dir().as_deref(),
                ctx.project_dir.as_deref(),
            );
            ResourceContent::json(uri, &posts)
        }
        URI_TOOLS_GLOBAL => {
            let catalog = load_global_catalog_for_session(ctx, project.machine_id.as_deref());
            ResourceContent::json(uri, &catalog.library.tools)
        }
        URI_SAMPLES => {
            let items: Vec<Value> = SAMPLE_CATALOG
                .iter()
                .map(|s| {
                    json!({
                        "slug": s.canonical_slug,
                        "format": s.asset_kind.format_label(),
                        "description": s.load_status_message,
                    })
                })
                .collect();
            ResourceContent::json(uri, &items)
        }
        _ => {
            if let Some(setup_id) = uri.strip_prefix("chipcutter://setup/") {
                let tmp_session = ProjectSession::new(project.clone());
                let val = super::setups_workholding::tool_setup_inspect(
                    &tmp_session,
                    assets,
                    ctx,
                    &json!({ "setup": setup_id }),
                )
                .map_err(McpError::ResourceNotFound)?;
                return ResourceContent::json(uri, &val);
            }
            if let Some(rest) = uri.strip_prefix("chipcutter://operation/")
                && let Some((setup_id, op_id)) = rest.split_once('/')
            {
                let val = tool_op_inspect(project, &json!({ "setup": setup_id, "op": op_id }))
                    .map_err(McpError::ResourceNotFound)?;
                return ResourceContent::json(uri, &val);
            }
            Err(McpError::ResourceNotFound(format!(
                "unknown resource URI '{uri}'"
            )))
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::executor::{
        McpSessionExecutor, McpSessionState,
        keepout_setup_config::{tool_setup_manage, tool_setup_set_wcs},
        op_config_advisor::{tool_op_add, tool_op_edit, tool_op_manage},
    };
    use chip_cam::{HeightReference, OperationStatus, WorkOffsetSlot};

    fn mark_setup_ops_clean(state: &mut McpSessionState, setup_idx: usize) {
        let count = state.project().setups[setup_idx].operations.len();
        for oi in 0..count {
            state
                .session
                .set_operation_runtime_status(setup_idx, oi, OperationStatus::Clean);
        }
    }

    #[test]
    fn mcp_op_edit_stepover_heights_anchor_and_non_positive_rpm_feed_parity() {
        let mut state = McpSessionState::new(None);

        // 1. All 7 previously-broken MCP stepover strategies persist requested stepover
        for (idx, strat) in [
            "2d-adaptive",
            "2d-contour",
            "3d-pencil",
            "rotary-2-linear",
            "rotary-4-axis-sim",
            "slot-undercut",
            "dovetail",
        ]
        .iter()
        .enumerate()
        {
            let op_id = format!("op_so_{idx}");
            tool_op_add(
                &mut state.session,
                &state.context,
                &json!({
                    "strategy": strat,
                    "id": op_id,
                }),
            )
            .unwrap_or_else(|e| panic!("op_add {strat} failed: {e}"));

            let requested = 0.65 + (idx as f64) * 0.1;
            tool_op_edit(
                &mut state.session,
                &state.context,
                &json!({
                    "op": op_id,
                    "stepover": format!("{requested:.3}"),
                }),
            )
            .unwrap_or_else(|e| panic!("op_edit stepover on {strat} failed: {e}"));

            let op = state.project().setups[0]
                .operations
                .iter()
                .find(|o| o.id == op_id)
                .unwrap();
            let actual = op.resolved_strategy().stepover().unwrap().value_mm;
            assert!(
                (actual - requested).abs() < 1e-6,
                "{strat} expected stepover {requested}, got {actual}"
            );
        }

        // 2. Drill rejects stepover explicitly
        tool_op_add(
            &mut state.session,
            &state.context,
            &json!({ "strategy": "drill-bore", "id": "op_drill" }),
        )
        .unwrap();
        assert!(
            tool_op_edit(
                &mut state.session,
                &state.context,
                &json!({ "op": "op_drill", "stepover": "1.0" }),
            )
            .is_err()
        );

        // 3. Non-positive RPM, feed, and plunge_feed are rejected (zero silent clamping!)
        for bad in [0.0, -250.0] {
            assert!(
                tool_op_edit(
                    &mut state.session,
                    &state.context,
                    &json!({ "op": "op_so_0", "rpm": bad }),
                )
                .is_err()
            );
            assert!(
                tool_op_edit(
                    &mut state.session,
                    &state.context,
                    &json!({ "op": "op_so_0", "feed": bad }),
                )
                .is_err()
            );
            assert!(
                tool_op_edit(
                    &mut state.session,
                    &state.context,
                    &json!({ "op": "op_so_0", "plunge_feed": bad }),
                )
                .is_err()
            );
        }

        // 4. Unified HeightSpec syntax (<ref>:<expr> and bare numeric) & invalid rejection
        tool_op_edit(
            &mut state.session,
            &state.context,
            &json!({
                "op": "op_so_0",
                "top": "stock_top:-0.5",
                "bottom": "-6.0",
            }),
        )
        .unwrap();
        let op0 = &state.project().setups[0].operations[0];
        assert_eq!(op0.heights.top.reference, HeightReference::StockTop);
        assert!((op0.heights.top.offset.value_mm - (-0.5)).abs() < 1e-12);
        assert_eq!(op0.heights.bottom.reference, HeightReference::WcsOrigin);
        assert!((op0.heights.bottom.offset.value_mm - (-6.0)).abs() < 1e-12);
        assert!(
            tool_op_edit(
                &mut state.session,
                &state.context,
                &json!({ "op": "op_so_0", "bottom": "not_a_height_expr" }),
            )
            .is_err()
        );

        // 5. setup_set_wcs rejects invalid box anchors & applies canonical Z=Max default
        assert!(
            tool_setup_set_wcs(
                &mut state.session,
                &state.assets,
                &json!({ "anchor": "totally_invalid_anchor" }),
            )
            .is_err()
        );
        tool_setup_set_wcs(
            &mut state.session,
            &state.assets,
            &json!({ "anchor": "front-left" }),
        )
        .unwrap();
        assert_eq!(
            state.project().setups[0].wcs.origin,
            chip_cam::WcsOriginMode::StockBoxPoint {
                anchor: chip_cam::BoxAnchor27::TOP_FRONT_LEFT,
            }
        );
    }

    #[test]
    fn mcp_setup_manage_remove_clears_carryover_and_dirties_downstream_ops() {
        let mut state = McpSessionState::new(None);
        let setup0_id = state.project().setups[0].id.clone();

        let added = tool_setup_manage(
            &mut state.session,
            &json!({ "action": "add", "name": "Op 2 Flip" }),
        )
        .unwrap();
        let setup1_id = added["id"].as_str().unwrap().to_string();

        tool_op_add(
            &mut state.session,
            &state.context,
            &json!({ "setup": setup1_id, "strategy": "facing", "id": "op_flip_face" }),
        )
        .unwrap();
        tool_setup_manage(
            &mut state.session,
            &json!({
                "action": "set_carryover",
                "setup": setup1_id,
                "carryover_from_setup_id": setup0_id,
            }),
        )
        .unwrap();
        mark_setup_ops_clean(&mut state, 1);

        let removed = tool_setup_manage(
            &mut state.session,
            &json!({ "action": "remove", "setup": setup0_id }),
        )
        .unwrap();
        assert_eq!(removed["removed_setup_id"], json!(setup0_id));
        assert_eq!(removed["remaining_setups"], json!(1));

        let remaining = &state.project().setups[0];
        assert_eq!(remaining.id, setup1_id);
        assert_eq!(remaining.carryover_from_setup_id, None);
        assert_eq!(
            remaining.operations[0].runtime_status,
            OperationStatus::Dirty
        );

        // Removing the last remaining setup must be rejected.
        assert!(
            tool_setup_manage(
                &mut state.session,
                &json!({ "action": "remove", "setup": setup1_id }),
            )
            .is_err()
        );
    }

    #[test]
    fn mcp_setup_manage_rename_rejects_blank_names_and_preserves_state() {
        let mut state = McpSessionState::new(None);
        tool_op_add(
            &mut state.session,
            &state.context,
            &json!({ "strategy": "facing", "id": "op_face" }),
        )
        .unwrap();
        mark_setup_ops_clean(&mut state, 0);
        let original_name = state.project().setups[0].name.clone();

        for blank in ["", "   ", "\t\n"] {
            let err = tool_setup_manage(
                &mut state.session,
                &json!({ "action": "rename", "setup": "0", "name": blank }),
            )
            .unwrap_err();
            assert!(
                err.to_ascii_lowercase().contains("empty"),
                "expected empty-name error for {blank:?}, got: {err}"
            );
            assert_eq!(state.project().setups[0].name, original_name);
            assert_eq!(
                state.project().setups[0].operations[0].runtime_status,
                OperationStatus::Clean
            );
        }

        let ok = tool_setup_manage(
            &mut state.session,
            &json!({ "action": "rename", "setup": "0", "name": "  Op 1 Vise  " }),
        )
        .unwrap();
        assert_eq!(ok["name"], json!("Op 1 Vise"));
        assert_eq!(state.project().setups[0].name, "Op 1 Vise");
        assert_eq!(
            state.project().setups[0].operations[0].runtime_status,
            OperationStatus::Clean
        );
    }

    #[test]
    fn mcp_setup_manage_duplicate_allocates_distinct_unused_wcs_slot() {
        let mut state = McpSessionState::new(None);
        assert_eq!(state.project().setups[0].wcs_slot, WorkOffsetSlot::G54);

        let dup1 = tool_setup_manage(
            &mut state.session,
            &json!({ "action": "duplicate", "setup": "0" }),
        )
        .unwrap();
        assert_eq!(dup1["index"], json!(1));
        assert_eq!(dup1["wcs_slot"], json!(WorkOffsetSlot::G55.label()));
        assert_eq!(state.project().setups[1].wcs_slot, WorkOffsetSlot::G55);

        let dup2 = tool_setup_manage(
            &mut state.session,
            &json!({ "action": "duplicate", "setup": "0", "name": "  Op 3 Side  " }),
        )
        .unwrap();
        assert_eq!(dup2["index"], json!(1));
        assert_eq!(dup2["name"], json!("Op 3 Side"));
        assert_eq!(dup2["wcs_slot"], json!(WorkOffsetSlot::G56.label()));
        assert_eq!(state.project().setups[1].wcs_slot, WorkOffsetSlot::G56);

        // Out-of-range reorder target is rejected cleanly.
        assert!(
            tool_setup_manage(
                &mut state.session,
                &json!({ "action": "reorder", "setup": "0", "to_index": 3 }),
            )
            .is_err()
        );
        let reordered = tool_setup_manage(
            &mut state.session,
            &json!({ "action": "reorder", "setup": "2", "to_index": 0 }),
        )
        .unwrap();
        assert_eq!(reordered["from_index"], json!(2));
        assert_eq!(reordered["to_index"], json!(0));
    }

    #[test]
    fn mcp_op_manage_actions_dirty_downstream_from_preceding_rest_ops() {
        let mut state = McpSessionState::new(None);
        for (id, rest_mode) in [
            ("op_rough", "disabled"),
            ("op_mid", "disabled"),
            ("op_rest", "preceding"),
        ] {
            tool_op_add(
                &mut state.session,
                &state.context,
                &json!({ "strategy": "pocket_2d", "id": id, "rest_mode": rest_mode }),
            )
            .unwrap();
        }
        let rest_status = |st: &McpSessionState| {
            st.project().setups[0]
                .operations
                .iter()
                .find(|o| o.id == "op_rest")
                .unwrap()
                .runtime_status
                .clone()
        };

        // 1. Suppress / unsuppress dirties downstream rest op
        mark_setup_ops_clean(&mut state, 0);
        let sup = tool_op_manage(
            &mut state.session,
            &state.context,
            &json!({ "action": "suppress", "op": "op_rough" }),
        )
        .unwrap();
        assert_eq!(sup["suppressed"], json!(true));
        assert_eq!(rest_status(&state), OperationStatus::Dirty);

        mark_setup_ops_clean(&mut state, 0);
        let unsup = tool_op_manage(
            &mut state.session,
            &state.context,
            &json!({ "action": "unsuppress", "op": "op_rough" }),
        )
        .unwrap();
        assert_eq!(unsup["suppressed"], json!(false));
        assert_eq!(rest_status(&state), OperationStatus::Dirty);

        // 2. Duplicate dirties downstream rest op
        mark_setup_ops_clean(&mut state, 0);
        let dup = tool_op_manage(
            &mut state.session,
            &state.context,
            &json!({ "action": "duplicate", "op": "op_rough" }),
        )
        .unwrap();
        let dup_id = dup["duplicated_op_id"].as_str().unwrap().to_string();
        assert_eq!(rest_status(&state), OperationStatus::Dirty);

        // 3. Reorder dirties downstream rest op (and validates to_index bounds)
        mark_setup_ops_clean(&mut state, 0);
        assert!(
            tool_op_manage(
                &mut state.session,
                &state.context,
                &json!({ "action": "reorder", "op": "op_mid", "to_index": 99 }),
            )
            .is_err()
        );
        let moved = tool_op_manage(
            &mut state.session,
            &state.context,
            &json!({ "action": "reorder", "op": "op_mid", "to_index": 0 }),
        )
        .unwrap();
        assert_eq!(moved["to_index"], json!(0));
        assert_eq!(rest_status(&state), OperationStatus::Dirty);

        // 4. Remove dirties downstream rest op
        mark_setup_ops_clean(&mut state, 0);
        let rem = tool_op_manage(
            &mut state.session,
            &state.context,
            &json!({ "action": "remove", "op": dup_id }),
        )
        .unwrap();
        assert_eq!(rem["removed_op_id"], json!(dup_id));
        assert_eq!(rest_status(&state), OperationStatus::Dirty);

        // 5. execute_tool_in_session rejects blank setup rename cleanly
        let err_res = McpSessionExecutor::execute_tool_in_session(
            &mut state.session,
            &mut state.assets,
            &mut state.toolpath_cache,
            &mut state.context,
            &mut state._chipz_temp_guard,
            "setup_manage",
            json!({ "action": "rename", "setup": "0", "name": "   " }),
        )
        .unwrap();
        assert!(err_res.is_error);
    }
}
