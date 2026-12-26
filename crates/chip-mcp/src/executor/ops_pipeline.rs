//! Operations CRUD/select/manage, physics advisor check/fix, validation, parallel generation,
//! simulation, verified G-code build, `.chipz` bundle pack/unpack, and MCP resource readers.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use chip_cam::{
    HeightReference, HeightSpec, MachinabilitySeverity, OperationKind, RestMachiningMode,
    StrategyParams, TabPlacementMode, TabProfileKind, apply_machinability_fix,
};
use chip_demos::SAMPLE_CATALOG;
use chip_machines::load_available_machines_in;
use chip_math::{EvalContext, ParamLength};
use chip_post::{
    load_available_post_profiles_in, resolve_post_profile_cli_override,
    validate_safe_output_filename,
};
use chip_project::{
    AllSetupsSimRequest, BatchGenerationReport, CommandOutcome, ProjectCommand, ProjectDocument,
    ProjectQuery, ProjectSession, QueryContext, QueryOutcome, SetupPostRequest, SetupSimRequest,
    ToolpathCache, analyze_project_machinability, export_chipz_bundle,
    generate_project_blocking_with_parts, mark_ops_dirty_with_rest, post_process_project_setup,
    resolve_setup_kinematics, setup_requires_volumetric_sim, simulate_all_setups_with_parts,
    simulate_project_setup_with_parts, unpack_chipz_bundle,
    validate_project_with_machine_and_parts,
};
use chip_sim::{
    SetupSimulationResult, SimComputeBackendChoice, SimEngineKind, SimResolution,
    SimVerificationConfig, SmoothPreviewReport, StockCaliperProbe, StockCaliperReport,
    evaluate_smooth_preview,
};
use chip_tools::{AUTO_MATERIAL_PRESET_ID, builtin_workpiece_materials};
use serde_json::{Value, json};

use crate::{
    catalog::resources::{
        URI_MACHINES, URI_MATERIALS, URI_POSTS, URI_PROJECT_MANIFEST, URI_PROJECT_SUMMARY,
        URI_SAMPLES, URI_TOOLS_GLOBAL,
    },
    protocol::{McpError, ResourceContent},
};

use super::{
    LoadedCadAssets, McpSessionContext, arg_bool, arg_f64, arg_param_length, arg_str, arg_u32,
    arg_usize, build_cad_selections, build_sketch_selections, find_op_indices, find_setup_index,
    find_tool_by_filter, load_global_catalog_for_session, merge_json_value, parse_param_length,
    project_summary_json, req_str, resolve_machine_for_session,
};

fn arg_height_spec(
    args: &Value,
    key: &str,
    eval_ctx: &EvalContext,
) -> Result<Option<HeightSpec>, String> {
    let Some(val) = args.get(key) else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    if let Some(num) = val.as_f64() {
        if !num.is_finite() {
            return Err(format!(
                "invalid height-expression for '{key}': non-finite number"
            ));
        }
        return Ok(Some(HeightSpec::new(HeightReference::WcsOrigin, num)));
    }
    if let Some(s) = val.as_str() {
        return HeightSpec::parse(s, eval_ctx).map(Some);
    }
    Err(format!(
        "invalid height-expression for '{key}': expected string or finite number"
    ))
}

fn apply_op_edits(
    project: &mut ProjectDocument,
    ctx: &McpSessionContext,
    si: usize,
    oi: usize,
    args: &Value,
) -> Result<(), String> {
    if let Some(tool_sel) = arg_str(args, "tool") {
        let tool = if let Some(t) = find_tool_by_filter(&project.tools, tool_sel) {
            t.clone()
        } else {
            let cat = load_global_catalog_for_session(ctx, project.machine_id.as_deref());
            let global_t = find_tool_by_filter(&cat.library.tools, tool_sel)
                .ok_or_else(|| format!("tool '{tool_sel}' not found in project or global library"))?
                .clone();
            project.ensure_tool_embedded(&global_t);
            global_t
        };
        project.setups[si].operations[oi].tool_id = Some(tool.id);
    }

    let display_units = project.display_units;
    let op = &mut project.setups[si].operations[oi];
    let eval_ctx = EvalContext::new(display_units);

    if let Some(name) = arg_str(args, "name") {
        op.name = name.to_string();
    }
    if let Some(preset) = arg_str(args, "preset") {
        if preset.eq_ignore_ascii_case("none") {
            op.preset_id = None;
        } else if preset.eq_ignore_ascii_case("auto")
            || preset.eq_ignore_ascii_case(AUTO_MATERIAL_PRESET_ID)
        {
            op.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
        } else {
            op.preset_id = Some(preset.to_string());
        }
    }

    if let Some(h) = arg_height_spec(args, "clearance", &eval_ctx)? {
        op.heights.clearance = h;
    }
    if let Some(h) = arg_height_spec(args, "retract", &eval_ctx)? {
        op.heights.retract = h;
    }
    if let Some(h) = arg_height_spec(args, "feed_height", &eval_ctx)? {
        op.heights.feed = h;
    }
    if let Some(h) = arg_height_spec(args, "top", &eval_ctx)? {
        op.heights.top = h;
    }
    if let Some(h) = arg_height_spec(args, "bottom", &eval_ctx)? {
        op.heights.bottom = h;
    }

    if let Some(sd) = arg_param_length(args, "stepdown", &eval_ctx)? {
        op.passes.max_stepdown = sd;
    }
    if let Some(md) = arg_bool(args, "multiple_depths") {
        op.passes.multiple_depths = md;
    }
    if let Some(sr) = arg_param_length(args, "stock_radial", &eval_ctx)? {
        op.passes.stock_to_leave_radial = sr;
    }
    if let Some(sa) = arg_param_length(args, "stock_axial", &eval_ctx)? {
        op.passes.stock_to_leave_axial = sa;
    }
    if let Some(val) = args.get("rpm").filter(|v| !v.is_null()) {
        let rpm = val
            .as_f64()
            .filter(|v| v.is_finite() && *v > 0.0)
            .ok_or_else(|| "invalid rpm: must be finite and > 0".to_string())?;
        op.feed_overrides.spindle_rpm = Some(rpm);
    }
    if let Some(val) = args.get("feed").filter(|v| !v.is_null()) {
        let feed = val
            .as_f64()
            .filter(|v| v.is_finite() && *v > 0.0)
            .ok_or_else(|| "invalid feed: must be finite and > 0".to_string())?;
        op.feed_overrides.cutting_feed_mm_min = Some(feed);
    }
    if let Some(val) = args.get("plunge_feed").filter(|v| !v.is_null()) {
        let plunge = val
            .as_f64()
            .filter(|v| v.is_finite() && *v > 0.0)
            .ok_or_else(|| "invalid plunge_feed: must be finite and > 0".to_string())?;
        op.feed_overrides.plunge_feed_mm_min = Some(plunge);
    }
    if let Some(len) = arg_param_length(args, "stepover", &eval_ctx)? {
        op.strategy_mut().set_stepover(len)?;
    }

    if let Some(StrategyParams::Contour2D(ref mut c)) = op.strategy {
        if let Some(tabs_count) = arg_u32(args, "tabs_count") {
            c.tabs.enabled = tabs_count > 0;
            if tabs_count > 0 {
                c.tabs.placement = TabPlacementMode::Automatic {
                    count: tabs_count,
                    by_spacing: false,
                    target_spacing: ParamLength::from_mm(60.0),
                };
            }
        }
        if let Some(tw) = arg_str(args, "tabs_width") {
            c.tabs.width = parse_param_length(tw, &eval_ctx)?;
            c.tabs.enabled = true;
        }
        if let Some(th) = arg_str(args, "tabs_height") {
            c.tabs.height = parse_param_length(th, &eval_ctx)?;
            c.tabs.enabled = true;
        }
        if let Some(ts) = arg_str(args, "tabs_shape") {
            c.tabs.profile = match ts.trim().to_ascii_lowercase().as_str() {
                "rectangular" | "rect" => TabProfileKind::Rectangular,
                "triangular" | "tri" => TabProfileKind::Triangular {
                    ramp_angle_deg: 25.0,
                },
                other => {
                    return Err(format!(
                        "invalid tabs_shape '{other}'; expected 'triangular' or 'rectangular'"
                    ));
                }
            };
            c.tabs.enabled = true;
        }
        if let Some(st) = arg_bool(args, "shared_tabs") {
            c.tabs.shared_tabs = st;
            if st {
                c.tabs.enabled = true;
            }
        }
        if let Some(val) = args.get("shared_tab_max_gap_mm").filter(|v| !v.is_null()) {
            if let Some(num) = val.as_f64() {
                if !num.is_finite() || num < 0.0 {
                    return Err("'shared_tab_max_gap_mm' must be finite and >= 0".to_string());
                }
                c.tabs.shared_tab_max_gap_mm = Some(ParamLength::from_mm(num));
                c.tabs.shared_tabs = true;
                c.tabs.enabled = true;
            } else if let Some(s) = val.as_str() {
                let trimmed = s.trim();
                if trimmed.eq_ignore_ascii_case("auto") || trimmed.eq_ignore_ascii_case("none") {
                    c.tabs.shared_tab_max_gap_mm = None;
                } else {
                    c.tabs.shared_tab_max_gap_mm = Some(parse_param_length(trimmed, &eval_ctx)?);
                    c.tabs.shared_tabs = true;
                    c.tabs.enabled = true;
                }
            }
        }
    }

    if let Some(rest_mode) = arg_str(args, "rest_mode") {
        op.passes.rest_machining.mode = match rest_mode
            .trim()
            .to_ascii_lowercase()
            .replace('-', "_")
            .as_str()
        {
            "disabled" | "off" | "none" => RestMachiningMode::Disabled,
            "preceding" | "from_preceding_operations" => {
                RestMachiningMode::FromPrecedingOperations {
                    source_op_ids: Vec::new(),
                }
            }
            "reference_tool" | "prev_tool" | "from_previous_tool" => {
                RestMachiningMode::FromPreviousTool {
                    prev_tool_diameter: ParamLength::from_mm(12.0),
                    prev_stock_to_leave: ParamLength::from_mm(0.0),
                }
            }
            other => {
                return Err(format!(
                    "invalid rest_mode '{other}'; expected 'disabled', 'prev_tool'/'reference_tool', or 'preceding'"
                ));
            }
        };
    }

    if let Some(fopt) = arg_bool(args, "feed_opt") {
        op.passes.feed_optimization.enabled = fopt;
    }

    if let Some(patch) = args.get("params_patch")
        && patch.is_object()
        && let Some(strat) = op.strategy.as_mut()
    {
        let mut cur = serde_json::to_value(&*strat).map_err(|e| e.to_string())?;
        merge_json_value(&mut cur, patch);
        *strat = serde_json::from_value(cur).map_err(|e| format!("invalid params_patch: {e}"))?;
    }

    Ok(())
}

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

pub(crate) fn tool_op_add(
    session: &mut ProjectSession,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let setup_idx = find_setup_index(session.doc(), arg_str(args, "setup"))?;
    let (kind, adaptive_2d) = OperationKind::parse_with_adaptive_flag(req_str(args, "strategy")?)?;
    let name = args
        .get("name")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let catalog = load_global_catalog_for_session(ctx, session.doc().machine_id.as_deref());

    let out = session
        .execute(ProjectCommand::AddOperation {
            setup_idx,
            kind,
            adaptive_2d,
            name,
            tool_library: Some(catalog.library),
            explicit_id: None,
            tool_id: None,
        })
        .map_err(|e| e.to_string())?;
    let CommandOutcome::OperationAdded { op_idx: oi, .. } = out else {
        unreachable!("AddOperation always yields OperationAdded");
    };

    let edit_res = {
        let project = session.legacy_doc_mut();
        if let Some(explicit_id) = arg_str(args, "id") {
            project.setups[setup_idx].operations[oi].id = explicit_id.to_string();
        }
        let r = apply_op_edits(project, ctx, setup_idx, oi, args);
        if r.is_ok() {
            mark_ops_dirty_with_rest(&mut project.setups[setup_idx], &[oi]);
        }
        r
    };
    if let Err(err) = edit_res {
        session.undo();
        return Err(err);
    }

    let doc = session.doc();
    let op = &doc.setups[setup_idx].operations[oi];
    Ok(json!({
        "setup_id": doc.setups[setup_idx].id,
        "op_id": op.id,
        "name": op.name,
        "kind": op.kind,
        "tool_id": op.tool_id.as_ref().map(|t| t.0.as_str()),
        "preset_id": op.preset_id,
    }))
}

pub(crate) fn tool_op_edit(
    project: &mut ProjectDocument,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let (si, oi) = find_op_indices(project, req_str(args, "op")?, arg_str(args, "setup"))?;
    apply_op_edits(project, ctx, si, oi, args)?;
    let mut probe_setup = project.setups[si].clone();
    for op in &mut probe_setup.operations {
        op.runtime_status = chip_cam::OperationStatus::Clean;
    }
    mark_ops_dirty_with_rest(&mut probe_setup, &[oi]);
    let invalidated_op_ids: Vec<String> = probe_setup
        .operations
        .iter()
        .filter(|o| o.runtime_status == chip_cam::OperationStatus::Dirty)
        .map(|o| o.id.clone())
        .collect();
    mark_ops_dirty_with_rest(&mut project.setups[si], &[oi]);
    let op = &project.setups[si].operations[oi];
    Ok(json!({
        "setup_id": project.setups[si].id,
        "op_id": op.id,
        "name": op.name,
        "tool_id": op.tool_id.as_ref().map(|t| t.0.as_str()),
        "preset_id": op.preset_id,
        "invalidated_op_ids": invalidated_op_ids,
    }))
}

pub(crate) fn tool_op_select(
    project: &mut ProjectDocument,
    assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let (si, oi) = find_op_indices(project, req_str(args, "op")?, arg_str(args, "setup"))?;
    let mode = arg_str(args, "mode").unwrap_or("replace");

    if mode == "clear" {
        project.setups[si].operations[oi].selections.clear();
        mark_ops_dirty_with_rest(&mut project.setups[si], &[oi]);
        return Ok(json!({
            "op_id": project.setups[si].operations[oi].id,
            "selection_count": 0,
        }));
    }

    let faces: Vec<u32> = args
        .get("faces")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_u64().and_then(|n| u32::try_from(n).ok()))
                .collect()
        })
        .unwrap_or_default();
    let holes: Vec<u32> = args
        .get("holes")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_u64().and_then(|n| u32::try_from(n).ok()))
                .collect()
        })
        .unwrap_or_default();
    let edges: Vec<u32> = args
        .get("edges")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_u64().and_then(|n| u32::try_from(n).ok()))
                .collect()
        })
        .unwrap_or_default();
    let sketches: Vec<String> = args
        .get("sketches")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();

    let target_doc = if let Some(mid) = arg_str(args, "model_id") {
        assets
            .part_cads
            .get(mid)
            .ok_or_else(|| format!("part model '{mid}' not found in loaded CAD assets"))?
    } else {
        assets.primary_cad()
    };
    let mut new_items = build_cad_selections(target_doc, &faces, &holes, &edges)?;
    if let Some(mid) = arg_str(args, "model_id") {
        for item in &mut new_items {
            match item {
                chip_cam::GeometrySelectionItem::PlanarFace { binding }
                | chip_cam::GeometrySelectionItem::ClosedLoop { binding, .. }
                | chip_cam::GeometrySelectionItem::CylindricalHole { binding } => {
                    binding.model_id = Some(mid.to_string());
                }
                _ => {}
            }
        }
    }
    new_items.extend(build_sketch_selections(project, &sketches)?);

    if let Some(sil_val) = args.get("part_outer_silhouettes").filter(|v| !v.is_null()) {
        if sil_val.as_bool() == Some(true) {
            new_items.push(chip_cam::GeometrySelectionItem::PartOuterSilhouettes {
                part_keys: Vec::new(),
            });
        } else if let Some(arr) = sil_val.as_array() {
            let mut part_keys = Vec::with_capacity(arr.len());
            for item in arr {
                let raw = item.as_str().ok_or_else(|| {
                    "'part_outer_silhouettes' array elements must be part selector strings"
                        .to_string()
                })?;
                let sel = chip_project::parse_part_key_selector(raw).map_err(|e| e.to_string())?;
                part_keys.push(sel.to_part_key());
            }
            new_items.push(chip_cam::GeometrySelectionItem::PartOuterSilhouettes { part_keys });
        } else if sil_val.as_bool() != Some(false) {
            return Err(
                "'part_outer_silhouettes' must be a boolean or array of part selector strings"
                    .to_string(),
            );
        }
    }

    let op = &mut project.setups[si].operations[oi];
    if mode == "append" {
        op.selections.extend(new_items);
    } else {
        op.selections = new_items;
    }
    let op_id = op.id.clone();
    let count = op.selections.len();
    mark_ops_dirty_with_rest(&mut project.setups[si], &[oi]);
    Ok(json!({ "op_id": op_id, "selection_count": count }))
}

pub(crate) fn tool_op_manage(session: &mut ProjectSession, args: &Value) -> Result<Value, String> {
    let action = req_str(args, "action")?;
    let (si, oi) = find_op_indices(session.doc(), req_str(args, "op")?, arg_str(args, "setup"))?;
    match action {
        "suppress" | "unsuppress" => {
            let suppressed = action == "suppress";
            let out = session
                .execute(ProjectCommand::SetOperationSuppressed {
                    setup_idx: si,
                    op_idx: oi,
                    suppressed,
                })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::OperationSuppressedChanged {
                op_id, suppressed, ..
            } = out
            else {
                unreachable!("SetOperationSuppressed always yields OperationSuppressedChanged");
            };
            Ok(json!({ "op_id": op_id, "suppressed": suppressed }))
        }
        "duplicate" => {
            let name = args
                .get("name")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let out = session
                .execute(ProjectCommand::DuplicateOperation {
                    setup_idx: si,
                    op_idx: oi,
                    name,
                })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::OperationDuplicated { op_idx, op_id, .. } = out else {
                unreachable!("DuplicateOperation always yields OperationDuplicated");
            };
            Ok(json!({ "duplicated_op_id": op_id, "index": op_idx }))
        }
        "remove" => {
            let out = session
                .execute(ProjectCommand::RemoveOperation {
                    setup_idx: si,
                    op_idx: oi,
                })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::OperationRemoved {
                removed_id,
                remaining_ops,
                ..
            } = out
            else {
                unreachable!("RemoveOperation always yields OperationRemoved");
            };
            Ok(json!({ "removed_op_id": removed_id, "remaining_ops": remaining_ops }))
        }
        "reorder" => {
            let to_idx = arg_usize(args, "to_index")
                .ok_or_else(|| "reorder requires integer 'to_index'".to_string())?;
            let op_count = session.doc().setups[si].operations.len();
            if to_idx >= op_count {
                return Err(format!(
                    "to_index {to_idx} out of range (setup has {op_count} operation(s))"
                ));
            }
            let to_slot = if to_idx > oi { to_idx + 1 } else { to_idx };
            let out = session
                .execute(ProjectCommand::ReorderOperation {
                    setup_idx: si,
                    from_idx: oi,
                    to_slot,
                })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::OperationReordered { to_idx: moved, .. } = out else {
                unreachable!("ReorderOperation always yields OperationReordered");
            };
            Ok(json!({ "from_index": oi, "to_index": moved }))
        }
        other => Err(format!("unsupported op_manage action '{other}'")),
    }
}

pub(crate) fn tool_advisor_check(
    project: &ProjectDocument,
    assets: &LoadedCadAssets,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let machine = resolve_machine_for_session(project, ctx, arg_str(args, "machine"))?;
    let report = analyze_project_machinability(project, &machine, Some(assets.primary_cad()));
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

pub(crate) fn tool_advisor_fix(
    project: &mut ProjectDocument,
    assets: &LoadedCadAssets,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let machine = resolve_machine_for_session(project, ctx, arg_str(args, "machine"))?;
    let fix_all = arg_bool(args, "all").unwrap_or(false);
    let before = analyze_project_machinability(project, &machine, Some(assets.primary_cad()));
    let mut applied = Vec::new();

    for _pass in 0..4 {
        let cur = analyze_project_machinability(project, &machine, Some(assets.primary_cad()));
        let mut pass_changes = 0usize;
        for (si, s_rep) in cur.setups.iter().enumerate() {
            for (oi, o_rep) in s_rep.operations.iter().enumerate() {
                for finding in &o_rep.findings {
                    let eligible = fix_all || finding.severity == MachinabilitySeverity::Critical;
                    if !eligible {
                        continue;
                    }
                    if let Some(fix) = &finding.suggested_fix {
                        let setup_id = project.setups[si].id.clone();
                        let op = &mut project.setups[si].operations[oi];
                        if apply_machinability_fix(op, fix) {
                            let op_id = op.id.clone();
                            applied.push(json!({
                                "setup_id": setup_id,
                                "op_id": op_id,
                                "finding": finding.title,
                                "fix": fix.label(),
                            }));
                            mark_ops_dirty_with_rest(&mut project.setups[si], &[oi]);
                            pass_changes += 1;
                            break;
                        }
                    }
                }
            }
        }
        if pass_changes == 0 {
            break;
        }
    }

    let after = analyze_project_machinability(project, &machine, Some(assets.primary_cad()));
    Ok(json!({
        "applied_count": applied.len(),
        "before_critical_count": before.critical_count,
        "after_critical_count": after.critical_count,
        "before_warning_count": before.warning_count,
        "after_warning_count": after.warning_count,
        "applied_fixes": applied,
        "before_report": before,
        "after_report": after,
    }))
}

pub(crate) fn tool_validate(
    project: &mut ProjectDocument,
    assets: &LoadedCadAssets,
    cache: &mut ToolpathCache,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let machine = resolve_machine_for_session(project, ctx, arg_str(args, "machine"))?;
    let report = validate_project_with_machine_and_parts(
        project,
        ctx.project_dir.as_deref(),
        Some(&assets.part_cads),
        Some(&machine),
    );
    let mut passed = report.is_valid();

    let gen_summary = if arg_bool(args, "generate").unwrap_or(false) {
        let gen_rep = generate_project_blocking_with_parts(
            project,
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
        let phys = analyze_project_machinability(project, &machine, Some(assets.primary_cad()));
        if strict_physics && phys.critical_count > 0 {
            passed = false;
        }
        Some(phys)
    } else {
        None
    };

    Ok(json!({
        "project_name": project.project_name,
        "machine_id": machine.id,
        "passed": passed,
        "error_count": report.error_count(),
        "warning_count": report.warning_count(),
        "diagnostics": report.diagnostics,
        "generation": gen_summary,
        "physics": physics,
    }))
}

/// Runs blocking parallel toolpath generation against `project` (Phase 1 of MCP `generate`).
pub(crate) fn exec_generate_mutation(
    project: &mut ProjectDocument,
    assets: &LoadedCadAssets,
    cache: &mut ToolpathCache,
    ctx: &McpSessionContext,
) -> BatchGenerationReport {
    generate_project_blocking_with_parts(
        project,
        &assets.part_cads,
        ctx.project_dir.as_deref(),
        cache,
        assets.cad_revision,
    )
}

/// Projects `generate` MCP JSON output via [`ProjectQuery::InspectToolpathSummary`] (Part A4),
/// preserving all existing response keys while adding canonical pass counts, move-type counts,
/// feedrate bounds, tab markers, rapid lifts, and XYZ bounds.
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

    let mut ops_out = Vec::new();
    let mut setup_summaries = Vec::new();
    let mut cl_ops = BTreeMap::new();
    let mut total_est_sec = 0.0_f64;

    for (si, s) in project.setups.iter().enumerate() {
        if let Some(sf) = arg_str(args, "setup")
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

        for op_sum in &summary.operations {
            if let Some(of) = arg_str(args, "op")
                && !op_sum.op_id.eq_ignore_ascii_case(of)
                && !op_sum.op_name.eq_ignore_ascii_case(of)
            {
                continue;
            }
            total_est_sec += op_sum.total_est_time_sec;
            let mut op_val = serde_json::to_value(op_sum).map_err(|e| e.to_string())?;
            if let Some(map) = op_val.as_object_mut() {
                map.insert("setup_id".to_string(), json!(s.id));
                map.insert("est_time_sec".to_string(), json!(op_sum.total_est_time_sec));
            }
            ops_out.push(op_val);

            if arg_str(args, "emit_cl_path").is_some()
                && let Some(oi) = s.operations.iter().position(|o| o.id == op_sum.op_id)
                && let Some((_, tp)) = cache.get_for_operation(project, si, oi, assets.cad_revision)
            {
                cl_ops.insert(
                    format!("{}/{}", s.id, op_sum.op_id),
                    json!({
                        "setup_id": s.id,
                        "op_id": op_sum.op_id,
                        "toolpath": tp.as_ref(),
                    }),
                );
            }
        }
        setup_summaries.push(summary);
    }

    let emitted_cl = if let Some(emit_path) = arg_str(args, "emit_cl_path") {
        let p = PathBuf::from(emit_path);
        if let Some(parent) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create directory: {e}"))?;
        }
        let bundle = json!({
            "schema_version": 1,
            "project_name": project.project_name,
            "operations": cl_ops,
        });
        let text = serde_json::to_string_pretty(&bundle).map_err(|e| e.to_string())?;
        std::fs::write(&p, text)
            .map_err(|e| format!("failed to write CL bundle '{}': {e}", p.display()))?;
        Some(p.display().to_string())
    } else {
        None
    };

    Ok(json!({
        "project_name": project.project_name,
        "passed": rep.is_ok(),
        "generated_count": rep.generated.len(),
        "error_count": rep.errors.len(),
        "errors": rep.errors,
        "total_est_time_sec": total_est_sec,
        "emitted_cl_path": emitted_cl,
        "operations": ops_out,
        "setup_summaries": setup_summaries,
    }))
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
    project: &mut ProjectDocument,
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
        load_cl_bundle_into_cache(project, ctx, cl_path, assets.cad_revision, cache)?;
    } else {
        // Ensure toolpaths are generated before simulation.
        let gen_rep = generate_project_blocking_with_parts(
            project,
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

    let mut engine = match arg_str(args, "engine").unwrap_or("heightmap") {
        "tri-dexel" | "tri_dexel" => SimEngineKind::TriDexel,
        _ => SimEngineKind::Heightmap,
    };
    if initial_stock_from_part {
        engine = SimEngineKind::TriDexel;
    }
    let backend = match arg_str(args, "backend").unwrap_or("cpu") {
        "auto" => SimComputeBackendChoice::Auto,
        "gpu" => SimComputeBackendChoice::Gpu,
        _ => SimComputeBackendChoice::Cpu,
    };
    let resolution = match arg_str(args, "resolution").unwrap_or("standard") {
        "fine" => SimResolution::Fine,
        "ultra" => SimResolution::Ultra,
        _ => SimResolution::Standard,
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
/// [`ProjectQuery::ProbeSimulatedStock`] (retiring all duplicated probers in `sim_parity.rs`).
pub(crate) fn build_simulate_response(
    session: &ProjectSession,
    assets: &LoadedCadAssets,
    cache: &ToolpathCache,
    sim_results: &BTreeMap<String, SetupSimulationResult>,
    ctx: &McpSessionContext,
    args: &Value,
    meta: SimulateRunMeta,
) -> Result<Value, String> {
    use super::sim_parity::{build_setup_sim_json, parse_probe_rays_arg, parse_rotary_u_zones_arg};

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
    let mut passed = true;
    let mut total_verified_tabs = 0usize;
    let mut cumulative_error_report = None;
    let mut multi_setup_summary = None;
    let mut setups_json = Vec::with_capacity(sim_count);

    for (pos, entry) in meta.setups.iter().enumerate() {
        let si = entry.setup_idx;
        let is_last = pos + 1 == sim_count;
        let QueryOutcome::SimulationMetrics(metrics) = session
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

        if !metrics.passed {
            passed = false;
        }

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
            if !tab_rep.passed {
                passed = false;
            }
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

        if let Some(ref er) = metrics.error_report {
            cumulative_error_report = Some(er.clone());
        }
        if let Some(ref ms) = metrics.multi_setup {
            multi_setup_summary = Some(ms.clone());
        }

        setups_json.push(build_setup_sim_json(
            &metrics,
            entry.smooth_preview.as_ref(),
            &rays,
            tv.as_ref(),
            rz.as_ref(),
            entry.exported_stl.as_deref(),
            entry.exported_stl_triangles,
        ));
    }

    if verify_tabs && total_verified_tabs == 0 {
        passed = false;
    }

    let mut report = if meta.all_setups {
        json!({
            "project_name": project.project_name,
            "passed": passed,
            "all_setups": true,
            "setups": setups_json,
        })
    } else {
        json!({
            "project_name": project.project_name,
            "passed": passed,
            "setups": setups_json,
        })
    };
    if let Some(map) = report.as_object_mut() {
        if meta.all_setups
            && let Some(cum) = cumulative_error_report
        {
            map.insert("cumulative_error_report".to_string(), json!(cum));
        }
        if let Some(ms) = multi_setup_summary {
            map.insert("multi_setup".to_string(), json!(ms));
        }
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
    use super::sim_parity::{build_setup_sim_json, parse_probe_rays_arg, parse_rotary_u_zones_arg};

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

    let mut passed = true;
    let mut total_verified_tabs = 0usize;
    let mut setups_json = Vec::with_capacity(target_indices.len());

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
        if !metrics.passed {
            passed = false;
        }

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
            if !tab_rep.passed {
                passed = false;
            }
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

        setups_json.push(build_setup_sim_json(
            &metrics,
            None,
            &rays,
            tv.as_ref(),
            rz.as_ref(),
            None,
            None,
        ));
    }

    if verify_tabs && total_verified_tabs == 0 {
        passed = false;
    }

    let mut report = json!({
        "project_name": project.project_name,
        "query_only": true,
        "passed": passed,
        "setups": setups_json,
        "metrics": primary_metrics,
    });
    if let Some(map) = report.as_object_mut() {
        if include_multi_setup {
            map.insert("all_setups".to_string(), json!(true));
        }
        if let Some(ref ms) = primary_metrics.multi_setup {
            map.insert("multi_setup".to_string(), json!(ms));
            if let Some(ref cum) = ms.final_error_report {
                map.insert("cumulative_error_report".to_string(), json!(cum));
            }
        }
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
    project: &mut ProjectDocument,
    assets: &LoadedCadAssets,
    cache: &mut ToolpathCache,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let out_dir = PathBuf::from(req_str(args, "output_dir")?);
    let allow_warnings = arg_bool(args, "allow_warnings").unwrap_or(false);
    let post_override = arg_str(args, "post");

    // 1. Validate project
    let machine = resolve_machine_for_session(project, ctx, None)?;
    let val = validate_project_with_machine_and_parts(
        project,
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
    let gen_rep = generate_project_blocking_with_parts(
        project,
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

    let setup_indices: Vec<usize> = if let Some(sf) = arg_str(args, "setup") {
        vec![find_setup_index(project, Some(sf))?]
    } else {
        (0..project.setups.len()).collect()
    };

    std::fs::create_dir_all(&out_dir).map_err(|e| {
        format!(
            "failed to create output directory '{}': {e}",
            out_dir.display()
        )
    })?;

    let mut emitted_files = Vec::new();
    for si in setup_indices {
        // 3. Mandatory pre-post physical simulation gate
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
        sim_req.backend_choice = SimComputeBackendChoice::Cpu;

        let sim = simulate_project_setup_with_parts(&sim_req, &assets.part_cads)?;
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

        // 4. Post-process verified CL-data to G-code files
        let post_key = post_override.unwrap_or(&project.setups[si].post_profile);
        let profile = {
            let user_posts = load_available_post_profiles_in(
                ctx.user_posts_dir().as_deref(),
                ctx.project_dir.as_deref(),
            );
            if let Some(found) = user_posts
                .into_iter()
                .find(|p| p.id.eq_ignore_ascii_case(post_key))
            {
                found
            } else {
                resolve_post_profile_cli_override(post_key, ctx.project_dir.as_deref())
                    .map_err(|e| format!("failed to resolve post profile '{post_key}': {e}"))?
            }
        };

        let stem = project.setups[si].id.clone();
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
            emitted_files.push(json!({
                "setup_id": project.setups[si].id,
                "filename": file.filename,
                "path": dest.display().to_string(),
                "line_count": file.line_count,
                "byte_count": file.content.len(),
                "byte_len": file.content.len(),
                "max_line_chars": file.max_line_chars,
                "tool_numbers": file.tool_numbers,
                "operation_names": file.operation_names,
                "est_time_sec": file.est_time_sec,
                "warnings": file.warnings,
            }));
        }
    }

    let summary = json!({
        "project_name": project.project_name,
        "output_dir": out_dir.display().to_string(),
        "file_count": emitted_files.len(),
        "files": emitted_files,
    });
    let summary_path = out_dir.join("build_summary.json");
    let summary_text = serde_json::to_string_pretty(&summary).map_err(|e| e.to_string())?;
    std::fs::write(&summary_path, summary_text)
        .map_err(|e| format!("failed to write '{}': {e}", summary_path.display()))?;

    Ok(summary)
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
        setups_workholding::{tool_setup_manage, tool_setup_set_wcs},
    };
    use chip_cam::{OperationStatus, WorkOffsetSlot};

    #[test]
    fn mcp_op_edit_stepover_heights_anchor_and_non_positive_rpm_feed_parity() {
        let mut state = McpSessionState::new(true, None);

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
                state.session.legacy_doc_mut(),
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
                state.session.legacy_doc_mut(),
                &state.context,
                &json!({ "op": "op_drill", "stepover": "1.0" }),
            )
            .is_err()
        );

        // 3. Non-positive RPM, feed, and plunge_feed are rejected (zero silent clamping!)
        for bad in [0.0, -250.0] {
            assert!(
                tool_op_edit(
                    state.session.legacy_doc_mut(),
                    &state.context,
                    &json!({ "op": "op_so_0", "rpm": bad }),
                )
                .is_err()
            );
            assert!(
                tool_op_edit(
                    state.session.legacy_doc_mut(),
                    &state.context,
                    &json!({ "op": "op_so_0", "feed": bad }),
                )
                .is_err()
            );
            assert!(
                tool_op_edit(
                    state.session.legacy_doc_mut(),
                    &state.context,
                    &json!({ "op": "op_so_0", "plunge_feed": bad }),
                )
                .is_err()
            );
        }

        // 4. Unified HeightSpec syntax (<ref>:<expr> and bare numeric) & invalid rejection
        tool_op_edit(
            state.session.legacy_doc_mut(),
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
                state.session.legacy_doc_mut(),
                &state.context,
                &json!({ "op": "op_so_0", "bottom": "not_a_height_expr" }),
            )
            .is_err()
        );

        // 5. setup_set_wcs rejects invalid box anchors & applies canonical Z=Max default
        assert!(
            tool_setup_set_wcs(
                state.session.legacy_doc_mut(),
                &state.assets,
                &json!({ "anchor": "totally_invalid_anchor" }),
            )
            .is_err()
        );
        tool_setup_set_wcs(
            state.session.legacy_doc_mut(),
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
        let mut state = McpSessionState::new(true, None);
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
        state.session.legacy_doc_mut().setups[1].operations[0].runtime_status =
            OperationStatus::Clean;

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
        let mut state = McpSessionState::new(true, None);
        tool_op_add(
            &mut state.session,
            &state.context,
            &json!({ "strategy": "facing", "id": "op_face" }),
        )
        .unwrap();
        state.session.legacy_doc_mut().setups[0].operations[0].runtime_status =
            OperationStatus::Clean;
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
        let mut state = McpSessionState::new(true, None);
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
        let mut state = McpSessionState::new(true, None);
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
        let mark_all_clean = |st: &mut McpSessionState| {
            for op in &mut st.session.legacy_doc_mut().setups[0].operations {
                op.runtime_status = OperationStatus::Clean;
            }
        };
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
        mark_all_clean(&mut state);
        let sup = tool_op_manage(
            &mut state.session,
            &json!({ "action": "suppress", "op": "op_rough" }),
        )
        .unwrap();
        assert_eq!(sup["suppressed"], json!(true));
        assert_eq!(rest_status(&state), OperationStatus::Dirty);

        mark_all_clean(&mut state);
        let unsup = tool_op_manage(
            &mut state.session,
            &json!({ "action": "unsuppress", "op": "op_rough" }),
        )
        .unwrap();
        assert_eq!(unsup["suppressed"], json!(false));
        assert_eq!(rest_status(&state), OperationStatus::Dirty);

        // 2. Duplicate dirties downstream rest op
        mark_all_clean(&mut state);
        let dup = tool_op_manage(
            &mut state.session,
            &json!({ "action": "duplicate", "op": "op_rough" }),
        )
        .unwrap();
        let dup_id = dup["duplicated_op_id"].as_str().unwrap().to_string();
        assert_eq!(rest_status(&state), OperationStatus::Dirty);

        // 3. Reorder dirties downstream rest op (and validates to_index bounds)
        mark_all_clean(&mut state);
        assert!(
            tool_op_manage(
                &mut state.session,
                &json!({ "action": "reorder", "op": "op_mid", "to_index": 99 }),
            )
            .is_err()
        );
        let moved = tool_op_manage(
            &mut state.session,
            &json!({ "action": "reorder", "op": "op_mid", "to_index": 0 }),
        )
        .unwrap();
        assert_eq!(moved["to_index"], json!(0));
        assert_eq!(rest_status(&state), OperationStatus::Dirty);

        // 4. Remove dirties downstream rest op
        mark_all_clean(&mut state);
        let rem = tool_op_manage(
            &mut state.session,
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
