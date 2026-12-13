//! Shared parsing, lookup, JSON patching, and selection helpers used across M102 CLI authoring nouns.

use std::path::{Path, PathBuf};

use chip_cad::{CadDocument, EdgeId, FaceId, SurfaceKind};
use chip_cam::{
    AxisAnchor, BoxAnchor27, GeometrySelectionItem, HeightReference, HeightSpec, WorkOffsetSlot,
};
use chip_math::{DisplayUnit, EvalContext, ParamLength};
use chip_project::ProjectDocument;
use serde::Serialize;

/// Resolves a setup index from an optional filter (0-based index, setup ID, or setup name).
/// Defaults to `0` when `filter` is `None`.
pub(crate) fn find_setup_index(
    proj: &ProjectDocument,
    filter: Option<&str>,
) -> Result<usize, String> {
    if proj.setups.is_empty() {
        return Err("project contains no setups".to_string());
    }
    let Some(raw) = filter.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(0);
    };
    if let Ok(idx) = raw.parse::<usize>()
        && idx < proj.setups.len()
    {
        return Ok(idx);
    }
    proj.setups
        .iter()
        .position(|s| s.id.eq_ignore_ascii_case(raw) || s.name.eq_ignore_ascii_case(raw))
        .ok_or_else(|| format!("setup '{raw}' not found in project"))
}

/// Resolves `(setup_idx, op_idx)` by operation ID, name, or 0-based index (optionally scoped to `setup_filter`).
pub(crate) fn find_op_indices(
    proj: &ProjectDocument,
    op_filter: &str,
    setup_filter: Option<&str>,
) -> Result<(usize, usize), String> {
    let raw = op_filter.trim();
    if raw.is_empty() {
        return Err("operation filter must not be empty".to_string());
    }
    let search_setups: Vec<usize> = if let Some(sf) = setup_filter {
        vec![find_setup_index(proj, Some(sf))?]
    } else {
        (0..proj.setups.len()).collect()
    };

    // Pass 1: exact ID match (case-insensitive)
    for &si in &search_setups {
        if let Some(oi) = proj.setups[si]
            .operations
            .iter()
            .position(|o| o.id.eq_ignore_ascii_case(raw))
        {
            return Ok((si, oi));
        }
    }
    // Pass 2: exact name match (case-insensitive)
    for &si in &search_setups {
        if let Some(oi) = proj.setups[si]
            .operations
            .iter()
            .position(|o| o.name.eq_ignore_ascii_case(raw))
        {
            return Ok((si, oi));
        }
    }
    // Pass 3: 0-based index (when a single setup is scoped or project has 1 setup)
    if search_setups.len() == 1
        && let Ok(oi) = raw.parse::<usize>()
    {
        let si = search_setups[0];
        if oi < proj.setups[si].operations.len() {
            return Ok((si, oi));
        }
    }
    Err(format!("operation '{raw}' not found in project"))
}

/// Resolves a sketch index by ID, name, or 0-based index.
pub(crate) fn find_sketch_index(proj: &ProjectDocument, filter: &str) -> Result<usize, String> {
    let raw = filter.trim();
    if raw.is_empty() {
        return Err("sketch filter must not be empty".to_string());
    }
    if let Some(idx) = proj
        .sketches
        .iter()
        .position(|s| s.id.eq_ignore_ascii_case(raw))
    {
        return Ok(idx);
    }
    if let Some(idx) = proj
        .sketches
        .iter()
        .position(|s| s.name.eq_ignore_ascii_case(raw))
    {
        return Ok(idx);
    }
    if let Ok(idx) = raw.parse::<usize>()
        && idx < proj.sketches.len()
    {
        return Ok(idx);
    }
    Err(format!("sketch '{raw}' not found in project"))
}

/// Resolves a shared keep-out region index by ID, name, or 0-based index.
pub(crate) fn find_avoid_index(proj: &ProjectDocument, filter: &str) -> Result<usize, String> {
    let raw = filter.trim();
    if raw.is_empty() {
        return Err("keep-out filter must not be empty".to_string());
    }
    if let Some(idx) = proj
        .avoid_regions
        .iter()
        .position(|r| r.id.eq_ignore_ascii_case(raw))
    {
        return Ok(idx);
    }
    if let Some(idx) = proj
        .avoid_regions
        .iter()
        .position(|r| r.name.eq_ignore_ascii_case(raw))
    {
        return Ok(idx);
    }
    if let Ok(idx) = raw.parse::<usize>()
        && idx < proj.avoid_regions.len()
    {
        return Ok(idx);
    }
    Err(format!("keep-out region '{raw}' not found in project"))
}

/// Parses `mm` / `in` display unit strings.
pub(crate) fn parse_display_unit(raw: &str) -> Result<DisplayUnit, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "mm" | "millimeter" | "millimeters" | "metric" => Ok(DisplayUnit::Millimeter),
        "in" | "inch" | "inches" | "imperial" => Ok(DisplayUnit::Inch),
        other => Err(format!("invalid units '{other}'; expected 'mm' or 'in'")),
    }
}

/// Parses a `WorkOffsetSlot` (`g54`..`g59`).
pub(crate) fn parse_wcs_slot(raw: &str) -> Result<WorkOffsetSlot, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "default" | "0" => Ok(WorkOffsetSlot::Default),
        "g54" => Ok(WorkOffsetSlot::G54),
        "g55" => Ok(WorkOffsetSlot::G55),
        "g56" => Ok(WorkOffsetSlot::G56),
        "g57" => Ok(WorkOffsetSlot::G57),
        "g58" => Ok(WorkOffsetSlot::G58),
        "g59" => Ok(WorkOffsetSlot::G59),
        "g59.1" | "g59_1" => Ok(WorkOffsetSlot::G59_1),
        "g59.2" | "g59_2" => Ok(WorkOffsetSlot::G59_2),
        "g59.3" | "g59_3" => Ok(WorkOffsetSlot::G59_3),
        other => Err(format!(
            "invalid WCS slot '{other}'; expected default, g54..g59, or g59.1..g59.3"
        )),
    }
}

/// Parses a `ParamLength` expression using a fallback `EvalContext` (when variables like `tool_d`
/// or `stock_x` may only resolve later during generation).
pub(crate) fn parse_param_length_deferred(
    raw: &str,
    ctx: &EvalContext,
) -> Result<ParamLength, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("empty length expression".to_string());
    }
    if let Ok(v) = trimmed.parse::<f64>()
        && v.is_finite()
    {
        return Ok(ParamLength::from_mm(v));
    }
    match ParamLength::parse(trimmed, ctx) {
        Ok(p) => Ok(p),
        Err(_) => {
            // Try with dummy standard CAM variables so symbolic expressions like `tool_d * 0.5`
            // or `stock_x / 2` parse cleanly even before generation.
            let mut probe = ctx.clone();
            for (k, v) in [
                ("tool_d", 6.0),
                ("tool_r", 3.0),
                ("flute_len", 18.0),
                ("stock_x", 100.0),
                ("stock_y", 100.0),
                ("stock_z", 20.0),
                ("model_top_z", 0.0),
                ("model_bottom_z", -20.0),
                ("rotary_radius", 25.0),
                ("rotary_clearance_r", 35.0),
            ] {
                if probe.get_var(k).is_none() {
                    probe.set_var(k, v);
                }
            }
            ParamLength::parse(trimmed, &probe)
                .map_err(|e| format!("invalid length expression '{trimmed}': {e}"))
        }
    }
}

/// Parses a comma-separated 3-component `ParamLength` vector (`x,y,z`).
pub(crate) fn parse_param_vec3(raw: &str, ctx: &EvalContext) -> Result<[ParamLength; 3], String> {
    let parts: Vec<&str> = raw.split(',').collect();
    if parts.len() != 3 {
        return Err(format!(
            "expected 3 comma-separated values 'x,y,z', got '{raw}'"
        ));
    }
    Ok([
        parse_param_length_deferred(parts[0], ctx)?,
        parse_param_length_deferred(parts[1], ctx)?,
        parse_param_length_deferred(parts[2], ctx)?,
    ])
}

/// Parses a comma-separated 2-component `ParamLength` pair (`a,b`).
pub(crate) fn parse_param_vec2(raw: &str, ctx: &EvalContext) -> Result<[ParamLength; 2], String> {
    let parts: Vec<&str> = raw.split(',').collect();
    if parts.len() != 2 {
        return Err(format!(
            "expected 2 comma-separated values 'a,b', got '{raw}'"
        ));
    }
    Ok([
        parse_param_length_deferred(parts[0], ctx)?,
        parse_param_length_deferred(parts[1], ctx)?,
    ])
}

/// Parses a comma-separated 3-component `f64` triple (`rx,ry,rz`).
pub(crate) fn parse_f64_vec3(raw: &str) -> Result<[f64; 3], String> {
    let parts: Vec<&str> = raw.split(',').collect();
    if parts.len() != 3 {
        return Err(format!(
            "expected 3 comma-separated numbers 'x,y,z', got '{raw}'"
        ));
    }
    let mut out = [0.0; 3];
    for (i, part) in parts.iter().enumerate() {
        let v: f64 = part
            .trim()
            .parse()
            .map_err(|_| format!("invalid number '{}' in '{raw}'", part.trim()))?;
        if !v.is_finite() {
            return Err(format!("non-finite number in '{raw}'"));
        }
        out[i] = v;
    }
    Ok(out)
}

/// Parses a 27-point [`BoxAnchor27`] selector.
///
/// Accepts:
/// - Named presets: `top-front-left`, `top-center`, `top-back-right`, `bottom-front-left`,
///   `bottom-center`, `volumetric-center`, `center`, `mid-center`, etc.
/// - Explicit axis tuple: `min,min,max` / `center,center,max`.
pub(crate) fn parse_box_anchor(raw: &str) -> Result<BoxAnchor27, String> {
    let norm = raw.trim().to_ascii_lowercase().replace('_', "-");
    if norm.contains(',') {
        let parts: Vec<&str> = norm.split(',').collect();
        if parts.len() != 3 {
            return Err(format!(
                "invalid box anchor '{raw}'; expected 'x,y,z' with min|center|max"
            ));
        }
        let parse_axis = |s: &str| match s.trim() {
            "min" | "left" | "front" | "bottom" | "-" => Ok(AxisAnchor::Min),
            "center" | "mid" | "middle" | "0" => Ok(AxisAnchor::Center),
            "max" | "right" | "back" | "rear" | "top" | "+" => Ok(AxisAnchor::Max),
            other => Err(format!(
                "invalid axis anchor '{other}'; expected min, center, or max"
            )),
        };
        return Ok(BoxAnchor27 {
            x: parse_axis(parts[0])?,
            y: parse_axis(parts[1])?,
            z: parse_axis(parts[2])?,
        });
    }

    match norm.as_str() {
        "top-front-left" | "front-left-top" => return Ok(BoxAnchor27::TOP_FRONT_LEFT),
        "top-center" | "top-centre" => return Ok(BoxAnchor27::TOP_CENTER),
        "bottom-front-left" | "front-left-bottom" => return Ok(BoxAnchor27::BOTTOM_FRONT_LEFT),
        "bottom-center" | "bottom-centre" => {
            return Ok(BoxAnchor27 {
                x: AxisAnchor::Center,
                y: AxisAnchor::Center,
                z: AxisAnchor::Min,
            });
        }
        "volumetric-center" | "center" | "mid-center" => return Ok(BoxAnchor27::VOLUMETRIC_CENTER),
        _ => {}
    }

    let mut x = AxisAnchor::Center;
    let mut y = AxisAnchor::Center;
    let mut z = AxisAnchor::Max;
    let mut matched = false;
    for tok in norm.split('-').filter(|t| !t.is_empty()) {
        match tok {
            "top" => {
                z = AxisAnchor::Max;
                matched = true;
            }
            "mid" | "midz" | "middle" => {
                z = AxisAnchor::Center;
                matched = true;
            }
            "bottom" | "bot" => {
                z = AxisAnchor::Min;
                matched = true;
            }
            "front" => {
                y = AxisAnchor::Min;
                matched = true;
            }
            "back" | "rear" => {
                y = AxisAnchor::Max;
                matched = true;
            }
            "left" => {
                x = AxisAnchor::Min;
                matched = true;
            }
            "right" => {
                x = AxisAnchor::Max;
                matched = true;
            }
            "center" | "centre" => {
                matched = true;
            }
            other => {
                return Err(format!(
                    "unrecognized box anchor token '{other}' in '{raw}' (e.g. top-front-left, top-center, bottom-front-left, volumetric-center, or min,min,max)"
                ));
            }
        }
    }
    if !matched {
        return Err(format!("invalid box anchor '{raw}'"));
    }
    Ok(BoxAnchor27 { x, y, z })
}

/// Parses a [`HeightReference`] slug.
pub(crate) fn parse_height_reference(raw: &str) -> Result<HeightReference, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "from_selection" | "selection" | "sel" => Ok(HeightReference::FromSelection),
        "stock_top" => Ok(HeightReference::StockTop),
        "stock_bottom" => Ok(HeightReference::StockBottom),
        "model_top" => Ok(HeightReference::ModelTop),
        "model_bottom" => Ok(HeightReference::ModelBottom),
        "wcs_origin" | "wcs" | "origin" | "z0" => Ok(HeightReference::WcsOrigin),
        "setup_clearance" | "clearance" => Ok(HeightReference::SetupClearance),
        "setup_retract" | "retract" => Ok(HeightReference::SetupRetract),
        "operation_top" | "op_top" | "top" => Ok(HeightReference::OperationTop),
        other => Err(format!(
            "invalid height reference '{other}'; expected from_selection, stock_top, stock_bottom, model_top, model_bottom, wcs_origin, setup_clearance, setup_retract, or operation_top"
        )),
    }
}

/// Parses a compact [`HeightSpec`] string:
/// - `<ref>` (offset = 0)
/// - `<ref>:<offset_expr>` (e.g. `stock_top:-2.0` or `model_bottom:0.5`)
/// - `<ref>+<offset_expr>` or `<ref>-<offset_expr>` (e.g. `stock_top+5.0`, `model_top-1.5`)
pub(crate) fn parse_height_spec(raw: &str, ctx: &EvalContext) -> Result<HeightSpec, String> {
    let trimmed = raw.trim();
    if let Some((r, off)) = trimmed.split_once(':') {
        let reference = parse_height_reference(r)?;
        let offset = parse_param_length_deferred(off, ctx)?;
        return Ok(HeightSpec { reference, offset });
    }
    if let Some(pos) = trimmed.find(['+', '-'])
        && pos > 0
    {
        let (r, off) = trimmed.split_at(pos);
        if let Ok(reference) = parse_height_reference(r) {
            let offset = parse_param_length_deferred(off, ctx)?;
            return Ok(HeightSpec { reference, offset });
        }
    }
    let reference = parse_height_reference(trimmed)?;
    Ok(HeightSpec::new(reference, 0.0))
}

/// Loads a JSON value either directly from an inline JSON string or from `@path/to/file.json`.
pub(crate) fn load_json_arg(raw: &str) -> Result<serde_json::Value, String> {
    let trimmed = raw.trim();
    let content = if let Some(path) = trimmed.strip_prefix('@') {
        std::fs::read_to_string(path)
            .map_err(|e| format!("failed to read JSON file '{path}': {e}"))?
    } else {
        trimmed.to_string()
    };
    serde_json::from_str(&content).map_err(|e| format!("invalid JSON payload: {e}"))
}

/// Recursively merges JSON `patch` into `target` (objects merge key-by-key; other values replace).
pub(crate) fn merge_json_value(target: &mut serde_json::Value, patch: serde_json::Value) {
    match (target, patch) {
        (serde_json::Value::Object(t_map), serde_json::Value::Object(p_map)) => {
            for (k, v) in p_map {
                match t_map.get_mut(&k) {
                    Some(existing) => merge_json_value(existing, v),
                    None => {
                        t_map.insert(k, v);
                    }
                }
            }
        }
        (t, p) => *t = p,
    }
}

/// Parses a comma-separated list of non-empty trimmed strings.
pub(crate) fn split_csv(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Parses a comma-separated list of `u32` IDs.
pub(crate) fn parse_u32_csv(raw: &str, label: &str) -> Result<Vec<u32>, String> {
    let mut out = Vec::new();
    for tok in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let id = tok
            .parse::<u32>()
            .map_err(|_| format!("invalid {label} ID '{tok}' (expected non-negative integer)"))?;
        out.push(id);
    }
    Ok(out)
}

/// Grouped geometry-selection filters shared by `op select` and `keepout add/edit`.
pub(crate) struct GeometrySelectionQuery<'a> {
    pub model_id: Option<&'a str>,
    pub faces: Option<&'a str>,
    pub edges: Option<&'a str>,
    pub holes: Option<&'a str>,
    pub sketches: Option<&'a str>,
    pub reverse: bool,
    pub side_flip: bool,
}

/// Builds [`GeometrySelectionItem`] entries from `--faces`, `--edges`, `--holes`, and `--sketches`.
pub(crate) fn build_geometry_selections(
    proj: &ProjectDocument,
    cad_doc: &CadDocument,
    query: &GeometrySelectionQuery<'_>,
) -> Result<Vec<GeometrySelectionItem>, String> {
    let mut items = Vec::new();

    if let Some(raw_faces) = query.faces {
        for fid in parse_u32_csv(raw_faces, "face")? {
            let binding = cad_doc
                .bind_face_for_model(query.model_id, FaceId(fid))
                .ok_or_else(|| format!("face #{fid} not found in loaded CAD model"))?;
            items.push(GeometrySelectionItem::PlanarFace { binding });
        }
    }

    if let Some(raw_edges) = query.edges {
        for eid in parse_u32_csv(raw_edges, "edge")? {
            let binding = cad_doc
                .bind_edge_for_model(query.model_id, EdgeId(eid))
                .ok_or_else(|| format!("edge #{eid} not found in loaded CAD model"))?;
            items.push(GeometrySelectionItem::ClosedLoop {
                binding,
                reverse: query.reverse,
                side_flip: query.side_flip,
            });
        }
    }

    if let Some(raw_holes) = query.holes {
        for fid in parse_u32_csv(raw_holes, "hole face")? {
            let face = cad_doc
                .face(FaceId(fid))
                .ok_or_else(|| format!("hole face #{fid} not found in loaded CAD model"))?;
            if !matches!(face.surface, SurfaceKind::Cylinder { .. }) {
                return Err(format!("face #{fid} is not a cylindrical hole surface"));
            }
            let binding = cad_doc
                .bind_face_for_model(query.model_id, FaceId(fid))
                .ok_or_else(|| format!("failed to bind hole face #{fid}"))?;
            items.push(GeometrySelectionItem::CylindricalHole { binding });
        }
    }

    if let Some(raw_sketches) = query.sketches {
        for spec in split_csv(raw_sketches) {
            items.push(parse_sketch_selection_spec(
                proj,
                &spec,
                query.reverse,
                query.side_flip,
            )?);
        }
    }

    Ok(items)
}

/// Parses a sketch selection token:
/// - `<sketch_id>` -> `SketchLayerAll { sub_layer: None }`
/// - `<sketch_id>:<sub_layer>` -> `SketchLayerAll { sub_layer: Some(sub_layer) }`
/// - `<sketch_id>/region/<region_id>` -> `SketchRegion`
/// - `<sketch_id>/entity/<entity_id>` -> `SketchEntity`
/// - `<sketch_id>/<item_id>` -> resolves matching region ID first, then entity ID
pub(crate) fn parse_sketch_selection_spec(
    proj: &ProjectDocument,
    spec: &str,
    reverse: bool,
    side_flip: bool,
) -> Result<GeometrySelectionItem, String> {
    if let Some((sk_ref, rest)) = spec.split_once('/') {
        let sk_idx = find_sketch_index(proj, sk_ref)?;
        let sk = &proj.sketches[sk_idx];
        if let Some(reg_id) = rest.strip_prefix("region/") {
            if !sk.regions.iter().any(|r| r.id == reg_id) {
                return Err(format!(
                    "region '{reg_id}' not found in sketch '{}' (run `sketch rebuild` first if entities were just added)",
                    sk.id
                ));
            }
            return Ok(GeometrySelectionItem::SketchRegion {
                sketch_id: sk.id.clone(),
                region_id: reg_id.to_string(),
            });
        }
        if let Some(ent_id) = rest.strip_prefix("entity/") {
            if !sk.entities.iter().any(|e| e.id == ent_id) {
                return Err(format!("entity '{ent_id}' not found in sketch '{}'", sk.id));
            }
            return Ok(GeometrySelectionItem::SketchEntity {
                sketch_id: sk.id.clone(),
                entity_id: ent_id.to_string(),
                reverse,
                side_flip,
            });
        }
        if sk.regions.iter().any(|r| r.id == rest) {
            return Ok(GeometrySelectionItem::SketchRegion {
                sketch_id: sk.id.clone(),
                region_id: rest.to_string(),
            });
        }
        if sk.entities.iter().any(|e| e.id == rest) {
            return Ok(GeometrySelectionItem::SketchEntity {
                sketch_id: sk.id.clone(),
                entity_id: rest.to_string(),
                reverse,
                side_flip,
            });
        }
        return Err(format!(
            "item '{rest}' not found as a region or entity in sketch '{}'",
            sk.id
        ));
    }

    if let Some((sk_ref, sub_layer)) = spec.split_once(':') {
        let sk_idx = find_sketch_index(proj, sk_ref)?;
        let sk = &proj.sketches[sk_idx];
        return Ok(GeometrySelectionItem::SketchLayerAll {
            sketch_id: sk.id.clone(),
            sub_layer: Some(sub_layer.to_string()),
            reverse,
            side_flip,
        });
    }

    let sk_idx = find_sketch_index(proj, spec)?;
    let sk = &proj.sketches[sk_idx];
    Ok(GeometrySelectionItem::SketchLayerAll {
        sketch_id: sk.id.clone(),
        sub_layer: None,
        reverse,
        side_flip,
    })
}

/// Converts a user-supplied 0-based destination index (`0..len`) into the insertion slot expected by
/// `chip_project::move_*_to_slot` (`0..=len`).
pub(crate) fn dest_index_to_slot(
    len: usize,
    from_idx: usize,
    dst_idx: usize,
) -> Result<usize, String> {
    if dst_idx >= len {
        return Err(format!(
            "target index {dst_idx} out of range (valid: 0..{})",
            len.saturating_sub(1)
        ));
    }
    Ok(if dst_idx > from_idx {
        dst_idx + 1
    } else {
        dst_idx
    })
}

/// Saves `proj` to `output.unwrap_or(source)` and returns the destination path.
pub(crate) fn save_project_to_dest(
    proj: &ProjectDocument,
    source: &Path,
    output: Option<PathBuf>,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let dest = output.unwrap_or_else(|| source.to_path_buf());
    proj.save_to_path(&dest)?;
    Ok(dest)
}

/// Emits `payload` as pretty JSON to CLI stdout.
pub(crate) fn print_json<T: Serialize>(payload: &T) -> Result<(), Box<dyn std::error::Error>> {
    crate::cli_println!("{}", serde_json::to_string_pretty(payload)?);
    Ok(())
}

/// Parses an optional material selection string into `ProjectMaterialSelection`.
pub(crate) fn parse_material_selection(raw: &str) -> chip_tools::ProjectMaterialSelection {
    let trimmed = raw.trim();
    let builtins = chip_tools::builtin_workpiece_materials();
    if let Some(m) = builtins
        .iter()
        .find(|m| m.id.eq_ignore_ascii_case(trimmed) || m.name.eq_ignore_ascii_case(trimmed))
    {
        chip_tools::ProjectMaterialSelection::builtin(m.id.clone())
    } else {
        let mut sel = chip_tools::ProjectMaterialSelection::builtin("custom");
        sel.custom_name = Some(trimmed.to_string());
        sel
    }
}
