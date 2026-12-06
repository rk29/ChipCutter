use serde_json::{Value, json};

use crate::panels::{InspectorFocus, OperationTab, SetupTab};

pub(super) fn json_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub(super) fn json_str_or_usize(args: &Value, key: &str) -> Option<String> {
    let v = args.get(key)?;
    if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
        return Some(s.to_string());
    }
    v.as_u64().map(|n| n.to_string())
}

pub(super) fn json_bool_any(args: &Value, keys: &[&str]) -> Option<bool> {
    for key in keys {
        if let Some(b) = args.get(*key).and_then(Value::as_bool) {
            return Some(b);
        }
    }
    None
}

pub(super) fn parse_opt_vec3(args: &Value, key: &str) -> Result<Option<[f64; 3]>, String> {
    let Some(val) = args.get(key) else {
        return Ok(None);
    };
    let arr = val
        .as_array()
        .ok_or_else(|| format!("'{key}' must be a 3-element array [x, y, z]"))?;
    if arr.len() != 3 {
        return Err(format!("'{key}' must contain exactly 3 numbers"));
    }
    let mut out = [0.0; 3];
    for (i, item) in arr.iter().enumerate() {
        out[i] = item
            .as_f64()
            .filter(|v| v.is_finite())
            .ok_or_else(|| format!("'{key}[{i}]' must be a finite number"))?;
    }
    Ok(Some(out))
}

pub(super) fn setup_matches(setup: &chip_cam::Setup, setup_idx: usize, filter: &str) -> bool {
    setup.id.eq_ignore_ascii_case(filter)
        || setup.name.eq_ignore_ascii_case(filter)
        || filter.parse::<usize>().is_ok_and(|i| i == setup_idx)
}

pub(super) fn resolve_setup_idx(
    project: &chip_project::ProjectDocument,
    filter: Option<&str>,
) -> Result<usize, String> {
    if project.setups.is_empty() {
        return Err("project contains no setups".to_string());
    }
    let Some(raw) = filter.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(0);
    };
    if let Ok(idx) = raw.parse::<usize>()
        && idx < project.setups.len()
    {
        return Ok(idx);
    }
    project
        .setups
        .iter()
        .position(|s| s.id.eq_ignore_ascii_case(raw) || s.name.eq_ignore_ascii_case(raw))
        .ok_or_else(|| format!("setup '{raw}' not found in project"))
}

pub(super) fn resolve_op_idx_in_setup(
    setup: &chip_cam::Setup,
    filter: &str,
) -> Result<usize, String> {
    if let Some(i) = setup
        .operations
        .iter()
        .position(|o| o.id.eq_ignore_ascii_case(filter) || o.name.eq_ignore_ascii_case(filter))
    {
        return Ok(i);
    }
    if let Ok(i) = filter.parse::<usize>()
        && i < setup.operations.len()
    {
        return Ok(i);
    }
    Err(format!(
        "operation '{filter}' not found in setup '{}'",
        setup.id
    ))
}

pub(super) fn resolve_op_id_in_project(
    project: &chip_project::ProjectDocument,
    op_filter: &str,
    only_setup_idx: Option<usize>,
) -> Result<(usize, String), String> {
    let setups: Vec<usize> = match only_setup_idx {
        Some(si) => vec![si],
        None => (0..project.setups.len()).collect(),
    };
    for &si in &setups {
        if let Some(op) = project.setups[si].operations.iter().find(|o| {
            o.id.eq_ignore_ascii_case(op_filter) || o.name.eq_ignore_ascii_case(op_filter)
        }) {
            return Ok((si, op.id.clone()));
        }
    }
    if setups.len() == 1
        && let Ok(oi) = op_filter.parse::<usize>()
    {
        let si = setups[0];
        if let Some(op) = project.setups[si].operations.get(oi) {
            return Ok((si, op.id.clone()));
        }
    }
    Err(format!("operation '{op_filter}' not found in project"))
}

pub(super) fn resolve_sketch_idx(
    project: &chip_project::ProjectDocument,
    filter: &str,
) -> Result<usize, String> {
    if let Some(i) = project
        .sketches
        .iter()
        .position(|s| s.id.eq_ignore_ascii_case(filter) || s.name.eq_ignore_ascii_case(filter))
    {
        return Ok(i);
    }
    if let Ok(i) = filter.parse::<usize>()
        && i < project.sketches.len()
    {
        return Ok(i);
    }
    Err(format!("sketch '{filter}' not found in project"))
}

pub(super) fn parse_setup_tab_str(raw: &str) -> Result<SetupTab, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "wcs" => Ok(SetupTab::Wcs),
        "stock" => Ok(SetupTab::Stock),
        "fixtures" | "fixture" | "workholding" => Ok(SetupTab::Fixtures),
        "rotary" | "4th" | "4axis" => Ok(SetupTab::Rotary),
        "heights" => Ok(SetupTab::Heights),
        other => Err(format!(
            "invalid setup tab '{other}'; expected wcs, stock, fixtures, rotary, or heights"
        )),
    }
}

pub(super) fn parse_op_tab_str(raw: &str) -> Result<OperationTab, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "tool" => Ok(OperationTab::Tool),
        "geometry" | "geo" => Ok(OperationTab::Geometry),
        "heights" => Ok(OperationTab::Heights),
        "passes" => Ok(OperationTab::Passes),
        "linking" => Ok(OperationTab::Linking),
        other => Err(format!(
            "invalid operation tab '{other}'; expected tool, geometry, heights, passes, or linking"
        )),
    }
}

pub(super) fn format_setup_tab(tab: SetupTab) -> &'static str {
    match tab {
        SetupTab::Wcs => "wcs",
        SetupTab::Stock => "stock",
        SetupTab::Fixtures => "fixtures",
        SetupTab::Rotary => "rotary",
        SetupTab::Heights => "heights",
    }
}

pub(super) fn format_op_tab(tab: OperationTab) -> &'static str {
    match tab {
        OperationTab::Tool => "tool",
        OperationTab::Geometry => "geometry",
        OperationTab::Heights => "heights",
        OperationTab::Passes => "passes",
        OperationTab::Linking => "linking",
    }
}

pub(super) fn format_inspector_focus(
    project: &chip_project::ProjectDocument,
    focus: InspectorFocus,
) -> Value {
    match focus {
        InspectorFocus::Project => json!({ "kind": "project" }),
        InspectorFocus::CadEntity => json!({ "kind": "cad_entity" }),
        InspectorFocus::Model { model_idx } => json!({
            "kind": "model",
            "model_idx": model_idx,
            "model_id": project.models.get(model_idx).map(|m| m.id.as_str()),
        }),
        InspectorFocus::Sketch { sketch_idx } => json!({
            "kind": "sketch",
            "sketch_idx": sketch_idx,
            "sketch_id": project.sketches.get(sketch_idx).map(|s| s.id.as_str()),
        }),
        InspectorFocus::KeepOutRegion { region_idx } => json!({
            "kind": "keepout",
            "region_idx": region_idx,
            "region_id": project.avoid_regions.get(region_idx).map(|r| r.id.as_str()),
        }),
        InspectorFocus::ProjectTool { tool_idx } => json!({
            "kind": "tool",
            "tool_idx": tool_idx,
            "tool_id": project.tools.get(tool_idx).map(|t| t.id.0.as_str()),
        }),
        InspectorFocus::Setup { setup_idx } => json!({
            "kind": "setup",
            "setup_idx": setup_idx,
            "setup_id": project.setups.get(setup_idx).map(|s| s.id.as_str()),
        }),
        InspectorFocus::Operation { setup_idx, op_idx } => json!({
            "kind": "operation",
            "setup_idx": setup_idx,
            "op_idx": op_idx,
            "setup_id": project.setups.get(setup_idx).map(|s| s.id.as_str()),
            "op_id": project.setups.get(setup_idx).and_then(|s| s.operations.get(op_idx)).map(|o| o.id.as_str()),
        }),
    }
}
