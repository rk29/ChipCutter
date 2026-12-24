//! Project lifecycle, models, CAD/mesh/2D inspection & import, exact `f64` measurement,
//! reach analysis, 2D sketches, and built-in sample management.

use std::path::{Path, PathBuf};

use chip_cad::{
    CadDocument, CurveKind, FaceId, ModelTransform, SurfaceKind, TopologyGraph,
    group_coaxial_holes, load_model_bytes_cad_doc, measure_pair, measure_single,
    snap_brep_face_to_measure_target,
};
use chip_cam::{
    BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, ReachIssueKind, ReachSeverity, StockConfig,
    WcsOriginMode, analyze_machinability_reach, extract_selection_features_with_sketches,
};
use chip_demos::{SAMPLE_CATALOG, SampleBuildContext, SampleCatalog};
use chip_math::{ArcPolyline2D, ArcSegment2D, DVec2, EvalContext, ParamLength, RigidFrame3};
use chip_project::{
    ModelEntry, ModelRole, ProjectDocument, TempExtractGuard, ToolpathCache,
    builtin_sample_asset_filename, compute_sha256_hex, is_builtin_asset_uri,
    mark_sketch_dependent_ops_dirty, portable_model_path, read_project_asset_bytes,
    rebind_project_to_reloaded_cad, resolve_model_path,
};
use chip_sketch::{
    DxfImportOptions, HersheyFontKind, PointPatternSpec, PolygonSizingMode, RectAnchorMode,
    SketchAnchor, SketchEntity, SketchEntityEntry, SketchFontSource, SketchLayer, SketchPlaneRef,
    SketchTextSpec, SketchTransform2D, SketchTransformAnchor, SlotLengthMode, SvgImportOptions,
    TextHAlign, TextVAlign, VectorImportUnits, import_dxf_path, import_svg_path,
};
use chip_tools::{default_starter_tool_library, starter_undercut_tools};
use serde_json::{Value, json};

use super::{
    LoadedCadAssets, McpSessionContext, arg_bool, arg_f64, arg_param_length, arg_str, arg_u32,
    arg_vec3, find_setup_index, find_sketch_index, find_tool_by_filter,
    load_global_catalog_for_session, parse_display_unit, parse_material_selection, parse_mesh_unit,
    project_summary_json, req_str, resolve_machine_for_session,
};

/// Returns the parent directory of a project file path, converting an empty parent
/// (for bare relative filenames like `"job.chip.toml"`) into `"."`.
fn project_dir_from_file(path: &Path) -> Option<PathBuf> {
    path.parent().map(|p| {
        if p.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            p.to_path_buf()
        }
    })
}

/// Ensures `project_file` has a non-empty parent directory before passing it to
/// [`portable_model_path`] (which calls `project_file.parent()` internally).
fn project_file_for_portable(project_file: &Path) -> PathBuf {
    if project_file
        .parent()
        .is_some_and(|p| p.as_os_str().is_empty())
    {
        Path::new(".").join(project_file)
    } else {
        project_file.to_path_buf()
    }
}

/// Computes a portable project-relative path for `asset_path` against `ctx.project_path`.
fn portable_path_for_session(ctx: &McpSessionContext, asset_path: &Path) -> String {
    let project_file = ctx.project_path.as_deref().map(project_file_for_portable);
    portable_model_path(project_file.as_deref(), asset_path)
}

/// Resolves an input asset path supplied to an MCP tool:
/// - Absolute paths are returned as-is.
/// - Relative paths are checked first against `ctx.project_dir` (when set), then against CWD
///   (canonicalized to an absolute path so later `project_save` can cleanly relativize it).
fn resolve_input_asset_path(ctx: &McpSessionContext, raw: &str) -> PathBuf {
    let p = PathBuf::from(raw);
    if p.is_absolute() {
        return p;
    }
    if let Some(dir) = ctx.project_dir.as_deref() {
        let candidate = dir.join(&p);
        if candidate.exists() {
            return std::fs::canonicalize(&candidate).unwrap_or(candidate);
        }
    }
    if p.exists() {
        return std::fs::canonicalize(&p)
            .unwrap_or_else(|_| std::env::current_dir().map(|cwd| cwd.join(&p)).unwrap_or(p));
    }
    p
}

fn dirs_match(a: &Path, b: &Path) -> bool {
    let a_abs = std::fs::canonicalize(a).unwrap_or_else(|_| a.to_path_buf());
    let b_abs = std::fs::canonicalize(b).unwrap_or_else(|_| b.to_path_buf());
    a_abs == b_abs
}

fn re_relativize_stored_path(
    stored: &str,
    old_project_dir: Option<&Path>,
    dest_project_file: &Path,
    dest_dir: &Path,
) -> Option<String> {
    if stored.trim().is_empty() || is_builtin_asset_uri(stored) {
        return None;
    }
    let cur = Path::new(stored);
    if cur.is_absolute() {
        return Some(portable_model_path(Some(dest_project_file), cur));
    }
    let old_dir = old_project_dir?;
    if dirs_match(old_dir, dest_dir) {
        return None;
    }
    let abs_source = resolve_model_path(Some(old_dir), stored);
    let abs_source = if abs_source.is_relative() {
        std::fs::canonicalize(&abs_source).unwrap_or_else(|_| {
            std::env::current_dir()
                .map(|cwd| cwd.join(&abs_source))
                .unwrap_or(abs_source)
        })
    } else {
        abs_source
    };
    Some(portable_model_path(Some(dest_project_file), &abs_source))
}

/// Rewrites absolute (or cross-directory relative) model, sketch vector asset, and custom font
/// paths into portable paths relative to `dest_project_file`'s directory prior to saving.
fn normalize_project_paths_for_save(
    project: &mut ProjectDocument,
    old_project_dir: Option<&Path>,
    dest_project_file: &Path,
) {
    let dest_for_portable = project_file_for_portable(dest_project_file);
    let dest_dir = dest_for_portable
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    for entry in &mut project.models {
        if let Some(updated) =
            re_relativize_stored_path(&entry.path, old_project_dir, &dest_for_portable, dest_dir)
        {
            entry.path = updated;
        }
    }
    for sk in &mut project.sketches {
        if let Some(asset) = &mut sk.source_asset
            && let Some(updated) = re_relativize_stored_path(
                &asset.path,
                old_project_dir,
                &dest_for_portable,
                dest_dir,
            )
        {
            asset.path = updated;
        }
        for ent in &mut sk.entities {
            if let SketchEntity::Text(txt) = &mut ent.entity
                && let SketchFontSource::CustomFile { path, .. } = &mut txt.font
                && let Some(updated) =
                    re_relativize_stored_path(path, old_project_dir, &dest_for_portable, dest_dir)
            {
                *path = updated;
            }
        }
    }
}

pub(crate) fn tool_project_new(
    project: &mut ProjectDocument,
    assets: &mut LoadedCadAssets,
    cache: &mut ToolpathCache,
    ctx: &mut McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let units = match arg_str(args, "units") {
        Some(u) => parse_display_unit(u)?,
        None => chip_math::DisplayUnit::Millimeter,
    };
    let output_path = arg_str(args, "output_path").map(PathBuf::from);
    let name = arg_str(args, "name")
        .map(ToOwned::to_owned)
        .or_else(|| {
            output_path
                .as_ref()
                .and_then(|p| p.file_stem())
                .and_then(|s| s.to_str())
                .map(ToOwned::to_owned)
        })
        .unwrap_or_else(|| "Untitled Job".to_string());

    let pure_2d = arg_bool(args, "pure_2d").unwrap_or(false);
    let stock_x = arg_f64(args, "stock_x");
    let stock_y = arg_f64(args, "stock_y");
    let stock_z = arg_f64(args, "stock_z").unwrap_or(12.0);

    let machine_def = if let Some(mid) = arg_str(args, "machine") {
        Some(resolve_machine_for_session(project, ctx, Some(mid))?)
    } else {
        None
    };

    let starter_tools = machine_def
        .as_ref()
        .map(|m| m.tools.clone())
        .unwrap_or_else(|| default_starter_tool_library().tools);

    let mut new_proj = if pure_2d {
        ProjectDocument::new_pure_2d_sheet(name, stock_z, units, &starter_tools)
    } else {
        let mut p = ProjectDocument::new(name);
        p.display_units = units;
        for t in &starter_tools {
            p.ensure_tool_embedded(t);
        }
        p
    };

    if let Some(m) = &machine_def {
        new_proj.machine_id = Some(m.id.clone());
        for s in &mut new_proj.setups {
            s.post_profile = m.default_post_profile.clone();
        }
    }

    if let Some(mat_raw) = arg_str(args, "material") {
        new_proj.workpiece_material = Some(parse_material_selection(mat_raw));
    }

    if let (Some(sx), Some(sy)) = (stock_x, stock_y) {
        if sx <= 0.0 || sy <= 0.0 || stock_z <= 0.0 {
            return Err("stock dimensions must be positive".to_string());
        }
        if let Some(s) = new_proj.setups.first_mut() {
            s.stock = StockConfig::FixedBox {
                width_x: ParamLength::from_mm(sx),
                depth_y: ParamLength::from_mm(sy),
                height_z: ParamLength::from_mm(stock_z),
                xy_align: FixedBoxXyAlign::CenterXy,
                z_align: FixedBoxZAlign::CenterZ,
            };
            s.wcs.origin = WcsOriginMode::StockBoxPoint {
                anchor: BoxAnchor27::TOP_FRONT_LEFT,
            };
        }
    }

    *project = new_proj;
    *assets = LoadedCadAssets::default();
    *cache = ToolpathCache::new(256);

    if let Some(out) = output_path {
        if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create directory {}: {e}", parent.display()))?;
        }
        project
            .save_to_path(&out)
            .map_err(|e| format!("failed to save project '{}': {e}", out.display()))?;
        ctx.project_dir = project_dir_from_file(&out);
        ctx.project_path = Some(out);
    } else {
        ctx.project_path = None;
        ctx.project_dir = None;
    }

    Ok(project_summary_json(project, ctx))
}

pub(crate) fn tool_project_open(
    project: &mut ProjectDocument,
    assets: &mut LoadedCadAssets,
    cache: &mut ToolpathCache,
    ctx: &mut McpSessionContext,
    temp_guard: &mut Option<TempExtractGuard>,
    args: &Value,
) -> Result<Value, String> {
    let path = PathBuf::from(req_str(args, "path")?);
    let loaded = chip_project::load_project_or_chipz(&path)
        .map_err(|e| format!("failed to open '{}': {e}", path.display()))?;
    let dir = loaded.dir.map(|d| {
        if d.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            d
        }
    });
    let cad_load_warning = match assets.reload_for_project(&loaded.proj, dir.as_deref()) {
        Ok(()) => None,
        Err(warn) => {
            *assets = LoadedCadAssets::default();
            Some(warn)
        }
    };
    *project = loaded.proj;
    *cache = ToolpathCache::new(256);
    ctx.project_path = Some(path);
    ctx.project_dir = dir;
    *temp_guard = loaded._guard;
    let mut summary = project_summary_json(project, ctx);
    if let Some(warn) = cad_load_warning
        && let Some(obj) = summary.as_object_mut()
    {
        obj.insert("cad_load_warning".to_string(), json!(warn));
    }
    Ok(summary)
}

pub(crate) fn tool_project_save(
    project: &mut ProjectDocument,
    ctx: &mut McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let dest = arg_str(args, "output_path")
        .map(PathBuf::from)
        .or_else(|| ctx.project_path.clone())
        .ok_or_else(|| {
            "no project_path is set; pass 'output_path' to save a new .chip.toml file".to_string()
        })?;
    if let Some(parent) = dest.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create directory {}: {e}", parent.display()))?;
    }
    let mut to_save = project.clone();
    to_save.schema_version = ProjectDocument::CURRENT_SCHEMA_VERSION;
    normalize_project_paths_for_save(&mut to_save, ctx.project_dir.as_deref(), &dest);
    to_save
        .save_to_path(&dest)
        .map_err(|e| format!("failed to save '{}': {e}", dest.display()))?;
    *project = to_save;
    ctx.project_path = Some(dest.clone());
    ctx.project_dir = project_dir_from_file(&dest);
    Ok(json!({
        "saved": true,
        "path": dest.display().to_string(),
        "schema_version": project.schema_version,
        "project_name": project.project_name,
    }))
}

pub(crate) fn tool_project_info(
    project: &ProjectDocument,
    ctx: &McpSessionContext,
) -> Result<Value, String> {
    Ok(project_summary_json(project, ctx))
}

pub(crate) fn tool_project_set_properties(
    project: &mut ProjectDocument,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    if let Some(name) = arg_str(args, "name") {
        project.project_name = name.to_string();
    }
    if let Some(units_raw) = arg_str(args, "units") {
        project.display_units = parse_display_unit(units_raw)?;
    }
    if let Some(machine_raw) = arg_str(args, "machine") {
        let machine = resolve_machine_for_session(project, ctx, Some(machine_raw))?;
        project.machine_id = Some(machine.id.clone());
        if arg_bool(args, "sync_setups").unwrap_or(false) {
            for setup in &mut project.setups {
                setup.post_profile = machine.default_post_profile.clone();
            }
        }
    }
    if let Some(mat_raw) = arg_str(args, "material") {
        project.workpiece_material = Some(parse_material_selection(mat_raw));
    }
    let updated_ops = if arg_bool(args, "apply_presets").unwrap_or(false) {
        project.apply_matching_presets_for_material()
    } else {
        0
    };
    Ok(json!({
        "updated_preset_ops": updated_ops,
        "project": project_summary_json(project, ctx),
    }))
}

pub(crate) fn tool_project_swap_machine(
    project: &mut ProjectDocument,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let target_id = req_str(args, "machine")?;
    let target = resolve_machine_for_session(project, ctx, Some(target_id))?;
    let sync_setups = arg_bool(args, "sync_setups").unwrap_or(true);
    let prune_unused = arg_bool(args, "prune_unused").unwrap_or(false);
    let dry_run = arg_bool(args, "dry_run").unwrap_or(false);

    let plan = project.plan_machine_tool_swap(&target);
    if dry_run {
        return Ok(json!({
            "dry_run": true,
            "target_machine_id": target.id,
            "target_machine_name": target.name,
            "plan": format!("{plan:?}"),
        }));
    }

    let choices: std::collections::BTreeMap<chip_tools::ToolId, chip_project::ToolSwapChoice> =
        plan.entries
            .iter()
            .map(|e| (e.current_tool.id.clone(), e.suggested.clone()))
            .collect();
    let summary = project.apply_machine_tool_swap(&target, sync_setups, &choices, prune_unused);
    Ok(json!({
        "dry_run": false,
        "target_machine_id": target.id,
        "target_machine_name": target.name,
        "summary": format!("{summary:?}"),
    }))
}

pub(crate) fn tool_project_models(
    project: &mut ProjectDocument,
    assets: &mut LoadedCadAssets,
    cache: &mut ToolpathCache,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let action = req_str(args, "action")?;
    match action {
        "list" => {
            let models_detail: Vec<Value> = project
                .models
                .iter()
                .map(|m| {
                    let doc_opt = if m.role.is_part() {
                        assets.part_cads.get(&m.id)
                    } else {
                        assets.fixture_cads.get(&m.id)
                    };
                    let bodies: Vec<Value> = doc_opt.map(summarize_cad_bodies).unwrap_or_default();
                    json!({
                        "id": m.id,
                        "path": m.path,
                        "role": m.role,
                        "sha256": m.sha256,
                        "unit_override": m.unit_override,
                        "transform": m.transform,
                        "solid_bodies": doc_opt.map_or(0, |d| d.bodies.len()),
                        "mesh_bodies": doc_opt.map_or(0, |d| d.meshes.len()),
                        "bodies": bodies,
                    })
                })
                .collect();
            let primary = assets.primary_cad();
            Ok(json!({
                "models": models_detail,
                "primary_loaded_bodies": primary.bodies.len(),
                "primary_loaded_faces": primary.faces.len(),
            }))
        }
        "add" => {
            let path = resolve_input_asset_path(ctx, req_str(args, "path")?);
            let bytes = std::fs::read(&path)
                .map_err(|e| format!("failed to read model '{}': {e}", path.display()))?;
            let sha256 = compute_sha256_hex(&bytes);
            let role = match arg_str(args, "role").unwrap_or("part") {
                "fixture" => ModelRole::Fixture,
                "part" => ModelRole::Part,
                other => {
                    return Err(format!(
                        "invalid role '{other}'; expected 'part' or 'fixture'"
                    ));
                }
            };
            let unit_override = match arg_str(args, "unit_override") {
                Some(u) => Some(parse_mesh_unit(u)?),
                None => None,
            };
            let id = arg_str(args, "model_id")
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("model_{}", project.models.len() + 1));
            let stored_path = portable_path_for_session(ctx, &path);
            let doc = load_model_bytes_cad_doc(&path.display().to_string(), &bytes, unit_override)
                .map_err(|e| format!("failed to load CAD/mesh '{}': {e}", path.display()))?;
            let bodies_summary = summarize_cad_bodies(&doc);
            let mut entry = if role.is_fixture() {
                ModelEntry::new_fixture(id.clone(), stored_path, sha256)
            } else {
                ModelEntry::new(id.clone(), stored_path, sha256)
            };
            entry.unit_override = unit_override;
            project.models.push(entry.clone());
            if role.is_part() {
                assets.set_part(id.clone(), doc);
                *cache = ToolpathCache::new(256);
            } else {
                assets.fixture_cads.insert(id.clone(), doc);
            }
            Ok(json!({ "added": entry, "bodies": bodies_summary }))
        }
        "remove" => {
            let id = req_str(args, "model_id")?;
            let before = project.models.len();
            project.models.retain(|m| !m.id.eq_ignore_ascii_case(id));
            if project.models.len() == before {
                return Err(format!("model '{id}' not found in project"));
            }
            for setup in &mut project.setups {
                setup
                    .part_placements
                    .retain(|p| !p.model_id.eq_ignore_ascii_case(id));
                for op in &mut setup.operations {
                    op.mark_dirty();
                }
            }
            assets.fixture_cads.remove(id);
            assets.remove_part(id);
            assets.reload_for_project(project, ctx.project_dir.as_deref())?;
            *cache = ToolpathCache::new(256);
            Ok(json!({ "removed_model_id": id, "remaining_models": project.models.len() }))
        }
        "transform" => {
            let model_idx = if let Some(id) = arg_str(args, "model_id") {
                project
                    .models
                    .iter()
                    .position(|m| m.id.eq_ignore_ascii_case(id))
                    .ok_or_else(|| format!("model '{id}' not found"))?
            } else if !project.models.is_empty() {
                0
            } else {
                return Err("project has no models to transform".to_string());
            };
            let mut xform = if arg_bool(args, "reset").unwrap_or(false) {
                ModelTransform::IDENTITY
            } else {
                project.models[model_idx].transform
            };
            if let Some(rot) = arg_vec3(args, "rot_xyz_deg")? {
                xform.rotate_deg = rot;
            }
            if let Some(tr) = arg_vec3(args, "translate_mm")? {
                xform.translate_mm = tr;
            }
            if let Some(scale) = arg_f64(args, "scale") {
                xform.scale = [scale, scale, scale];
            }
            if let Some(scale_xyz) = arg_vec3(args, "scale_xyz")? {
                xform.scale = scale_xyz;
            }
            if let Some(mirror_x) = arg_bool(args, "mirror_x") {
                xform.mirror_x = mirror_x;
            }
            xform
                .validate()
                .map_err(|e| format!("invalid model transform: {e}"))?;
            project.apply_model_transform(model_idx, xform);
            assets.reload_for_project(project, ctx.project_dir.as_deref())?;
            *cache = ToolpathCache::new(256);
            Ok(json!({
                "model_id": project.models[model_idx].id,
                "transform": xform,
            }))
        }
        "reload" => {
            let part_idx = if let Some(mid) = arg_str(args, "model_id") {
                project
                    .models
                    .iter()
                    .position(|m| m.id.eq_ignore_ascii_case(mid))
                    .ok_or_else(|| format!("model '{mid}' not found in project"))?
            } else {
                project
                    .models
                    .iter()
                    .position(|m| m.role.is_part())
                    .ok_or_else(|| "project has no primary part model to reload".to_string())?
            };
            let target_model_id = project.models[part_idx].id.clone();
            let target_is_part = project.models[part_idx].role.is_part();
            let existing_xf = project.models[part_idx].transform;
            let (reloaded_display, source_name, bytes, stored) = if let Some(p) =
                arg_str(args, "path")
            {
                let path = resolve_input_asset_path(ctx, p);
                let raw = std::fs::read(&path)
                    .map_err(|e| format!("failed to read '{}': {e}", path.display()))?;
                let disp = path.display().to_string();
                let st = portable_path_for_session(ctx, &path);
                (disp.clone(), disp, raw, st)
            } else if is_builtin_asset_uri(&project.models[part_idx].path) {
                let uri = project.models[part_idx].path.clone();
                let raw = read_project_asset_bytes(ctx.project_dir.as_deref(), &uri)?;
                let fname = builtin_sample_asset_filename(&uri)
                    .unwrap_or("model.step")
                    .to_string();
                (uri.clone(), fname, raw, uri)
            } else {
                let path =
                    resolve_model_path(ctx.project_dir.as_deref(), &project.models[part_idx].path);
                let raw = std::fs::read(&path)
                    .map_err(|e| format!("failed to read '{}': {e}", path.display()))?;
                let disp = path.display().to_string();
                let st = portable_path_for_session(ctx, &path);
                (disp.clone(), disp, raw, st)
            };
            let new_sha = compute_sha256_hex(&bytes);
            let raw_doc = load_model_bytes_cad_doc(
                &source_name,
                &bytes,
                project.models[part_idx].unit_override,
            )
            .map_err(|e| format!("failed to load revised model '{reloaded_display}': {e}"))?;
            let new_doc = if existing_xf.is_identity() {
                raw_doc
            } else {
                raw_doc.transformed(&existing_xf)
            };
            let allow_needs_repick = arg_bool(args, "allow_needs_repick").unwrap_or(false);
            let topo = TopologyGraph::build(&new_doc);
            let mut working_project = project.clone();
            let report = rebind_project_to_reloaded_cad(
                &mut working_project,
                part_idx,
                &new_doc,
                &topo,
                &new_sha,
                Some(stored.clone()),
            );
            if report.needs_repick_count > 0 && !allow_needs_repick {
                return Err(format!(
                    "reload blocked: {} operation(s) require geometry re-picking (pass allow_needs_repick=true to inspect partial rebinding)",
                    report.needs_repick_count
                ));
            }
            *project = working_project;
            if target_is_part {
                assets.set_part(target_model_id.clone(), new_doc);
            } else {
                assets.fixture_cads.insert(target_model_id.clone(), new_doc);
            }
            *cache = ToolpathCache::new(256);
            Ok(json!({
                "model_id": target_model_id,
                "reloaded_path": reloaded_display,
                "stored_path": stored,
                "rebound_dirty_count": report.rebound_dirty_count,
                "needs_repick_count": report.needs_repick_count,
                "operation_outcomes": report.operation_outcomes,
                "setup_wcs_warnings": report.setup_wcs_warnings,
            }))
        }
        other => Err(format!(
            "unsupported project_models action '{other}'; expected list, add, remove, transform, or reload"
        )),
    }
}

pub(crate) fn tool_cad_inspect(
    project: &ProjectDocument,
    assets: &LoadedCadAssets,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    if let Some(raw_path) = arg_str(args, "path") {
        let path = resolve_input_asset_path(ctx, raw_path);
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if ext == "dxf" {
            let rep = import_dxf_path(&path, DxfImportOptions::default())
                .map_err(|e| format!("failed to inspect DXF '{}': {e}", path.display()))?;
            let aabb = rep.sketch.exact_aabb();
            return Ok(json!({
                "format": "dxf",
                "path": path.display().to_string(),
                "entity_count": rep.sketch.entities.len(),
                "region_count": rep.sketch.regions.len(),
                "aabb_min_mm": [aabb.min.x, aabb.min.y],
                "aabb_max_mm": [aabb.max.x, aabb.max.y],
                "size_mm": [aabb.size().x, aabb.size().y],
            }));
        }
        if ext == "svg" {
            let rep = import_svg_path(&path, SvgImportOptions::default())
                .map_err(|e| format!("failed to inspect SVG '{}': {e}", path.display()))?;
            let aabb = rep.sketch.exact_aabb();
            return Ok(json!({
                "format": "svg",
                "path": path.display().to_string(),
                "canvas_size_mm": [rep.canvas_size_mm.x, rep.canvas_size_mm.y],
                "entity_count": rep.sketch.entities.len(),
                "region_count": rep.sketch.regions.len(),
                "aabb_min_mm": [aabb.min.x, aabb.min.y],
                "aabb_max_mm": [aabb.max.x, aabb.max.y],
            }));
        }
        let unit_override = match arg_str(args, "unit_override") {
            Some(u) => Some(parse_mesh_unit(u)?),
            None => None,
        };
        let bytes = std::fs::read(&path)
            .map_err(|e| format!("failed to read '{}': {e}", path.display()))?;
        let doc = load_model_bytes_cad_doc(&path.display().to_string(), &bytes, unit_override)
            .map_err(|e| format!("failed to inspect CAD/mesh '{}': {e}", path.display()))?;
        return Ok(summarize_cad_doc(&path.display().to_string(), &doc));
    }

    if let Some(mid) = arg_str(args, "model_id") {
        let entry = project
            .models
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(mid))
            .ok_or_else(|| format!("model '{mid}' not found in project"))?;
        let doc = if entry.role.is_part() {
            assets.part_cads.get(&entry.id).ok_or_else(|| {
                format!("loaded CAD document missing for part model '{}'", entry.id)
            })?
        } else {
            assets.fixture_cads.get(&entry.id).ok_or_else(|| {
                format!(
                    "loaded CAD document missing for fixture model '{}'",
                    entry.id
                )
            })?
        };
        return Ok(summarize_cad_doc(&entry.path, doc));
    }

    let source = project
        .models
        .iter()
        .find(|m| m.role.is_part())
        .map(|m| m.path.clone())
        .unwrap_or_else(|| "(in-memory primary CAD)".to_string());
    Ok(summarize_cad_doc(&source, assets.primary_cad()))
}

fn summarize_cad_bodies(doc: &CadDocument) -> Vec<Value> {
    doc.bodies
        .iter()
        .enumerate()
        .map(|(body_index, body)| {
            let edge_count = doc.edges.iter().filter(|e| e.body_id == body.id).count();
            let sz = body.aabb_mm.size();
            json!({
                "body_index": body_index,
                "body_id": body.id.0,
                "name": body.name,
                "step_entity_id": body.step_entity_id,
                "occurrence_key": body.occurrence_key,
                "face_count": body.faces.len(),
                "edge_count": edge_count,
                "aabb_min_mm": [body.aabb_mm.min.x, body.aabb_mm.min.y, body.aabb_mm.min.z],
                "aabb_max_mm": [body.aabb_mm.max.x, body.aabb_mm.max.y, body.aabb_mm.max.z],
                "aabb_size_mm": [sz.x, sz.y, sz.z],
            })
        })
        .collect()
}

fn summarize_cad_doc(source: &str, doc: &CadDocument) -> Value {
    let aabb = doc.aabb_mm;
    let mut cyl_ids: Vec<FaceId> = Vec::new();
    let mut planar_faces = 0usize;
    let mut horizontal_planar_faces = 0usize;
    let mut vertical_planar_faces = 0usize;
    let mut internal_holes: Vec<Value> = Vec::new();
    let mut external_cylinders: Vec<Value> = Vec::new();
    for f in &doc.faces {
        match f.surface {
            SurfaceKind::Plane { normal, .. } => {
                planar_faces += 1;
                if normal.z.abs() >= 0.99 {
                    horizontal_planar_faces += 1;
                } else if normal.z.abs() <= 0.01 {
                    vertical_planar_faces += 1;
                }
            }
            SurfaceKind::Cylinder {
                axis_origin_mm,
                axis_dir,
                radius_mm,
                is_internal: true,
            } => {
                cyl_ids.push(f.id);
                internal_holes.push(json!({
                    "face_id": f.id.0,
                    "diameter_mm": radius_mm * 2.0,
                    "center_mm": [axis_origin_mm.x, axis_origin_mm.y, axis_origin_mm.z],
                    "axis": [axis_dir.x, axis_dir.y, axis_dir.z],
                }));
            }
            SurfaceKind::Cylinder {
                axis_origin_mm,
                axis_dir,
                radius_mm,
                is_internal: false,
            } => {
                external_cylinders.push(json!({
                    "face_id": f.id.0,
                    "diameter_mm": radius_mm * 2.0,
                    "center_mm": [axis_origin_mm.x, axis_origin_mm.y, axis_origin_mm.z],
                    "axis": [axis_dir.x, axis_dir.y, axis_dir.z],
                }));
            }
            _ => {}
        }
    }
    let holes = group_coaxial_holes(doc, &cyl_ids, chip_math::DVec3::Z);
    let line_edges = doc
        .edges
        .iter()
        .filter(|e| matches!(e.curve, CurveKind::Line { .. }))
        .count();
    let arc_edges = doc
        .edges
        .iter()
        .filter(|e| matches!(e.curve, CurveKind::CircleArc { .. }))
        .count();
    let tri_count: usize = doc.meshes.iter().map(|m| m.triangles.len()).sum();
    let bodies = summarize_cad_bodies(doc);

    json!({
        "source": source,
        "body_count": doc.bodies.len(),
        "bodies": bodies,
        "face_count": doc.faces.len(),
        "loop_count": doc.loops.len(),
        "edge_count": doc.edges.len(),
        "line_edge_count": line_edges,
        "arc_edge_count": arc_edges,
        "planar_face_count": planar_faces,
        "horizontal_planar_face_count": horizontal_planar_faces,
        "vertical_planar_face_count": vertical_planar_faces,
        "cylindrical_face_count": internal_holes.len() + external_cylinders.len(),
        "internal_hole_face_count": internal_holes.len(),
        "external_cylinder_face_count": external_cylinders.len(),
        "logical_hole_count": holes.len(),
        "internal_holes": internal_holes,
        "external_cylinders": external_cylinders,
        "triangle_mesh_count": doc.meshes.len(),
        "triangle_count": tri_count,
        "aabb_min_mm": [aabb.min.x, aabb.min.y, aabb.min.z],
        "aabb_max_mm": [aabb.max.x, aabb.max.y, aabb.max.z],
        "size_mm": [aabb.size().x, aabb.size().y, aabb.size().z],
    })
}

pub(crate) fn tool_cad_import_mesh(
    project: &mut ProjectDocument,
    assets: &mut LoadedCadAssets,
    cache: &mut ToolpathCache,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let path = resolve_input_asset_path(ctx, req_str(args, "path")?);
    let unit_override = match arg_str(args, "unit_override") {
        Some(u) => Some(parse_mesh_unit(u)?),
        None => None,
    };
    let bytes = std::fs::read(&path)
        .map_err(|e| format!("failed to read mesh '{}': {e}", path.display()))?;
    let sha = compute_sha256_hex(&bytes);
    let doc = load_model_bytes_cad_doc(&path.display().to_string(), &bytes, unit_override)
        .map_err(|e| format!("failed to import mesh '{}': {e}", path.display()))?;

    let mut entry = ModelEntry::new("model_1", portable_path_for_session(ctx, &path), sha);
    entry.unit_override = unit_override;

    let model_id = if arg_bool(args, "replace_project").unwrap_or(true) {
        let name = arg_str(args, "name")
            .map(ToOwned::to_owned)
            .or_else(|| {
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .map(ToOwned::to_owned)
            })
            .unwrap_or_else(|| "Imported Mesh Job".to_string());
        let tools = default_starter_tool_library().tools;
        let mid = entry.id.clone();
        *project = ProjectDocument::new_from_mesh(name, entry, &tools);
        *assets = LoadedCadAssets::default();
        mid
    } else {
        entry.id = format!("model_{}", project.models.len() + 1);
        let mid = entry.id.clone();
        project.models.push(entry);
        mid
    };
    assets.set_part(model_id.clone(), doc);
    *cache = ToolpathCache::new(256);
    let imported_doc = assets
        .part_cads
        .get(&model_id)
        .unwrap_or_else(|| assets.primary_cad());
    Ok(json!({
        "imported": summarize_cad_doc(&path.display().to_string(), imported_doc),
        "project": project_summary_json(project, ctx),
    }))
}

pub(crate) fn tool_cad_import_2d(
    project: &mut ProjectDocument,
    assets: &mut LoadedCadAssets,
    cache: &mut ToolpathCache,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let path = resolve_input_asset_path(ctx, req_str(args, "path")?);
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let thickness = arg_f64(args, "sheet_thickness_mm").unwrap_or(12.0).max(0.5);
    let units_override = match arg_str(args, "units") {
        Some("in") => VectorImportUnits::Inches,
        Some("mm") => VectorImportUnits::Millimeters,
        Some("cm") => VectorImportUnits::Centimeters,
        Some("auto_in") => VectorImportUnits::AutoDetect {
            fallback: chip_math::DisplayUnit::Inch,
        },
        Some("auto") | None => VectorImportUnits::AutoDetect {
            fallback: chip_math::DisplayUnit::Millimeter,
        },
        Some(other) => {
            return Err(format!(
                "invalid units '{other}'; expected 'mm', 'in', 'cm', 'auto', or 'auto_in'"
            ));
        }
    };
    let join_tol_mm = arg_f64(args, "join_tol_mm");
    let svg_dpi = arg_f64(args, "svg_dpi");
    let stored_path = portable_path_for_session(ctx, &path);

    let mut available_layers: Option<Vec<String>> = None;
    let mut detected_dxf_units: Option<String> = None;
    let mut unit_scale_to_mm: Option<f64> = None;
    let mut canvas_size_mm: Option<[f64; 2]> = None;
    let mut scale_description: Option<String> = None;

    let mut sketch = match ext.as_str() {
        "dxf" => {
            let mut opts = DxfImportOptions {
                source_path: Some(stored_path),
                units: units_override,
                ..DxfImportOptions::default()
            };
            if let Some(jt) = join_tol_mm {
                if !jt.is_finite() || jt < 0.0 {
                    return Err("join_tol_mm must be finite and >= 0".to_string());
                }
                opts.join_tolerance_mm = jt;
            }
            let rep = import_dxf_path(&path, opts)
                .map_err(|e| format!("failed to import DXF '{}': {e}", path.display()))?;
            available_layers = Some(rep.available_layers);
            detected_dxf_units = Some(rep.detected_dxf_units);
            unit_scale_to_mm = Some(rep.unit_scale_to_mm);
            rep.sketch
        }
        "svg" => {
            let svg_units = match arg_str(args, "units") {
                Some("in") => Some(VectorImportUnits::Inches),
                Some("mm") => Some(VectorImportUnits::Millimeters),
                Some("cm") => Some(VectorImportUnits::Centimeters),
                _ => None,
            };
            let mut opts = SvgImportOptions {
                source_path: Some(stored_path),
                units_override: svg_units,
                ..SvgImportOptions::default()
            };
            if let Some(dpi) = svg_dpi {
                if !dpi.is_finite() || dpi <= 0.0 {
                    return Err("svg_dpi must be finite and > 0".to_string());
                }
                opts.svg_dpi = dpi;
            }
            if let Some(jt) = join_tol_mm {
                if !jt.is_finite() || jt < 0.0 {
                    return Err("join_tol_mm must be finite and >= 0".to_string());
                }
                opts.join_tolerance_mm = jt;
            }
            let rep = import_svg_path(&path, opts)
                .map_err(|e| format!("failed to import SVG '{}': {e}", path.display()))?;
            canvas_size_mm = Some([rep.canvas_size_mm.x, rep.canvas_size_mm.y]);
            scale_description = Some(rep.scale_description);
            rep.sketch
        }
        _ => {
            return Err(format!(
                "unsupported 2D vector extension '.{ext}'; expected .dxf or .svg"
            ));
        }
    };

    if arg_bool(args, "new_project").unwrap_or(false) {
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Imported 2D Sheet");
        let tools = default_starter_tool_library().tools;
        *project = ProjectDocument::new_pure_2d_sheet(
            name,
            thickness,
            chip_math::DisplayUnit::Millimeter,
            &tools,
        );
        *assets = LoadedCadAssets::default();
        *cache = ToolpathCache::new(256);
    }

    let setup_idx = find_setup_index(project, arg_str(args, "setup"))?;
    let setup_id = project.setups[setup_idx].id.clone();
    sketch.id = format!("sketch_{}", project.sketches.len() + 1);
    if let Some(sname) = arg_str(args, "sketch_name") {
        sketch.name = sname.to_string();
    }
    sketch.anchor = SketchAnchor::SetupXy {
        setup_id,
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sketch.cut_depth_default = ParamLength::from_mm(thickness);

    let scale_opt = arg_f64(args, "scale");
    let fit_w_opt = arg_f64(args, "fit_width_mm");
    let fit_h_opt = arg_f64(args, "fit_height_mm");
    let center_origin = arg_bool(args, "center_origin").unwrap_or(false);
    let rotation_deg = arg_f64(args, "rotation_deg").unwrap_or(0.0);
    if scale_opt.is_some()
        || fit_w_opt.is_some()
        || fit_h_opt.is_some()
        || center_origin
        || rotation_deg.abs() > 1e-9
    {
        let s = scale_opt.unwrap_or(1.0);
        let xform = SketchTransform2D {
            scale_xy: (s, s),
            fit_width_mm: fit_w_opt,
            fit_height_mm: fit_h_opt,
            rotation_deg,
            translate_mm: (0.0, 0.0),
            center_at_origin: center_origin,
            anchor: SketchTransformAnchor::GroupCenter,
        };
        sketch
            .transform_entities(&xform, None)
            .map_err(|e| format!("failed to transform imported 2D drawing: {e}"))?;
    }

    let bbox_json = bbox_2d_to_json(sketch.bounding_box_2d());
    let source_path = sketch.source_asset.as_ref().map(|a| a.path.clone());
    let mut summary = json!({
        "sketch_id": sketch.id,
        "sketch_name": sketch.name,
        "source_path": source_path,
        "entity_count": sketch.entities.len(),
        "region_count": sketch.regions.len(),
        "bounding_box_2d": bbox_json,
    });
    if let Some(map) = summary.as_object_mut() {
        if let Some(layers) = available_layers {
            map.insert("available_layers".to_string(), json!(layers));
        }
        if let Some(det) = detected_dxf_units {
            map.insert("detected_dxf_units".to_string(), json!(det));
        }
        if let Some(scale) = unit_scale_to_mm {
            map.insert("unit_scale_to_mm".to_string(), json!(scale));
        }
        if let Some(cs) = canvas_size_mm {
            map.insert("canvas_size_mm".to_string(), json!(cs));
        }
        if let Some(sd) = scale_description {
            map.insert("scale_description".to_string(), json!(sd));
        }
    }
    project.sketches.push(sketch);
    Ok(summary)
}

pub(crate) fn tool_measure(
    project: &ProjectDocument,
    assets: &LoadedCadAssets,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let mode = arg_str(args, "mode").unwrap_or("entities");
    let (doc_owned, wcs_frame) = if let Some(path_str) = arg_str(args, "path") {
        let path = resolve_input_asset_path(ctx, path_str);
        let bytes = std::fs::read(&path)
            .map_err(|e| format!("failed to read '{}': {e}", path.display()))?;
        let d = load_model_bytes_cad_doc(&path.display().to_string(), &bytes, None)
            .map_err(|e| format!("failed to load '{}': {e}", path.display()))?;
        (Some(d), RigidFrame3::IDENTITY)
    } else if !project.setups.is_empty() {
        let si = find_setup_index(project, arg_str(args, "setup"))?;
        let composed = assets.composed_setup_cad(project, si)?;
        let frame = project.setups[si]
            .resolve_with_sketches(&composed, &project.sketches, project.display_units)
            .map(|r| r.frame)
            .unwrap_or(RigidFrame3::IDENTITY);
        (Some(composed), frame)
    } else {
        (None, RigidFrame3::IDENTITY)
    };
    let doc: &CadDocument = doc_owned.as_ref().unwrap_or_else(|| assets.primary_cad());
    let topo = TopologyGraph::build(doc);

    match mode {
        "entities" => {
            let line_edges = doc
                .edges
                .iter()
                .filter(|e| matches!(e.curve, CurveKind::Line { .. }))
                .count();
            let arc_edges = doc
                .edges
                .iter()
                .filter(|e| matches!(e.curve, CurveKind::CircleArc { .. }))
                .count();
            let faces: Vec<Value> = doc
                .faces
                .iter()
                .map(|f| {
                    let c_wcs = wcs_frame.world_to_local_point(f.signature.centroid_mm);
                    match f.surface {
                        SurfaceKind::Plane { normal, .. } => {
                            let n = wcs_frame.world_to_local_dir(normal);
                            json!({
                                "face_id": f.id.0,
                                "kind": "plane",
                                "area_mm2": f.area_mm2,
                                "centroid_wcs": [c_wcs.x, c_wcs.y, c_wcs.z],
                                "normal_wcs": [n.x, n.y, n.z],
                            })
                        }
                        SurfaceKind::Cylinder {
                            axis_dir,
                            radius_mm,
                            is_internal,
                            ..
                        } => {
                            let ax = wcs_frame.world_to_local_dir(axis_dir);
                            json!({
                                "face_id": f.id.0,
                                "kind": "cylinder",
                                "diameter_mm": radius_mm * 2.0,
                                "is_internal": is_internal,
                                "centroid_wcs": [c_wcs.x, c_wcs.y, c_wcs.z],
                                "axis_wcs": [ax.x, ax.y, ax.z],
                            })
                        }
                        _ => json!({
                            "face_id": f.id.0,
                            "kind": "other",
                            "area_mm2": f.area_mm2,
                            "centroid_wcs": [c_wcs.x, c_wcs.y, c_wcs.z],
                        }),
                    }
                })
                .collect();
            let cyl_ids: Vec<FaceId> = doc
                .faces
                .iter()
                .filter(|f| {
                    matches!(
                        f.surface,
                        SurfaceKind::Cylinder {
                            is_internal: true,
                            ..
                        }
                    )
                })
                .map(|f| f.id)
                .collect();
            let holes: Vec<Value> = group_coaxial_holes(doc, &cyl_ids, wcs_frame.z_axis)
                .into_iter()
                .map(|h| {
                    let c = wcs_frame.world_to_local_point(h.axis_origin_mm);
                    let ax = wcs_frame.world_to_local_dir(h.axis_dir);
                    json!({
                        "face_ids": h.faces.iter().map(|id| id.0).collect::<Vec<_>>(),
                        "representative_face_id": h.primary_face.0,
                        "diameter_mm": h.radius_mm * 2.0,
                        "depth_mm": (h.span.top_proj_mm - h.span.bottom_proj_mm).abs(),
                        "center_wcs": [c.x, c.y, c.z],
                        "axis_wcs": [ax.x, ax.y, ax.z],
                    })
                })
                .collect();
            Ok(json!({
                "face_count": doc.faces.len(),
                "edge_count": doc.edges.len(),
                "line_edge_count": line_edges,
                "arc_edge_count": arc_edges,
                "faces": faces,
                "logical_holes": holes,
            }))
        }
        "bore" => {
            let fid = arg_u32(args, "face_a")
                .ok_or_else(|| "mode='bore' requires integer 'face_a'".to_string())?;
            let centroid = doc
                .face(FaceId(fid))
                .map(|f| f.signature.centroid_mm)
                .ok_or_else(|| format!("face #{fid} not found"))?;
            let target = snap_brep_face_to_measure_target(
                doc,
                &topo,
                &wcs_frame,
                FaceId(fid),
                centroid,
                0.0,
            )
            .ok_or_else(|| format!("face #{fid} could not be resolved for measurement"))?;
            let res = measure_single(&target);
            let measurement = serde_json::to_value(&res).map_err(|e| e.to_string())?;
            Ok(json!({ "measurement": measurement, "face_id": fid }))
        }
        "bores" | "faces" => {
            let fa = arg_u32(args, "face_a")
                .ok_or_else(|| format!("mode='{mode}' requires integer 'face_a'"))?;
            let fb = arg_u32(args, "face_b")
                .ok_or_else(|| format!("mode='{mode}' requires integer 'face_b'"))?;
            let ca = doc
                .face(FaceId(fa))
                .map(|f| f.signature.centroid_mm)
                .ok_or_else(|| format!("face #{fa} not found"))?;
            let cb = doc
                .face(FaceId(fb))
                .map(|f| f.signature.centroid_mm)
                .ok_or_else(|| format!("face #{fb} not found"))?;
            let ta = snap_brep_face_to_measure_target(doc, &topo, &wcs_frame, FaceId(fa), ca, 0.0)
                .ok_or_else(|| format!("face #{fa} could not be resolved"))?;
            let tb = snap_brep_face_to_measure_target(doc, &topo, &wcs_frame, FaceId(fb), cb, 0.0)
                .ok_or_else(|| format!("face #{fb} could not be resolved"))?;
            let res = measure_pair(&ta, &tb);
            let measurement = serde_json::to_value(&res).map_err(|e| e.to_string())?;
            Ok(json!({
                "face_a": fa,
                "face_b": fb,
                "measurement": measurement,
            }))
        }
        other => Err(format!(
            "unsupported measure mode '{other}'; expected entities, bore, bores, or faces"
        )),
    }
}

pub(crate) fn tool_reach_analyze(
    project: &ProjectDocument,
    assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let setup_idx = find_setup_index(project, arg_str(args, "setup"))?;
    let setup = &project.setups[setup_idx];
    let composed_doc = assets.composed_setup_cad(project, setup_idx)?;
    let resolved = setup
        .resolve_with_sketches(&composed_doc, &project.sketches, project.display_units)
        .map_err(|e| format!("failed to resolve setup '{}': {e}", setup.name))?;

    let tool = if let Some(tf) = arg_str(args, "tool") {
        find_tool_by_filter(&project.tools, tf)
            .ok_or_else(|| format!("tool '{tf}' not found in project"))?
    } else if let Some(of) = arg_str(args, "op") {
        let op = setup
            .operations
            .iter()
            .find(|o| o.id.eq_ignore_ascii_case(of) || o.name.eq_ignore_ascii_case(of))
            .ok_or_else(|| format!("operation '{of}' not found in setup '{}'", setup.name))?;
        let tid = op
            .tool_id
            .as_ref()
            .ok_or_else(|| format!("operation '{}' has no tool assigned", op.name))?;
        project
            .tools
            .iter()
            .find(|t| &t.id == tid)
            .ok_or_else(|| format!("tool '{}' missing from project", tid.0))?
    } else {
        project
            .tools
            .first()
            .ok_or_else(|| "project has no tools to analyze".to_string())?
    };

    let result =
        analyze_machinability_reach(&composed_doc, &project.sketches, setup, &resolved, tool);
    let face_issues: Vec<Value> = result
        .highlight_faces
        .iter()
        .map(|h| {
            json!({
                "face_id": h.face_id.map(|f| f.0),
                "kind": reach_kind_slug(h.kind),
                "severity": reach_sev_slug(h.severity),
                "measured_value_mm": h.measured_value_mm,
                "limit_value_mm": h.limit_value_mm,
                "detail": h.detail,
            })
        })
        .collect();
    let edge_issues: Vec<Value> = result
        .highlight_edges
        .iter()
        .map(|h| {
            json!({
                "edge_id": h.edge_id.map(|e| e.0),
                "kind": reach_kind_slug(h.kind),
                "severity": reach_sev_slug(h.severity),
                "measured_value_mm": h.measured_value_mm,
                "limit_value_mm": h.limit_value_mm,
                "detail": h.detail,
            })
        })
        .collect();

    let total_issues = result.tight_corner_count
        + result.narrow_slot_count
        + result.flute_exceeded_count
        + result.stickout_exceeded_count;
    Ok(json!({
        "setup_id": setup.id,
        "tool_id": tool.id.0,
        "tool_name": tool.name,
        "tool_diameter_mm": result.tool_diameter_mm,
        "tool_flute_length_mm": result.tool_flute_length_mm,
        "tool_effective_reach_mm": result.tool_effective_reach_mm,
        "tool_stickout_length_mm": result.tool_stickout_length_mm,
        "min_internal_radius_mm": result.min_internal_radius_mm,
        "has_sharp_internal_corners": result.has_sharp_internal_corners,
        "max_feature_depth_mm": result.max_feature_depth_mm,
        "amber_count": result.amber_count,
        "crimson_count": result.crimson_count,
        "tight_corner_count": result.tight_corner_count,
        "narrow_slot_count": result.narrow_slot_count,
        "flute_exceeded_count": result.flute_exceeded_count,
        "stickout_exceeded_count": result.stickout_exceeded_count,
        "issue_counts": {
            "tight_corner": result.tight_corner_count,
            "narrow_slot_blocked": result.narrow_slot_count,
            "exceeds_flute_length": result.flute_exceeded_count,
            "exceeds_stickout": result.stickout_exceeded_count,
            "total": total_issues,
        },
        "has_critical_issues": result.crimson_count > 0,
        "face_issues": face_issues,
        "edge_issues": edge_issues,
    }))
}

fn reach_kind_slug(k: ReachIssueKind) -> &'static str {
    match k {
        ReachIssueKind::TightCorner => "tight_corner",
        ReachIssueKind::NarrowSlotBlocked => "narrow_slot_blocked",
        ReachIssueKind::ExceedsFluteLength => "exceeds_flute_length",
        ReachIssueKind::ExceedsStickout => "exceeds_stickout",
    }
}

fn reach_sev_slug(s: ReachSeverity) -> &'static str {
    match s {
        ReachSeverity::Warning => "warning",
        ReachSeverity::Critical => "critical",
    }
}

pub(crate) fn tool_sketch_list(project: &ProjectDocument) -> Result<Value, String> {
    let list: Vec<Value> = project
        .sketches
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "name": s.name,
                "entity_count": s.entities.len(),
                "region_count": s.regions.len(),
                "cut_depth_mm": s.cut_depth_default.value_mm,
                "anchor": s.anchor,
            })
        })
        .collect();
    Ok(json!({ "sketches": list }))
}

fn sketch_eval_context_for_setup(
    project: &ProjectDocument,
    assets: &LoadedCadAssets,
    setup_idx: usize,
) -> EvalContext {
    let composed = assets
        .composed_setup_cad(project, setup_idx)
        .unwrap_or_else(|_| assets.primary_cad().clone());
    if let Some(setup) = project.setups.get(setup_idx)
        && let Ok(resolved) =
            setup.resolve_with_sketches(&composed, &project.sketches, project.display_units)
    {
        return resolved.eval_context(project.display_units);
    }
    EvalContext::new(project.display_units)
}

fn sketch_eval_context_for_sketch(
    project: &ProjectDocument,
    assets: &LoadedCadAssets,
    sketch_idx: usize,
) -> EvalContext {
    let target_setup = project.sketches[sketch_idx].anchor.setup_id();
    let setup_idx = project
        .setups
        .iter()
        .position(|s| s.id == target_setup)
        .unwrap_or(0);
    sketch_eval_context_for_setup(project, assets, setup_idx)
}

fn finalize_sketch_mutation(
    project: &mut ProjectDocument,
    assets: &LoadedCadAssets,
    ctx: &McpSessionContext,
    sketch_idx: usize,
) -> String {
    let eval_ctx = sketch_eval_context_for_sketch(project, assets, sketch_idx);
    let custom_fonts = project.load_custom_fonts(ctx.project_dir.as_deref());
    let sk_id = project.sketches[sketch_idx].id.clone();
    project.sketches[sketch_idx].reevaluate(&eval_ctx);
    project.sketches[sketch_idx].rebuild_regions(Some(&custom_fonts));
    mark_sketch_dependent_ops_dirty(project, &sk_id);
    sk_id
}

fn bbox_2d_to_json(bbox: Option<chip_math::Aabb2>) -> Value {
    match bbox {
        Some(b) if b.is_valid() => json!({
            "min_x": b.min.x,
            "min_y": b.min.y,
            "max_x": b.max.x,
            "max_y": b.max.y,
            "width_mm": b.size().x,
            "height_mm": b.size().y,
        }),
        _ => Value::Null,
    }
}

pub(crate) fn tool_sketch_manage(
    project: &mut ProjectDocument,
    assets: &LoadedCadAssets,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let action = req_str(args, "action")?;
    let eval_ctx = if let Some(sk_sel) = arg_str(args, "sketch")
        && let Ok(si) = find_sketch_index(project, sk_sel)
    {
        sketch_eval_context_for_sketch(project, assets, si)
    } else if let Ok(setup_idx) = find_setup_index(project, arg_str(args, "setup")) {
        sketch_eval_context_for_setup(project, assets, setup_idx)
    } else {
        EvalContext::new(project.display_units)
    };
    let sub_layer_opt = arg_str(args, "sub_layer").map(ToOwned::to_owned);
    match action {
        "inspect" => {
            let si = find_sketch_index(project, req_str(args, "sketch")?)?;
            let custom_fonts = project.load_custom_fonts(ctx.project_dir.as_deref());
            let sk = &project.sketches[si];
            Ok(json!({
                "id": sk.id,
                "name": sk.name,
                "anchor": sk.anchor,
                "cut_depth_mm": sk.cut_depth_default.value_mm,
                "bounding_box_2d": bbox_2d_to_json(sk.bounding_box_2d_with_fonts(Some(&custom_fonts))),
                "entities": sk.entities.iter().map(|e| json!({
                    "id": e.id,
                    "name": e.name,
                    "sub_layer": e.sub_layer,
                    "is_construction": e.is_construction,
                })).collect::<Vec<_>>(),
                "regions": sk.regions.iter().map(|r| json!({
                    "id": r.id,
                    "island_count": r.islands_cw.len(),
                })).collect::<Vec<_>>(),
            }))
        }
        "transform" => {
            let si = find_sketch_index(project, req_str(args, "sketch")?)?;
            let base_scale = arg_f64(args, "scale").unwrap_or(1.0);
            let sx = arg_f64(args, "scale_x").unwrap_or(base_scale);
            let sy = arg_f64(args, "scale_y").unwrap_or(base_scale);
            let anchor = match arg_str(args, "anchor")
                .unwrap_or("group_center")
                .trim()
                .to_ascii_lowercase()
                .as_str()
            {
                "group_center" | "group-center" | "center" => SketchTransformAnchor::GroupCenter,
                "origin" | "wcs_origin" | "wcs-origin" => SketchTransformAnchor::Origin,
                other => {
                    return Err(format!(
                        "invalid anchor '{other}'; expected 'group_center' or 'origin'"
                    ));
                }
            };
            let xform = SketchTransform2D {
                scale_xy: (sx, sy),
                fit_width_mm: arg_f64(args, "fit_width_mm"),
                fit_height_mm: arg_f64(args, "fit_height_mm"),
                rotation_deg: arg_f64(args, "rotation_deg").unwrap_or(0.0),
                translate_mm: (
                    arg_f64(args, "dx_mm").unwrap_or(0.0),
                    arg_f64(args, "dy_mm").unwrap_or(0.0),
                ),
                center_at_origin: arg_bool(args, "center_origin").unwrap_or(false),
                anchor,
            };
            let custom_fonts = project.load_custom_fonts(ctx.project_dir.as_deref());
            let sk_id = project.sketches[si].id.clone();
            let bbox = project.sketches[si]
                .transform_entities(&xform, Some(&custom_fonts))
                .map_err(|e| format!("sketch transform failed: {e}"))?;
            let entity_count = project.sketches[si].entities.len();
            let region_count = project.sketches[si].regions.len();
            mark_sketch_dependent_ops_dirty(project, &sk_id);
            Ok(json!({
                "sketch_id": sk_id,
                "bounding_box_2d": bbox_2d_to_json(Some(bbox)),
                "entity_count": entity_count,
                "region_count": region_count,
            }))
        }
        "create" => {
            let setup_idx = find_setup_index(project, arg_str(args, "setup"))?;
            let setup_id = project.setups[setup_idx].id.clone();
            let id = arg_str(args, "id")
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("sketch_{}", project.sketches.len() + 1));
            let name = arg_str(args, "name")
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("Sketch {}", project.sketches.len() + 1));
            let mut sk = SketchLayer::new(id.clone(), name.clone(), setup_id.clone());
            if let Some(depth) = arg_param_length(args, "cut_depth_mm", &eval_ctx)? {
                sk.cut_depth_default = depth;
            }
            if let Some(z_off) = arg_param_length(args, "z_offset_mm", &eval_ctx)? {
                sk.anchor = SketchAnchor::SetupXy {
                    setup_id,
                    plane_ref: SketchPlaneRef::StockTop,
                    z_offset: z_off,
                };
            }
            project.sketches.push(sk);
            Ok(json!({ "created_sketch_id": id, "name": name }))
        }
        "add_rect" => {
            let si = find_sketch_index(project, req_str(args, "sketch")?)?;
            let width = arg_param_length(args, "width", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(50.0));
            let height = arg_param_length(args, "height", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(30.0));
            let x = arg_param_length(args, "x", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let y = arg_param_length(args, "y", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let cr = arg_param_length(args, "corner_radius", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let anchor = match arg_str(args, "anchor").unwrap_or("center") {
                "front_left" | "front-left" | "bottom_left" | "bottom-left" => {
                    RectAnchorMode::FrontLeft
                }
                _ => RectAnchorMode::Center,
            };
            let ent_id = arg_str(args, "id")
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("rect_{}", project.sketches[si].entities.len() + 1));
            let ent_name = arg_str(args, "name")
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| {
                    format!("Rectangle {}", project.sketches[si].entities.len() + 1)
                });
            project.sketches[si].entities.push(SketchEntityEntry {
                id: ent_id.clone(),
                name: ent_name,
                sub_layer: sub_layer_opt,
                is_construction: false,
                entity: SketchEntity::Rectangle {
                    anchor,
                    x,
                    y,
                    width,
                    height,
                    corner_radius: cr,
                    rotation_deg: 0.0,
                },
            });
            let sk_id = finalize_sketch_mutation(project, assets, ctx, si);
            Ok(json!({
                "sketch_id": sk_id,
                "entity_id": ent_id,
                "region_count": project.sketches[si].regions.len(),
            }))
        }
        "add_circle" => {
            let si = find_sketch_index(project, req_str(args, "sketch")?)?;
            let x = arg_param_length(args, "x", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let y = arg_param_length(args, "y", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let diameter = arg_param_length(args, "diameter", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(10.0));
            let ent_id = arg_str(args, "id")
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("circle_{}", project.sketches[si].entities.len() + 1));
            let ent_name = arg_str(args, "name")
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("Circle {}", project.sketches[si].entities.len() + 1));
            project.sketches[si].entities.push(SketchEntityEntry {
                id: ent_id.clone(),
                name: ent_name,
                sub_layer: sub_layer_opt,
                is_construction: false,
                entity: SketchEntity::new_circle(x, y, diameter),
            });
            let sk_id = finalize_sketch_mutation(project, assets, ctx, si);
            Ok(json!({ "sketch_id": sk_id, "entity_id": ent_id }))
        }
        "add_slot" => {
            let si = find_sketch_index(project, req_str(args, "sketch")?)?;
            let x = arg_param_length(args, "x", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let y = arg_param_length(args, "y", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let length = arg_param_length(args, "length", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(24.0));
            let width = arg_param_length(args, "width", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(8.0));
            let ent_id = arg_str(args, "id")
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("slot_{}", project.sketches[si].entities.len() + 1));
            project.sketches[si].entities.push(SketchEntityEntry {
                id: ent_id.clone(),
                name: arg_str(args, "name").unwrap_or("Slot").to_string(),
                sub_layer: sub_layer_opt,
                is_construction: false,
                entity: SketchEntity::Slot {
                    mode: SlotLengthMode::OverallLength,
                    x,
                    y,
                    length,
                    width,
                    angle_deg: 0.0,
                },
            });
            let sk_id = finalize_sketch_mutation(project, assets, ctx, si);
            Ok(json!({ "sketch_id": sk_id, "entity_id": ent_id }))
        }
        "add_polygon" => {
            let si = find_sketch_index(project, req_str(args, "sketch")?)?;
            let x = arg_param_length(args, "x", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let y = arg_param_length(args, "y", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let sides = arg_u32(args, "sides").unwrap_or(6).max(3);
            let diameter = arg_param_length(args, "diameter", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(20.0));
            let cr = arg_param_length(args, "corner_radius", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let ent_id = arg_str(args, "id")
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("poly_{}", project.sketches[si].entities.len() + 1));
            project.sketches[si].entities.push(SketchEntityEntry {
                id: ent_id.clone(),
                name: arg_str(args, "name").unwrap_or("Polygon").to_string(),
                sub_layer: sub_layer_opt,
                is_construction: false,
                entity: SketchEntity::RegularPolygon {
                    center_x: x,
                    center_y: y,
                    sides,
                    sizing: PolygonSizingMode::AcrossFlats,
                    diameter,
                    corner_radius: cr,
                    rotation_deg: 0.0,
                },
            });
            let sk_id = finalize_sketch_mutation(project, assets, ctx, si);
            Ok(json!({ "sketch_id": sk_id, "entity_id": ent_id }))
        }
        "add_polyline" => {
            let si = find_sketch_index(project, req_str(args, "sketch")?)?;
            let polyline = if let Some(poly_val) = args.get("polyline") {
                serde_json::from_value::<ArcPolyline2D>(poly_val.clone())
                    .map_err(|e| format!("invalid 'polyline' payload: {e}"))?
            } else {
                let raw_pts = args
                    .get("points")
                    .and_then(Value::as_array)
                    .ok_or_else(|| {
                        "add_polyline requires 'points' array of [x, y] pairs or 'polyline' object"
                            .to_string()
                    })?;
                if raw_pts.len() < 2 {
                    return Err("add_polyline requires at least 2 points".to_string());
                }
                let mut pts = Vec::with_capacity(raw_pts.len());
                for pt in raw_pts {
                    let pair = pt
                        .as_array()
                        .ok_or_else(|| "each point must be [x, y]".to_string())?;
                    if pair.len() != 2 {
                        return Err("each point must have exactly 2 numbers [x, y]".to_string());
                    }
                    let x = pair[0].as_f64().ok_or_else(|| "invalid x".to_string())?;
                    let y = pair[1].as_f64().ok_or_else(|| "invalid y".to_string())?;
                    pts.push(DVec2::new(x, y));
                }
                let closed = arg_bool(args, "closed").unwrap_or(false);
                let mut segments = Vec::new();
                for win in pts.windows(2) {
                    segments.push(ArcSegment2D::Line {
                        start: win[0],
                        end: win[1],
                    });
                }
                if closed && pts.len() >= 3 && pts[0].distance(pts[pts.len() - 1]) > 1e-6 {
                    segments.push(ArcSegment2D::Line {
                        start: pts[pts.len() - 1],
                        end: pts[0],
                    });
                }
                ArcPolyline2D { segments, closed }
            };
            let ent_id = arg_str(args, "id")
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("polyline_{}", project.sketches[si].entities.len() + 1));
            project.sketches[si].entities.push(SketchEntityEntry {
                id: ent_id.clone(),
                name: arg_str(args, "name").unwrap_or("Polyline").to_string(),
                sub_layer: sub_layer_opt,
                is_construction: false,
                entity: SketchEntity::Polyline {
                    polyline,
                    translate_x: ParamLength::from_mm(0.0),
                    translate_y: ParamLength::from_mm(0.0),
                    scale: 1.0,
                    rotation_deg: 0.0,
                },
            });
            let sk_id = finalize_sketch_mutation(project, assets, ctx, si);
            Ok(json!({ "sketch_id": sk_id, "entity_id": ent_id }))
        }
        "add_linear_grid" => {
            let si = find_sketch_index(project, req_str(args, "sketch")?)?;
            let origin_x = arg_param_length(args, "x", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let origin_y = arg_param_length(args, "y", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let count_x = arg_u32(args, "count_x").unwrap_or(2).clamp(1, 256);
            let count_y = arg_u32(args, "count_y").unwrap_or(2).clamp(1, 256);
            let spacing_x = arg_param_length(args, "spacing_x", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(10.0));
            let spacing_y = arg_param_length(args, "spacing_y", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(10.0));
            let angle_deg = arg_f64(args, "angle_deg").unwrap_or(0.0);
            let hole_diameter = match arg_param_length(args, "hole_diameter", &eval_ctx)? {
                Some(v) => v,
                None => arg_param_length(args, "diameter", &eval_ctx)?
                    .unwrap_or_else(|| ParamLength::from_mm(5.0)),
            };
            let ent_id = arg_str(args, "id")
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("grid_{}", project.sketches[si].entities.len() + 1));
            project.sketches[si].entities.push(SketchEntityEntry {
                id: ent_id.clone(),
                name: arg_str(args, "name")
                    .unwrap_or("Linear Hole Grid")
                    .to_string(),
                sub_layer: sub_layer_opt,
                is_construction: false,
                entity: SketchEntity::PointPattern(PointPatternSpec::LinearGrid {
                    origin_x,
                    origin_y,
                    count_x,
                    count_y,
                    spacing_x,
                    spacing_y,
                    angle_deg,
                    hole_diameter,
                }),
            });
            let sk_id = finalize_sketch_mutation(project, assets, ctx, si);
            Ok(json!({ "sketch_id": sk_id, "entity_id": ent_id }))
        }
        "add_bolt_circle" => {
            let si = find_sketch_index(project, req_str(args, "sketch")?)?;
            let x = arg_param_length(args, "x", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let y = arg_param_length(args, "y", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let bcd = arg_param_length(args, "bcd", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(40.0));
            let hole_d = match arg_param_length(args, "hole_diameter", &eval_ctx)? {
                Some(v) => v,
                None => arg_param_length(args, "diameter", &eval_ctx)?
                    .unwrap_or_else(|| ParamLength::from_mm(5.0)),
            };
            let count = arg_u32(args, "count").unwrap_or(4).max(1);
            let start_angle_deg = arg_f64(args, "start_angle_deg").unwrap_or(0.0);
            let ent_id = arg_str(args, "id")
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("bcd_{}", project.sketches[si].entities.len() + 1));
            project.sketches[si].entities.push(SketchEntityEntry {
                id: ent_id.clone(),
                name: arg_str(args, "name").unwrap_or("Bolt Circle").to_string(),
                sub_layer: sub_layer_opt,
                is_construction: false,
                entity: SketchEntity::PointPattern(PointPatternSpec::BoltCircle {
                    center_x: x,
                    center_y: y,
                    bolt_circle_diameter: bcd,
                    hole_diameter: hole_d,
                    count,
                    start_angle_deg,
                }),
            });
            let sk_id = finalize_sketch_mutation(project, assets, ctx, si);
            Ok(json!({ "sketch_id": sk_id, "entity_id": ent_id }))
        }
        "add_text" => {
            let si = find_sketch_index(project, req_str(args, "sketch")?)?;
            let content = req_str(args, "text")?.to_string();
            let height = arg_param_length(args, "height", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(10.0));
            let font_raw = arg_str(args, "font").unwrap_or("sans_bold");
            let font = if let Some(custom_path) = font_raw.strip_prefix('@') {
                let bytes = std::fs::read(custom_path)
                    .map_err(|e| format!("failed to read custom font '{custom_path}': {e}"))?;
                chip_sketch::validate_ttf_font_bytes(&bytes, 0).map_err(|e| {
                    format!("corrupt or unsupported custom font '{custom_path}': {e}")
                })?;
                let sha256 = compute_sha256_hex(&bytes);
                SketchFontSource::CustomFile {
                    path: custom_path.to_string(),
                    sha256,
                    face_index: 0,
                }
            } else {
                match font_raw
                    .trim()
                    .to_ascii_lowercase()
                    .replace('-', "_")
                    .as_str()
                {
                    "hershey_simplex" => SketchFontSource::Hershey {
                        font: HersheyFontKind::SimplexSans,
                    },
                    "hershey_duplex" => SketchFontSource::Hershey {
                        font: HersheyFontKind::DuplexRoman,
                    },
                    "hershey_mono" => SketchFontSource::Hershey {
                        font: HersheyFontKind::Mono,
                    },
                    "hershey_script" => SketchFontSource::Hershey {
                        font: HersheyFontKind::Script,
                    },
                    _ => SketchFontSource::BuiltinSansBold,
                }
            };
            let h_align = match arg_str(args, "h_align").unwrap_or("left") {
                "center" => TextHAlign::Center,
                "right" => TextHAlign::Right,
                _ => TextHAlign::Left,
            };
            let v_align = match arg_str(args, "v_align").unwrap_or("baseline") {
                "middle" => TextVAlign::Middle,
                "top" => TextVAlign::Top,
                _ => TextVAlign::Baseline,
            };
            let ent_id = arg_str(args, "id")
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("text_{}", project.sketches[si].entities.len() + 1));
            let mut spec = SketchTextSpec {
                content,
                font,
                cap_height: height,
                h_align,
                v_align,
                ..SketchTextSpec::default()
            };
            if let Some(x) = arg_param_length(args, "x", &eval_ctx)? {
                spec.x = x;
            }
            if let Some(y) = arg_param_length(args, "y", &eval_ctx)? {
                spec.y = y;
            }
            if let Some(rot) = arg_f64(args, "rotation_deg") {
                spec.rotation_deg = rot;
            }
            if let Some(spacing) = arg_param_length(args, "letter_spacing", &eval_ctx)? {
                spec.letter_spacing = spacing;
            }
            if let Some(mirror_x) = arg_bool(args, "mirror_x") {
                spec.mirror_x = mirror_x;
            }
            project.sketches[si].entities.push(SketchEntityEntry {
                id: ent_id.clone(),
                name: arg_str(args, "name").unwrap_or("Text").to_string(),
                sub_layer: sub_layer_opt,
                is_construction: false,
                entity: SketchEntity::Text(spec),
            });
            let sk_id = finalize_sketch_mutation(project, assets, ctx, si);
            Ok(json!({ "sketch_id": sk_id, "entity_id": ent_id }))
        }
        "move_entity" => {
            let si = find_sketch_index(project, req_str(args, "sketch")?)?;
            let ent_sel = req_str(args, "entity")?;
            let dx = arg_f64(args, "dx").unwrap_or(0.0);
            let dy = arg_f64(args, "dy").unwrap_or(0.0);
            let ent = project.sketches[si]
                .entities
                .iter_mut()
                .find(|e| {
                    e.id.eq_ignore_ascii_case(ent_sel) || e.name.eq_ignore_ascii_case(ent_sel)
                })
                .ok_or_else(|| format!("entity '{ent_sel}' not found"))?;
            match &mut ent.entity {
                SketchEntity::Rectangle { x, y, .. } | SketchEntity::Slot { x, y, .. } => {
                    *x = ParamLength::from_mm(x.value_mm + dx);
                    *y = ParamLength::from_mm(y.value_mm + dy);
                }
                SketchEntity::Circle {
                    center_x, center_y, ..
                }
                | SketchEntity::RegularPolygon {
                    center_x, center_y, ..
                } => {
                    *center_x = ParamLength::from_mm(center_x.value_mm + dx);
                    *center_y = ParamLength::from_mm(center_y.value_mm + dy);
                }
                SketchEntity::Polyline {
                    translate_x,
                    translate_y,
                    ..
                } => {
                    *translate_x = ParamLength::from_mm(translate_x.value_mm + dx);
                    *translate_y = ParamLength::from_mm(translate_y.value_mm + dy);
                }
                SketchEntity::Text(spec) => {
                    spec.x = ParamLength::from_mm(spec.x.value_mm + dx);
                    spec.y = ParamLength::from_mm(spec.y.value_mm + dy);
                }
                SketchEntity::PointPattern(PointPatternSpec::BoltCircle {
                    center_x,
                    center_y,
                    ..
                }) => {
                    *center_x = ParamLength::from_mm(center_x.value_mm + dx);
                    *center_y = ParamLength::from_mm(center_y.value_mm + dy);
                }
                SketchEntity::PointPattern(PointPatternSpec::LinearGrid {
                    origin_x,
                    origin_y,
                    ..
                }) => {
                    *origin_x = ParamLength::from_mm(origin_x.value_mm + dx);
                    *origin_y = ParamLength::from_mm(origin_y.value_mm + dy);
                }
                SketchEntity::PointPattern(PointPatternSpec::Single { x, y, .. }) => {
                    *x = ParamLength::from_mm(x.value_mm + dx);
                    *y = ParamLength::from_mm(y.value_mm + dy);
                }
            }
            let sk_id = finalize_sketch_mutation(project, assets, ctx, si);
            Ok(json!({ "moved": true, "sketch_id": sk_id, "entity": ent_sel }))
        }
        "set_construction" => {
            let si = find_sketch_index(project, req_str(args, "sketch")?)?;
            let ent_sel = req_str(args, "entity")?;
            let val = arg_bool(args, "is_construction").unwrap_or(true);
            let ent = project.sketches[si]
                .entities
                .iter_mut()
                .find(|e| {
                    e.id.eq_ignore_ascii_case(ent_sel) || e.name.eq_ignore_ascii_case(ent_sel)
                })
                .ok_or_else(|| format!("entity '{ent_sel}' not found"))?;
            ent.is_construction = val;
            let sk_id = project.sketches[si].id.clone();
            project.sketches[si].rebuild_regions(None);
            mark_sketch_dependent_ops_dirty(project, &sk_id);
            Ok(json!({ "sketch_id": sk_id, "entity": ent_sel, "is_construction": val }))
        }
        "remove_entity" => {
            let si = find_sketch_index(project, req_str(args, "sketch")?)?;
            let ent_sel = req_str(args, "entity")?;
            let before = project.sketches[si].entities.len();
            project.sketches[si].entities.retain(|e| {
                !e.id.eq_ignore_ascii_case(ent_sel) && !e.name.eq_ignore_ascii_case(ent_sel)
            });
            if project.sketches[si].entities.len() == before {
                return Err(format!("entity '{ent_sel}' not found"));
            }
            let sk_id = project.sketches[si].id.clone();
            project.sketches[si].rebuild_regions(None);
            mark_sketch_dependent_ops_dirty(project, &sk_id);
            Ok(json!({ "removed": true, "sketch_id": sk_id, "entity": ent_sel }))
        }
        "remove_sketch" => {
            let si = find_sketch_index(project, req_str(args, "sketch")?)?;
            let removed = project.sketches.remove(si);
            mark_sketch_dependent_ops_dirty(project, &removed.id);
            Ok(json!({ "removed_sketch_id": removed.id }))
        }
        "rebuild" => {
            let si = find_sketch_index(project, req_str(args, "sketch")?)?;
            let sk_id = project.sketches[si].id.clone();
            project.sketches[si].rebuild_regions(None);
            mark_sketch_dependent_ops_dirty(project, &sk_id);
            Ok(json!({
                "sketch_id": sk_id,
                "entity_count": project.sketches[si].entities.len(),
                "region_count": project.sketches[si].regions.len(),
            }))
        }
        "extract_features" => {
            let si = find_sketch_index(project, req_str(args, "sketch")?)?;
            let setup_idx = find_setup_index(project, arg_str(args, "setup"))?;
            let composed_doc = assets.composed_setup_cad(project, setup_idx)?;
            let resolved = project.setups[setup_idx]
                .resolve_with_sketches(&composed_doc, &project.sketches, project.display_units)
                .map_err(|e| format!("failed to resolve setup: {e}"))?;
            let sel = vec![chip_cam::GeometrySelectionItem::SketchLayerAll {
                sketch_id: project.sketches[si].id.clone(),
                sub_layer: None,
                reverse: false,
                side_flip: false,
            }];
            match extract_selection_features_with_sketches(
                &composed_doc,
                &project.sketches,
                &resolved,
                &sel,
            ) {
                Ok(summary) => Ok(json!({
                    "aligned": true,
                    "sketch_id": project.sketches[si].id,
                    "feature_count": summary.features.len(),
                    "inferred_top_z_wcs": summary.inferred_top_z_wcs,
                    "inferred_bottom_z_wcs": summary.inferred_bottom_z_wcs,
                })),
                Err(chip_cam::CamError::SketchNotAlignedWithSetupZ { sketch_name, cos_z }) => {
                    Ok(json!({
                        "aligned": false,
                        "sketch_id": project.sketches[si].id,
                        "setup_id": project.setups[setup_idx].id,
                        "sketch_name": sketch_name,
                        "cos_z": cos_z,
                        "error_kind": "sketch_not_aligned_with_setup_z",
                    }))
                }
                Err(e) => Err(format!("feature extraction failed: {e}")),
            }
        }
        other => Err(format!("unsupported sketch_manage action '{other}'")),
    }
}

pub(crate) fn tool_samples_manage(
    project: &mut ProjectDocument,
    assets: &mut LoadedCadAssets,
    cache: &mut ToolpathCache,
    ctx: &mut McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let action = req_str(args, "action")?;
    match action {
        "list" => {
            let items: Vec<Value> = SAMPLE_CATALOG
                .iter()
                .map(|spec| {
                    json!({
                        "slug": spec.canonical_slug,
                        "aliases": spec.aliases,
                        "format": spec.asset_kind.format_label(),
                        "default_filename": spec.default_filename,
                        "prefer_tridexel_sim": spec.prefer_tridexel_sim,
                        "description": spec.load_status_message,
                    })
                })
                .collect();
            Ok(json!({ "count": items.len(), "samples": items }))
        }
        "load" => {
            let slug = req_str(args, "slug")?;
            let sample_id = SampleCatalog::find_by_slug(slug)
                .ok_or_else(|| format!("unknown sample slug '{slug}'"))?;
            let spec = sample_id.spec();
            let empty_project = arg_bool(args, "empty_project").unwrap_or(false);

            let catalog = load_global_catalog_for_session(ctx, None);
            let mut avail_tools = chip_tools::default_starter_tool_library().tools;
            for t in catalog.library.tools {
                if !avail_tools.iter().any(|x| x.id == t.id) {
                    avail_tools.push(t);
                }
            }
            for t in starter_undercut_tools() {
                if !avail_tools.iter().any(|x| x.id == t.id) {
                    avail_tools.push(t);
                }
            }

            let raw_opt = sample_id
                .generate_asset_bytes()
                .map_err(|e| format!("failed to generate sample asset '{slug}': {e}"))?;

            let (sha_hex, loaded_doc) = if let Some(bytes) = raw_opt.as_ref() {
                let sha = compute_sha256_hex(bytes);
                let doc = if spec.asset_kind.is_3d_mesh()
                    || spec.asset_kind == chip_demos::SampleAssetKind::Step
                {
                    Some(
                        load_model_bytes_cad_doc(spec.default_filename, bytes, None)
                            .map_err(|e| format!("failed to load sample CAD '{slug}': {e}"))?,
                    )
                } else {
                    None
                };
                (sha, doc)
            } else {
                (String::new(), None)
            };

            let topo_opt = loaded_doc.as_ref().map(TopologyGraph::build);
            let build_ctx = SampleBuildContext {
                doc: loaded_doc.as_ref(),
                topo: topo_opt.as_ref(),
                asset_path: None,
                sha256_hex: &sha_hex,
                available_tools: &avail_tools,
                empty_project,
            };
            let built = sample_id
                .build_project(&build_ctx)
                .map_err(|e| format!("failed to build sample '{slug}': {e}"))?;

            *project = built;
            *assets = LoadedCadAssets::default();
            if let Some(doc) = loaded_doc {
                let xf = project
                    .primary_part_model()
                    .map_or(chip_cad::ModelTransform::IDENTITY, |m| m.transform);
                let final_doc = if xf.is_identity() {
                    doc
                } else {
                    doc.transformed(&xf)
                };
                let primary_id = project
                    .primary_part_model()
                    .map_or_else(|| "model_1".to_string(), |m| m.id.clone());
                assets.set_part(primary_id, final_doc);
            }
            assets.fixture_cads = project.load_fixture_cad_documents(None);
            *cache = ToolpathCache::new(256);
            ctx.project_path = None;
            ctx.project_dir = None;

            Ok(json!({
                "loaded_sample": spec.canonical_slug,
                "project": project_summary_json(project, ctx),
            }))
        }
        other => Err(format!(
            "unsupported samples_manage action '{other}'; expected 'list' or 'load'"
        )),
    }
}
