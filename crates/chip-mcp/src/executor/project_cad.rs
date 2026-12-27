//! Project lifecycle, models, CAD/mesh import, project properties & machine swap (`D7`),
//! and built-in sample management.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use chip_cad::{ModelTransform, TopologyGraph, load_model_bytes_cad_doc};
use chip_cam::{BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, StockConfig, WcsOriginMode};
use chip_demos::{SAMPLE_CATALOG, SampleBuildContext, SampleCatalog};
use chip_math::ParamLength;
use chip_project::{
    CommandOutcome, ModelEntry, ModelRole, ProjectCommand, ProjectDocument, ProjectSession,
    SwapToolChoice, TempExtractGuard, ToolpathCache, builtin_sample_asset_filename,
    compute_sha256_hex, is_builtin_asset_uri, portable_model_path, read_project_asset_bytes,
    rebind_project_to_reloaded_cad, resolve_model_path,
};
use chip_sketch::{SketchEntity, SketchFontSource};
use chip_tools::{
    ProjectMaterialSelection, ToolId, default_starter_tool_library, starter_undercut_tools,
};
use serde_json::{Value, json};

use super::{
    LoadedCadAssets, McpSessionContext, arg_bool, arg_f64, arg_str, arg_vec3,
    build_command_query_context, inspect_measure::summarize_cad_bodies,
    load_global_catalog_for_session, parse_display_unit, parse_material_selection, parse_mesh_unit,
    project_summary_json, req_str, resolve_machine_for_session,
    workholding_helpers::explicit_string_arg,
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
pub(crate) fn portable_path_for_session(ctx: &McpSessionContext, asset_path: &Path) -> String {
    let project_file = ctx.project_path.as_deref().map(project_file_for_portable);
    portable_model_path(project_file.as_deref(), asset_path)
}

/// Resolves an input asset path supplied to an MCP tool:
/// - Absolute paths are returned as-is.
/// - Relative paths are checked first against `ctx.project_dir` (when set), then against CWD
///   (canonicalized to an absolute path so later `project_save` can cleanly relativize it).
pub(crate) fn resolve_input_asset_path(ctx: &McpSessionContext, raw: &str) -> PathBuf {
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
    session: &mut ProjectSession,
    assets: &LoadedCadAssets,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let name = explicit_string_arg(args, "name")?;
    let display_units = match explicit_string_arg(args, "units")? {
        Some(raw) => Some(parse_display_unit(&raw)?),
        None => None,
    };
    let workpiece_material = match explicit_string_arg(args, "material")? {
        Some(raw) => {
            if raw.trim().is_empty() {
                Some(ProjectMaterialSelection::builtin(""))
            } else {
                Some(parse_material_selection(&raw))
            }
        }
        None => None,
    };
    let sync_setups = arg_bool(args, "sync_setups").unwrap_or(false);
    let apply_matching_presets = arg_bool(args, "apply_presets").unwrap_or(false);

    let (machine_id, machine_definition) = match explicit_string_arg(args, "machine")? {
        Some(raw) => {
            if raw.trim().is_empty() {
                (Some(raw), None)
            } else {
                let machine = resolve_machine_for_session(session.doc(), ctx, Some(&raw))?;
                (Some(machine.id.clone()), Some(Box::new(machine)))
            }
        }
        None if sync_setups => {
            let machine = resolve_machine_for_session(session.doc(), ctx, None)?;
            (None, Some(Box::new(machine)))
        }
        None => (None, None),
    };

    let custom_fonts = session.doc().load_custom_fonts(ctx.project_dir.as_deref());
    let qctx = build_command_query_context(assets, ctx, None, Some(&custom_fonts));

    if name.is_none()
        && display_units.is_none()
        && machine_id.is_none()
        && machine_definition.is_none()
        && !sync_setups
        && apply_matching_presets
    {
        let out = session
            .execute_with_context(
                ProjectCommand::ApplyMatchingMaterialPresets {
                    workpiece_material,
                    undo_label: None,
                },
                &qctx,
            )
            .map_err(|e| e.to_string())?;
        let CommandOutcome::MaterialPresetsApplied {
            updated_op_count,
            changed,
            invalidated_setup_ids,
            invalidated_op_ids,
            ..
        } = out
        else {
            unreachable!("ApplyMatchingMaterialPresets always yields MaterialPresetsApplied");
        };
        return Ok(json!({
            "changed": changed,
            "setups_synced": false,
            "sketches_reevaluated": false,
            "updated_preset_ops": updated_op_count,
            "invalidated_setup_ids": invalidated_setup_ids,
            "invalidated_op_ids": invalidated_op_ids,
            "project": project_summary_json(session.doc(), ctx),
        }));
    }

    let out = session
        .execute_with_context(
            ProjectCommand::UpdateProjectProperties {
                name,
                display_units,
                workpiece_material,
                machine_id,
                machine_definition,
                sync_setups,
                apply_matching_presets,
                undo_label: None,
                undo_coalesce_key: None,
            },
            &qctx,
        )
        .map_err(|e| e.to_string())?;
    let CommandOutcome::ProjectPropertiesUpdated {
        changed,
        setups_synced,
        presets_updated,
        sketches_reevaluated,
        invalidated_setup_ids,
        invalidated_op_ids,
    } = out
    else {
        unreachable!("UpdateProjectProperties always yields ProjectPropertiesUpdated");
    };
    Ok(json!({
        "changed": changed,
        "setups_synced": setups_synced,
        "sketches_reevaluated": sketches_reevaluated,
        "updated_preset_ops": presets_updated,
        "invalidated_setup_ids": invalidated_setup_ids,
        "invalidated_op_ids": invalidated_op_ids,
        "project": project_summary_json(session.doc(), ctx),
    }))
}

pub(crate) fn tool_project_swap_machine(
    session: &mut ProjectSession,
    assets: &LoadedCadAssets,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let target_id = req_str(args, "machine")?;
    let target = resolve_machine_for_session(session.doc(), ctx, Some(target_id))?;
    let sync_setups = arg_bool(args, "sync_setups").unwrap_or(true);
    let prune_unused = arg_bool(args, "prune_unused").unwrap_or(false);
    let dry_run = arg_bool(args, "dry_run").unwrap_or(false);

    let plan = session.doc().plan_machine_tool_swap(&target);
    if dry_run {
        return Ok(json!({
            "dry_run": true,
            "target_machine_id": target.id,
            "target_machine_name": target.name,
            "plan": format!("{plan:?}"),
        }));
    }

    let mut choices: BTreeMap<ToolId, SwapToolChoice> = plan
        .entries
        .iter()
        .map(|e| {
            (
                e.current_tool.id.clone(),
                SwapToolChoice::from(e.suggested.clone()),
            )
        })
        .collect();

    if let Some(raw_choices) = args.get("choices").filter(|v| !v.is_null()) {
        let obj = raw_choices.as_object().ok_or_else(|| {
            "'choices' must be an object mapping tool_id -> swap choice".to_string()
        })?;
        for (old_id, val) in obj {
            let choice = if let Some(s) = val.as_str() {
                let trimmed = s.trim();
                if trimmed.eq_ignore_ascii_case("keep")
                    || trimmed.eq_ignore_ascii_case("keep_existing")
                {
                    SwapToolChoice::KeepExisting
                } else {
                    SwapToolChoice::ReplaceWithId {
                        replacement_tool_id: ToolId(trimmed.to_string()),
                    }
                }
            } else {
                serde_json::from_value::<SwapToolChoice>(val.clone())
                    .map_err(|e| format!("invalid swap choice for '{old_id}': {e}"))?
            };
            choices.insert(ToolId(old_id.clone()), choice);
        }
    }

    let catalog = load_global_catalog_for_session(ctx, Some(&target.id));
    let custom_fonts = session.doc().load_custom_fonts(ctx.project_dir.as_deref());
    let qctx =
        build_command_query_context(assets, ctx, Some(&catalog.library), Some(&custom_fonts));
    let out = session
        .execute_with_context(
            ProjectCommand::SwapProjectMachine {
                target_machine_id: target.id.clone(),
                target_machine_definition: Some(Box::new(target)),
                sync_setups,
                choices,
                prune_unused,
                undo_label: None,
            },
            &qctx,
        )
        .map_err(|e| e.to_string())?;
    let CommandOutcome::ProjectMachineSwapped {
        target_machine_id,
        target_machine_name,
        summary,
        pruned_tool_ids,
        invalidated_setup_ids,
        invalidated_op_ids,
    } = out
    else {
        unreachable!("SwapProjectMachine always yields ProjectMachineSwapped");
    };
    Ok(json!({
        "dry_run": false,
        "target_machine_id": target_machine_id,
        "target_machine_name": target_machine_name,
        "summary": format!("{summary:?}"),
        "replaced_tool_count": summary.replaced_tool_count,
        "updated_operation_count": summary.updated_operation_count,
        "pruned_unused_count": summary.pruned_unused_count,
        "pruned_tool_ids": pruned_tool_ids.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(),
        "invalidated_setup_ids": invalidated_setup_ids,
        "invalidated_op_ids": invalidated_op_ids,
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
        "imported": super::inspect_measure::summarize_cad_doc(&path.display().to_string(), imported_doc),
        "project": project_summary_json(project, ctx),
    }))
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
