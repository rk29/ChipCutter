//! D2 Operation Configuration, Tool Assignment, Selections, Holding Tabs, Derived Presets, and
//! Machinability Advisor Fix MCP tool handlers (`op_add`, `op_edit`, `op_select`, `op_manage`,
//! `advisor_fix`) routed exclusively through [`ProjectSession::execute`].

use chip_cam::{
    HeightReference, HeightSpec, MachinabilitySeverity, ManualTabAnchor, Operation, OperationKind,
    RestMachiningMode, StrategyParams, TabPlacementMode, TabProfileKind,
};
use chip_math::{DVec3, DisplayUnit, EvalContext, ParamLength};
use chip_project::{
    CommandError, CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession,
    SelectionEditMode, SelectionTarget, analyze_project_machinability,
    reports::{AdvisorFixReportJson, AppliedFixRecordJson},
};
use chip_tools::{AUTO_MATERIAL_PRESET_ID, Tool};
use serde_json::{Value, json};

use super::{
    LoadedCadAssets, McpSessionContext, arg_bool, arg_f64, arg_param_length, arg_str, arg_u32,
    arg_usize, build_cad_selections, build_sketch_selections, find_op_indices, find_setup_index,
    find_tool_by_filter, load_global_catalog_for_session, merge_json_value, parse_param_length,
    req_str, resolve_machine_for_session,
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

fn resolve_tool_for_session(
    project: &ProjectDocument,
    ctx: &McpSessionContext,
    tool_sel: &str,
) -> Result<Tool, String> {
    if let Some(t) = find_tool_by_filter(&project.tools, tool_sel) {
        return Ok(t.clone());
    }
    let cat = load_global_catalog_for_session(ctx, project.machine_id.as_deref());
    find_tool_by_filter(&cat.library.tools, tool_sel)
        .cloned()
        .ok_or_else(|| format!("tool '{tool_sel}' not found in project or global library"))
}

fn parse_manual_tabs_arg(args: &Value) -> Result<Option<Vec<ManualTabAnchor>>, String> {
    let Some(val) = args.get("manual_tabs") else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    let arr = val.as_array().ok_or(
        "'manual_tabs' must be an array of {contour_index, s_norm, world_point_mm} objects",
    )?;
    let mut out = Vec::with_capacity(arr.len());
    for (idx, item) in arr.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("manual_tabs[{idx}] must be an object"))?;
        let contour_index = match obj.get("contour_index") {
            None | Some(Value::Null) => 0,
            Some(v) => v
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(|| {
                    format!("manual_tabs[{idx}].contour_index must be a non-negative integer")
                })?,
        };
        let s_norm = obj
            .get("s_norm")
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("manual_tabs[{idx}].s_norm must be a number"))?;
        let pt_arr = obj
            .get("world_point_mm")
            .and_then(Value::as_array)
            .filter(|a| a.len() == 3)
            .ok_or_else(|| {
                format!("manual_tabs[{idx}].world_point_mm must be a 3-element number array")
            })?;
        let x = pt_arr[0]
            .as_f64()
            .ok_or_else(|| format!("manual_tabs[{idx}].world_point_mm[0] must be a number"))?;
        let y = pt_arr[1]
            .as_f64()
            .ok_or_else(|| format!("manual_tabs[{idx}].world_point_mm[1] must be a number"))?;
        let z = pt_arr[2]
            .as_f64()
            .ok_or_else(|| format!("manual_tabs[{idx}].world_point_mm[2] must be a number"))?;
        out.push(ManualTabAnchor {
            contour_index,
            s_norm,
            world_point_mm: DVec3::new(x, y, z),
        });
    }
    Ok(Some(out))
}

fn has_draft_edit_keys(args: &Value, include_name: bool) -> bool {
    const KEYS: &[&str] = &[
        "preset",
        "clearance",
        "retract",
        "feed_height",
        "top",
        "bottom",
        "stepdown",
        "multiple_depths",
        "stock_radial",
        "stock_axial",
        "rpm",
        "feed",
        "plunge_feed",
        "stepover",
        "tabs_count",
        "tabs_width",
        "tabs_height",
        "tabs_shape",
        "shared_tabs",
        "shared_tab_max_gap_mm",
        "rest_mode",
        "feed_opt",
        "params_patch",
    ];
    (include_name && args.get("name").is_some_and(|v| !v.is_null()))
        || KEYS
            .iter()
            .any(|k| args.get(*k).is_some_and(|v| !v.is_null()))
}

fn apply_op_draft_edits(
    op: &mut Operation,
    display_units: DisplayUnit,
    args: &Value,
    apply_name: bool,
) -> Result<(), String> {
    let eval_ctx = EvalContext::new(display_units);

    if apply_name && let Some(name_val) = args.get("name").filter(|v| !v.is_null()) {
        let name = name_val.as_str().ok_or("'name' must be a string")?;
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

fn merge_invalidated(dst: &mut Vec<String>, src: Vec<String>) {
    for id in src {
        if !dst.contains(&id) {
            dst.push(id);
        }
    }
}

fn rollback_steps(session: &mut ProjectSession, undo_steps: usize) {
    for _ in 0..undo_steps {
        session.undo();
    }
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
    let explicit_id = args
        .get("id")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let catalog = load_global_catalog_for_session(ctx, session.doc().machine_id.as_deref());

    let tool_id = if let Some(tool_sel) = arg_str(args, "tool") {
        let resolved = find_tool_by_filter(&session.doc().tools, tool_sel)
            .or_else(|| find_tool_by_filter(&catalog.library.tools, tool_sel))
            .ok_or_else(|| format!("tool '{tool_sel}' not found in project or global library"))?;
        Some(resolved.id.clone())
    } else {
        None
    };

    let out = session
        .execute(ProjectCommand::AddOperation {
            setup_idx,
            kind,
            adaptive_2d,
            name,
            tool_library: Some(catalog.library),
            explicit_id,
            tool_id,
        })
        .map_err(|e| e.to_string())?;
    let CommandOutcome::OperationAdded { op_idx: oi, .. } = out else {
        unreachable!("AddOperation always yields OperationAdded");
    };

    let mut undo_steps = 1usize;

    if has_draft_edit_keys(args, false) {
        let display_units = session.doc().display_units;
        let mut draft = session.doc().setups[setup_idx].operations[oi].clone();
        if let Err(err) = apply_op_draft_edits(&mut draft, display_units, args, false) {
            rollback_steps(session, undo_steps);
            return Err(err);
        }
        match session.execute(ProjectCommand::UpdateOperationConfig {
            setup_idx,
            op_idx: oi,
            operation: Box::new(draft),
            undo_label: None,
            embed_tools: Vec::new(),
        }) {
            Ok(CommandOutcome::OperationConfigUpdated { changed, .. }) => {
                if changed {
                    undo_steps += 1;
                }
            }
            Ok(_) => unreachable!("UpdateOperationConfig always yields OperationConfigUpdated"),
            Err(err) => {
                rollback_steps(session, undo_steps);
                return Err(err.to_string());
            }
        }
    }

    match parse_manual_tabs_arg(args) {
        Ok(Some(anchors)) => {
            let enabled = arg_bool(args, "tabs_enabled").unwrap_or(!anchors.is_empty());
            let placement = if anchors.is_empty() {
                None
            } else {
                Some(TabPlacementMode::Manual)
            };
            if let Err(err) = session.execute(ProjectCommand::SetOperationHoldingTabs {
                setup_idx,
                op_idx: oi,
                enabled: Some(enabled),
                placement,
                manual_anchors: Some(anchors),
                undo_label: None,
            }) {
                rollback_steps(session, undo_steps);
                return Err(err.to_string());
            }
        }
        Ok(None) => {}
        Err(err) => {
            rollback_steps(session, undo_steps);
            return Err(err);
        }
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
    session: &mut ProjectSession,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let (si, oi) = find_op_indices(session.doc(), req_str(args, "op")?, arg_str(args, "setup"))?;
    let mut invalidated_op_ids = Vec::new();
    let mut undo_steps = 0usize;

    if let Some(tool_sel) = arg_str(args, "tool") {
        let tool = resolve_tool_for_session(session.doc(), ctx, tool_sel)?;
        let explicit_preset = match arg_str(args, "preset") {
            Some(p) if p.eq_ignore_ascii_case("none") => None,
            Some(p)
                if p.eq_ignore_ascii_case("auto")
                    || p.eq_ignore_ascii_case(AUTO_MATERIAL_PRESET_ID) =>
            {
                Some(AUTO_MATERIAL_PRESET_ID.to_string())
            }
            Some(p) => Some(p.to_string()),
            None => None,
        };
        let clear_feed_overrides = arg_bool(args, "clear_feed_overrides").unwrap_or(false);
        let out = session
            .execute(ProjectCommand::AssignOperationTool {
                setup_idx: si,
                op_idx: oi,
                tool,
                preset_id: explicit_preset,
                clear_feed_overrides,
            })
            .map_err(|e| e.to_string())?;
        let CommandOutcome::OperationToolAssigned {
            changed,
            invalidated_op_ids: inv,
            ..
        } = out
        else {
            unreachable!("AssignOperationTool always yields OperationToolAssigned");
        };
        if changed {
            undo_steps += 1;
        }
        merge_invalidated(&mut invalidated_op_ids, inv);
    }

    let manual_tabs = match parse_manual_tabs_arg(args) {
        Ok(v) => v,
        Err(err) => {
            rollback_steps(session, undo_steps);
            return Err(err);
        }
    };
    let tabs_enabled = arg_bool(args, "tabs_enabled");
    if manual_tabs.is_some() || tabs_enabled.is_some() {
        let enabled = tabs_enabled.or_else(|| manual_tabs.as_ref().map(|a| !a.is_empty()));
        let placement = manual_tabs
            .as_ref()
            .filter(|a| !a.is_empty())
            .map(|_| TabPlacementMode::Manual);
        match session.execute(ProjectCommand::SetOperationHoldingTabs {
            setup_idx: si,
            op_idx: oi,
            enabled,
            placement,
            manual_anchors: manual_tabs,
            undo_label: None,
        }) {
            Ok(CommandOutcome::OperationHoldingTabsUpdated {
                changed,
                invalidated_op_ids: inv,
                ..
            }) => {
                if changed {
                    undo_steps += 1;
                }
                merge_invalidated(&mut invalidated_op_ids, inv);
            }
            Ok(_) => {
                unreachable!("SetOperationHoldingTabs always yields OperationHoldingTabsUpdated")
            }
            Err(err) => {
                rollback_steps(session, undo_steps);
                return Err(err.to_string());
            }
        }
    }

    if has_draft_edit_keys(args, true) {
        let display_units = session.doc().display_units;
        let mut draft = session.doc().setups[si].operations[oi].clone();
        if let Err(err) = apply_op_draft_edits(&mut draft, display_units, args, true) {
            rollback_steps(session, undo_steps);
            return Err(err);
        }
        match session.execute(ProjectCommand::UpdateOperationConfig {
            setup_idx: si,
            op_idx: oi,
            operation: Box::new(draft),
            undo_label: None,
            embed_tools: Vec::new(),
        }) {
            Ok(CommandOutcome::OperationConfigUpdated {
                changed,
                invalidated_op_ids: inv,
                ..
            }) => {
                if changed {
                    undo_steps += 1;
                }
                merge_invalidated(&mut invalidated_op_ids, inv);
            }
            Ok(_) => unreachable!("UpdateOperationConfig always yields OperationConfigUpdated"),
            Err(err) => {
                rollback_steps(session, undo_steps);
                return Err(err.to_string());
            }
        }
    }

    if arg_bool(args, "materialize_derived_preset").unwrap_or(false) {
        let (tool_fallback, max_spindle_rpm) =
            resolve_derived_preset_inputs(session.doc(), ctx, si, oi, args)?;
        match session.execute(ProjectCommand::MaterializeOperationDerivedPreset {
            setup_idx: si,
            op_idx: oi,
            tool_fallback,
            max_spindle_rpm,
        }) {
            Ok(CommandOutcome::OperationDerivedPresetMaterialized {
                invalidated_op_ids: inv,
                ..
            }) => {
                merge_invalidated(&mut invalidated_op_ids, inv);
            }
            Ok(_) => unreachable!(
                "MaterializeOperationDerivedPreset always yields OperationDerivedPresetMaterialized"
            ),
            Err(err) => {
                rollback_steps(session, undo_steps);
                return Err(err.to_string());
            }
        }
    }

    let doc = session.doc();
    let op = &doc.setups[si].operations[oi];
    Ok(json!({
        "setup_id": doc.setups[si].id,
        "op_id": op.id,
        "name": op.name,
        "tool_id": op.tool_id.as_ref().map(|t| t.0.as_str()),
        "preset_id": op.preset_id,
        "invalidated_op_ids": invalidated_op_ids,
    }))
}

fn resolve_derived_preset_inputs(
    doc: &ProjectDocument,
    ctx: &McpSessionContext,
    si: usize,
    oi: usize,
    args: &Value,
) -> Result<(Option<Tool>, Option<f64>), String> {
    let tool_fallback = doc.setups[si].operations[oi]
        .tool_id
        .as_ref()
        .filter(|tid| doc.tool(tid).is_none())
        .and_then(|tid| {
            let cat = load_global_catalog_for_session(ctx, doc.machine_id.as_deref());
            cat.library.tools.into_iter().find(|t| t.id == *tid)
        });
    let max_spindle_rpm = if let Some(val) = args.get("max_spindle_rpm").filter(|v| !v.is_null()) {
        let rpm = val
            .as_f64()
            .ok_or("'max_spindle_rpm' must be a finite positive number")?;
        Some(rpm)
    } else {
        arg_f64(args, "max_spindle_rpm").or_else(|| {
            resolve_machine_for_session(doc, ctx, arg_str(args, "machine"))
                .ok()
                .map(|m| m.spindle.max_rpm)
        })
    };
    Ok((tool_fallback, max_spindle_rpm))
}

pub(crate) fn tool_op_select(
    session: &mut ProjectSession,
    assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let (si, oi) = find_op_indices(session.doc(), req_str(args, "op")?, arg_str(args, "setup"))?;
    let mode_raw = arg_str(args, "mode").unwrap_or("replace");
    let mode = match mode_raw.trim().to_ascii_lowercase().as_str() {
        "clear" => SelectionEditMode::Clear,
        "append" | "add" => SelectionEditMode::Add,
        "replace" => SelectionEditMode::Replace,
        "toggle" => SelectionEditMode::Toggle,
        "remove" => SelectionEditMode::Remove,
        other => {
            return Err(format!(
                "invalid selection mode '{other}'; expected 'replace', 'append'/'add', 'toggle', 'remove', or 'clear'"
            ));
        }
    };
    let target = match arg_str(args, "target").unwrap_or("machining") {
        "machining" => SelectionTarget::Machining,
        "local_avoid" | "avoid" => SelectionTarget::LocalAvoid,
        other => {
            return Err(format!(
                "invalid selection target '{other}'; expected 'machining' or 'local_avoid'"
            ));
        }
    };

    let items = if mode == SelectionEditMode::Clear {
        Vec::new()
    } else {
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
        new_items.extend(build_sketch_selections(session.doc(), &sketches)?);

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
                    let sel =
                        chip_project::parse_part_key_selector(raw).map_err(|e| e.to_string())?;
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
        new_items
    };

    let out = session
        .execute(ProjectCommand::SetOperationSelections {
            setup_idx: si,
            op_idx: oi,
            target,
            mode,
            items,
        })
        .map_err(|e| e.to_string())?;
    let CommandOutcome::OperationSelectionsUpdated {
        op_id,
        selection_count,
        changed,
        invalidated_op_ids,
        ..
    } = out
    else {
        unreachable!("SetOperationSelections always yields OperationSelectionsUpdated");
    };
    Ok(json!({
        "op_id": op_id,
        "selection_count": selection_count,
        "changed": changed,
        "invalidated_op_ids": invalidated_op_ids,
    }))
}

pub(crate) fn tool_op_manage(
    session: &mut ProjectSession,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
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
        "materialize_derived_preset" => {
            let (tool_fallback, max_spindle_rpm) =
                resolve_derived_preset_inputs(session.doc(), ctx, si, oi, args)?;
            let out = session
                .execute(ProjectCommand::MaterializeOperationDerivedPreset {
                    setup_idx: si,
                    op_idx: oi,
                    tool_fallback,
                    max_spindle_rpm,
                })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::OperationDerivedPresetMaterialized {
                op_id,
                tool_id,
                preset_id,
                invalidated_op_ids,
                ..
            } = out
            else {
                unreachable!(
                    "MaterializeOperationDerivedPreset always yields OperationDerivedPresetMaterialized"
                );
            };
            Ok(json!({
                "op_id": op_id,
                "tool_id": tool_id.0,
                "preset_id": preset_id,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        other => Err(format!("unsupported op_manage action '{other}'")),
    }
}

pub(crate) fn tool_advisor_fix(
    session: &mut ProjectSession,
    assets: &LoadedCadAssets,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let machine = resolve_machine_for_session(session.doc(), ctx, arg_str(args, "machine"))?;
    let fix_all = arg_bool(args, "all").unwrap_or(false);
    let filter_setup_idx = match arg_str(args, "setup") {
        Some(sf) => Some(find_setup_index(session.doc(), Some(sf))?),
        None => None,
    };
    let filter_op = match arg_str(args, "op") {
        Some(of) => Some(find_op_indices(session.doc(), of, arg_str(args, "setup"))?),
        None => None,
    };

    let before = analyze_project_machinability(session.doc(), &machine, Some(assets.primary_cad()));
    let mut applied: Vec<AppliedFixRecordJson> = Vec::new();
    let mut invalidated_op_ids = Vec::new();

    for _pass in 0..4 {
        let cur =
            analyze_project_machinability(session.doc(), &machine, Some(assets.primary_cad()));
        let mut pass_changes = 0usize;
        for (si, s_rep) in cur.setups.iter().enumerate() {
            if filter_setup_idx.is_some_and(|fsi| fsi != si) {
                continue;
            }
            for (oi, o_rep) in s_rep.operations.iter().enumerate() {
                if filter_op.is_some_and(|(fsi, foi)| fsi != si || foi != oi) {
                    continue;
                }
                if o_rep.suppressed
                    || session
                        .doc()
                        .setups
                        .get(si)
                        .and_then(|s| s.operations.get(oi))
                        .is_some_and(|op| op.suppressed)
                {
                    continue;
                }
                for finding in &o_rep.findings {
                    let eligible = fix_all || finding.severity == MachinabilitySeverity::Critical;
                    if !eligible {
                        continue;
                    }
                    if let Some(fix) = finding.suggested_fix.clone() {
                        let setup_id = session.doc().setups[si].id.clone();
                        let setup_name = session.doc().setups[si].name.clone();
                        let op_name = session.doc().setups[si].operations[oi].name.clone();
                        match session.execute(ProjectCommand::ApplyMachinabilityFix {
                            setup_idx: si,
                            op_idx: oi,
                            fix,
                        }) {
                            Ok(CommandOutcome::MachinabilityFixApplied {
                                op_id,
                                fix_label,
                                applied: true,
                                invalidated_op_ids: inv,
                                ..
                            }) => {
                                merge_invalidated(&mut invalidated_op_ids, inv);
                                applied.push(AppliedFixRecordJson {
                                    setup_id,
                                    setup_name,
                                    op_id,
                                    op_name,
                                    finding_title: finding.title.clone(),
                                    finding_severity: finding.severity,
                                    fix_label,
                                });
                                pass_changes += 1;
                                break;
                            }
                            Ok(CommandOutcome::MachinabilityFixApplied {
                                applied: false, ..
                            }) => {}
                            Ok(_) => unreachable!(
                                "ApplyMachinabilityFix always yields MachinabilityFixApplied"
                            ),
                            Err(CommandError::OperationSuppressed { .. }) => break,
                            Err(err) => return Err(err.to_string()),
                        }
                    }
                }
            }
        }
        if pass_changes == 0 {
            break;
        }
    }

    let after = analyze_project_machinability(session.doc(), &machine, Some(assets.primary_cad()));
    let report = AdvisorFixReportJson {
        project_name: session.doc().project_name.clone(),
        output_path: None,
        applied_count: applied.len(),
        skipped_count: 0,
        before_critical_count: before.critical_count,
        after_critical_count: after.critical_count,
        before_warning_count: before.warning_count,
        after_warning_count: after.warning_count,
        applied_fixes: applied,
        invalidated_op_ids,
        before_report: Some(before),
        after_report: Some(after),
    };
    serde_json::to_value(&report).map_err(|e| e.to_string())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::executor::{McpSessionExecutor, McpSessionState};
    use chip_cam::{OperationStatus, StrategyParams};

    fn set_op_status(state: &mut McpSessionState, si: usize, oi: usize, status: OperationStatus) {
        assert!(state.session.set_operation_runtime_status(si, oi, status));
    }

    fn ensure_test_drill(state: &mut McpSessionState) -> String {
        if let Some(t) = state
            .project()
            .tools
            .iter()
            .find(|t| matches!(t.geometry, chip_tools::CutterGeometry::TwistDrill { .. }))
        {
            return t.id.0.clone();
        }
        let res = McpSessionExecutor::execute_tool_in_session(
            &mut state.session,
            &mut state.assets,
            &mut state.toolpath_cache,
            &mut state.context,
            &mut state._chipz_temp_guard,
            "tools_manage",
            json!({
                "action": "add",
                "name": "6mm Test Drill",
                "tool_number": 99,
                "cutter_type": "drill",
                "diameter_mm": 6.0,
            }),
        )
        .unwrap();
        assert!(!res.is_error, "failed to add test drill: {res:?}");
        state
            .project()
            .tools
            .iter()
            .find(|t| t.tool_number == 99)
            .unwrap()
            .id
            .0
            .clone()
    }

    #[test]
    fn mcp_op_add_enforces_unique_id_tool_compat_and_rolls_back_on_invalid_param() {
        let mut state = McpSessionState::new(true, None);
        let drill_id = ensure_test_drill(&mut state);

        // 1. Add op with explicit ID
        tool_op_add(
            &mut state.session,
            &state.context,
            &json!({ "strategy": "pocket_2d", "id": "op_unique" }),
        )
        .unwrap();
        assert_eq!(state.project().setups[0].operations.len(), 1);

        // 2. Duplicate explicit ID is rejected
        let dup_err = tool_op_add(
            &mut state.session,
            &state.context,
            &json!({ "strategy": "pocket_2d", "id": "op_unique" }),
        )
        .unwrap_err();
        assert!(
            dup_err.to_ascii_lowercase().contains("duplicate"),
            "{dup_err}"
        );
        assert_eq!(state.project().setups[0].operations.len(), 1);

        // 3. Incompatible tool on pocket_2d (drill) is rejected
        let incompat = tool_op_add(
            &mut state.session,
            &state.context,
            &json!({ "strategy": "pocket_2d", "id": "op_bad_tool", "tool": drill_id }),
        )
        .unwrap_err();
        assert!(
            incompat.to_ascii_lowercase().contains("incompatible"),
            "{incompat}"
        );
        assert_eq!(state.project().setups[0].operations.len(), 1);

        // 4. Invalid param on op_add rolls back cleanly leaving zero partial state
        assert!(
            tool_op_add(
                &mut state.session,
                &state.context,
                &json!({ "strategy": "pocket_2d", "id": "op_rollback", "rpm": -500.0 }),
            )
            .is_err()
        );
        assert_eq!(state.project().setups[0].operations.len(), 1);
        assert!(
            !state.project().setups[0]
                .operations
                .iter()
                .any(|o| o.id == "op_rollback")
        );
    }

    #[test]
    fn mcp_op_edit_validates_tool_compat_preserves_unrelated_dirty_manual_tabs_and_derived_preset()
    {
        let mut state = McpSessionState::new(true, None);
        let drill_id = ensure_test_drill(&mut state);

        tool_op_add(
            &mut state.session,
            &state.context,
            &json!({ "strategy": "contour_2d", "id": "op_c1" }),
        )
        .unwrap();
        tool_op_add(
            &mut state.session,
            &state.context,
            &json!({ "strategy": "pocket_2d", "id": "op_rest", "rest_mode": "preceding" }),
        )
        .unwrap();
        tool_op_add(
            &mut state.session,
            &state.context,
            &json!({ "strategy": "facing", "id": "op_unrelated_dirty" }),
        )
        .unwrap();

        // Mark op_c1 & op_rest Clean, keep op_unrelated_dirty Dirty
        set_op_status(&mut state, 0, 0, OperationStatus::Clean);
        set_op_status(&mut state, 0, 1, OperationStatus::Clean);
        set_op_status(&mut state, 0, 2, OperationStatus::Dirty);

        // 1. Incompatible tool rejected; compatible tool embeds & matches material preset
        assert!(
            tool_op_edit(
                &mut state.session,
                &state.context,
                &json!({ "op": "op_c1", "tool": drill_id }),
            )
            .is_err()
        );
        assert_eq!(
            state.project().setups[0].operations[0].runtime_status,
            OperationStatus::Clean
        );
        let alt_endmill = state
            .project()
            .tools
            .iter()
            .find(|t| {
                matches!(t.geometry, chip_tools::CutterGeometry::FlatEndmill { .. })
                    && Some(&t.id) != state.project().setups[0].operations[0].tool_id.as_ref()
            })
            .map(|t| t.id.0.clone());
        if let Some(em_id) = alt_endmill {
            let assigned = tool_op_edit(
                &mut state.session,
                &state.context,
                &json!({ "op": "op_c1", "tool": em_id }),
            )
            .unwrap();
            assert_eq!(assigned["tool_id"], json!(em_id));
            assert!(
                assigned["preset_id"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
            );
            set_op_status(&mut state, 0, 0, OperationStatus::Clean);
            set_op_status(&mut state, 0, 1, OperationStatus::Clean);
        }

        // 2. Blank name rejected
        assert!(
            tool_op_edit(
                &mut state.session,
                &state.context,
                &json!({ "op": "op_c1", "name": "   " }),
            )
            .is_err()
        );

        // 3. Edit stepdown dirties op_c1 + op_rest and preserves op_unrelated_dirty
        let res = tool_op_edit(
            &mut state.session,
            &state.context,
            &json!({ "op": "op_c1", "stepdown": "1.25" }),
        )
        .unwrap();
        let inv = res["invalidated_op_ids"].as_array().unwrap();
        assert!(inv.contains(&json!("op_c1")));
        assert!(inv.contains(&json!("op_rest")));
        assert!(!inv.contains(&json!("op_unrelated_dirty")));
        assert_eq!(
            state.project().setups[0].operations[2].runtime_status,
            OperationStatus::Dirty
        );

        // 4. Manual holding tabs on contour_2d (rejects out-of-range s_norm, accepts valid)
        assert!(
            tool_op_edit(
                &mut state.session,
                &state.context,
                &json!({
                    "op": "op_c1",
                    "manual_tabs": [{ "contour_index": 0, "s_norm": 1.5, "world_point_mm": [10.0, 0.0, 0.0] }],
                }),
            )
            .is_err()
        );
        tool_op_edit(
            &mut state.session,
            &state.context,
            &json!({
                "op": "op_c1",
                "manual_tabs": [{ "contour_index": 0, "s_norm": 0.25, "world_point_mm": [10.0, 5.0, 0.0] }],
            }),
        )
        .unwrap();
        if let StrategyParams::Contour2D(p) =
            state.project().setups[0].operations[0].resolved_strategy()
        {
            assert!(p.tabs.enabled);
            assert_eq!(p.tabs.placement, TabPlacementMode::Manual);
            assert_eq!(p.tabs.manual_anchors.len(), 1);
            assert!((p.tabs.manual_anchors[0].s_norm - 0.25).abs() < 1e-9);
        } else {
            panic!("expected Contour2D strategy");
        }

        // 5. Materialize derived preset via op_manage clears feed overrides and assigns concrete preset
        tool_op_edit(
            &mut state.session,
            &state.context,
            &json!({ "op": "op_c1", "rpm": 12000.0 }),
        )
        .unwrap();
        assert_eq!(
            state.project().setups[0].operations[0]
                .feed_overrides
                .spindle_rpm,
            Some(12000.0)
        );
        let mat_res = tool_op_manage(
            &mut state.session,
            &state.context,
            &json!({ "action": "materialize_derived_preset", "op": "op_c1" }),
        )
        .unwrap();
        assert!(
            mat_res["preset_id"]
                .as_str()
                .is_some_and(|s| !s.is_empty() && s != AUTO_MATERIAL_PRESET_ID)
        );
        assert!(
            state.project().setups[0].operations[0]
                .feed_overrides
                .is_all_inherited()
        );
    }

    #[test]
    fn mcp_op_select_propagates_rest_invalidation_and_supports_undo() {
        let mut state = McpSessionState::new(true, None);
        let r1 = McpSessionExecutor::execute_tool_in_session(
            &mut state.session,
            &mut state.assets,
            &mut state.toolpath_cache,
            &mut state.context,
            &mut state._chipz_temp_guard,
            "sketch_manage",
            json!({ "action": "create", "id": "sk_1", "name": "Sketch 1" }),
        )
        .unwrap();
        assert!(!r1.is_error);
        let r2 = McpSessionExecutor::execute_tool_in_session(
            &mut state.session,
            &mut state.assets,
            &mut state.toolpath_cache,
            &mut state.context,
            &mut state._chipz_temp_guard,
            "sketch_manage",
            json!({
                "action": "add_rect",
                "sketch": "sk_1",
                "id": "e_rect",
                "x": 0.0,
                "y": 0.0,
                "width": 40.0,
                "height": 20.0,
            }),
        )
        .unwrap();
        assert!(!r2.is_error);

        tool_op_add(
            &mut state.session,
            &state.context,
            &json!({ "strategy": "pocket_2d", "id": "op_p1" }),
        )
        .unwrap();
        tool_op_add(
            &mut state.session,
            &state.context,
            &json!({ "strategy": "pocket_2d", "id": "op_p2_rest", "rest_mode": "preceding" }),
        )
        .unwrap();
        set_op_status(&mut state, 0, 0, OperationStatus::Clean);
        set_op_status(&mut state, 0, 1, OperationStatus::Clean);

        let sel = tool_op_select(
            &mut state.session,
            &state.assets,
            &json!({ "op": "op_p1", "sketches": ["sk_1/entity/e_rect"] }),
        )
        .unwrap();
        assert_eq!(sel["selection_count"], json!(1));
        assert!(
            sel["invalidated_op_ids"]
                .as_array()
                .unwrap()
                .contains(&json!("op_p2_rest"))
        );
        assert_eq!(
            state.project().setups[0].operations[1].runtime_status,
            OperationStatus::Dirty
        );

        assert!(state.session.undo().is_some());
        assert_eq!(state.project().setups[0].operations[0].selections.len(), 0);
    }

    #[test]
    fn mcp_advisor_fix_skips_suppressed_ops_fixes_active_ops_dirties_rest_and_undoes() {
        let mut state = McpSessionState::new(true, None);
        // Active op with extreme RPM/stepdown triggering Critical advisor findings
        tool_op_add(
            &mut state.session,
            &state.context,
            &json!({
                "strategy": "pocket_2d",
                "id": "op_active_bad",
                "rpm": 99999.0,
                "feed": 25000.0,
                "stepdown": "50.0",
            }),
        )
        .unwrap();
        // Suppressed op with identical extreme RPM/stepdown — MUST NOT be mutated!
        tool_op_add(
            &mut state.session,
            &state.context,
            &json!({
                "strategy": "pocket_2d",
                "id": "op_suppressed_bad",
                "rpm": 99999.0,
                "feed": 25000.0,
                "stepdown": "50.0",
            }),
        )
        .unwrap();
        tool_op_manage(
            &mut state.session,
            &state.context,
            &json!({ "action": "suppress", "op": "op_suppressed_bad" }),
        )
        .unwrap();
        // Downstream Rest op
        tool_op_add(
            &mut state.session,
            &state.context,
            &json!({
                "strategy": "pocket_2d",
                "id": "op_rest_downstream",
                "rest_mode": "preceding",
            }),
        )
        .unwrap();

        set_op_status(&mut state, 0, 0, OperationStatus::Clean);
        set_op_status(&mut state, 0, 1, OperationStatus::Clean);
        set_op_status(&mut state, 0, 2, OperationStatus::Clean);

        let sup_before = state.project().setups[0].operations[1].clone();
        let active_before = state.project().setups[0].operations[0].clone();

        let res = tool_advisor_fix(
            &mut state.session,
            &state.assets,
            &state.context,
            &json!({ "all": true }),
        )
        .unwrap();
        let applied_count = res["applied_count"].as_u64().unwrap();
        assert!(applied_count >= 1, "expected at least 1 fix applied: {res}");

        // Active op was fixed and downstream Rest op was invalidated
        assert_ne!(state.project().setups[0].operations[0], active_before);
        assert_eq!(
            state.project().setups[0].operations[2].runtime_status,
            OperationStatus::Dirty
        );
        // Suppressed op was strictly skipped and untouched
        assert_eq!(state.project().setups[0].operations[1], sup_before);
        let applied_fixes = res["applied_fixes"].as_array().unwrap();
        assert!(
            !applied_fixes
                .iter()
                .any(|f| f["op_id"] == json!("op_suppressed_bad")),
            "suppressed op must never appear in applied_fixes: {res}"
        );

        // Undo rolls back advisor fixes
        let undo_before = state.session.undo_len();
        assert!(undo_before >= applied_count as usize);
        for _ in 0..applied_count {
            assert!(state.session.undo().is_some());
        }
        assert_eq!(
            state.project().setups[0].operations[0].feed_overrides,
            active_before.feed_overrides
        );
    }
}
