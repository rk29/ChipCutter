//! Project lifecycle, models, CAD/mesh import, project properties & machine swap (`D7`),
//! and built-in sample management.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use chip_cad::{ModelTransform, TopologyGraph, load_model_bytes_cad_doc};
use chip_cam::{FixedBoxZAlign, StockAxis};
use chip_demos::{SAMPLE_CATALOG, SampleBuildContext, SampleCatalog};
use chip_math::ParamLength;
use chip_project::{
    CommandOutcome, ModelEntry, ModelRole, NewProjectSpec, NewProjectStockSpec, ProjectCommand,
    ProjectDocument, ProjectSession, QueryContext, SwapToolChoice, TempExtractGuard, ToolpathCache,
    builtin_sample_asset_filename, compute_sha256_hex, is_builtin_asset_uri, portable_model_path,
    read_project_asset_bytes, resolve_model_path,
};
use chip_tools::{
    ProjectMaterialSelection, ToolId, default_starter_tool_library, starter_undercut_tools,
};
use serde_json::{Value, json};

use super::{
    LoadedCadAssets, McpSessionContext, arg_bool, arg_f64, arg_str, arg_usize, arg_vec3,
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

fn parse_stock_axis(raw: &str) -> Result<StockAxis, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "x" => Ok(StockAxis::X),
        "y" => Ok(StockAxis::Y),
        "z" => Ok(StockAxis::Z),
        other => Err(format!(
            "invalid stock_axis '{other}'; expected 'x', 'y', or 'z'"
        )),
    }
}

fn parse_fixed_box_z_align(raw: &str, pure_2d: bool) -> Result<FixedBoxZAlign, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "top" | "offset_from_top" => Ok(FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(if pure_2d { 0.0 } else { 1.0 }),
        }),
        "center" | "center_z" => Ok(FixedBoxZAlign::CenterZ),
        "bottom" | "offset_from_bottom" => Ok(FixedBoxZAlign::OffsetFromBottom {
            bottom_allowance: ParamLength::from_mm(0.0),
        }),
        other => Err(format!(
            "invalid z_align '{other}'; expected 'top', 'center', or 'bottom'"
        )),
    }
}

pub(crate) fn tool_project_new(
    session: &mut ProjectSession,
    assets: &mut LoadedCadAssets,
    cache: &mut ToolpathCache,
    ctx: &mut McpSessionContext,
    temp_guard: &mut Option<TempExtractGuard>,
    args: &Value,
) -> Result<Value, String> {
    let units = match arg_str(args, "units") {
        Some(u) => parse_display_unit(u)?,
        None => chip_math::DisplayUnit::Millimeter,
    };
    let output_path = arg_str(args, "output_path").map(PathBuf::from);
    let name = match explicit_string_arg(args, "name")? {
        Some(raw) => raw,
        None => output_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| "Untitled Job".to_string()),
    };

    let pure_2d = arg_bool(args, "pure_2d").unwrap_or(false);
    let stock_x = arg_f64(args, "stock_x");
    let stock_y = arg_f64(args, "stock_y");
    let stock_z_opt = arg_f64(args, "stock_z");
    let stock_diam = arg_f64(args, "stock_diameter");
    let stock_len = arg_f64(args, "stock_length");
    let enable_rotary = arg_bool(args, "enable_rotary").unwrap_or(false);

    let machine_id_arg = match explicit_string_arg(args, "machine")? {
        Some(v) => Some(v),
        None => explicit_string_arg(args, "machine_id")?,
    };
    let machine_file_arg = explicit_string_arg(args, "machine_file")?;
    let (machine_id, machine_file, machine_definition) = match (machine_id_arg, machine_file_arg) {
        (Some(id), Some(file)) => {
            return Err(chip_project::ProfileRefError::AmbiguousMachineReference {
                preset_id: id,
                file_path: file,
            }
            .to_string());
        }
        (Some(raw), None) => {
            if raw.trim().is_empty() {
                (Some(raw), None, None)
            } else {
                let mref = chip_project::MachineRef::preset_id(&raw).map_err(|e| e.to_string())?;
                let m = resolve_machine_for_session(session.doc(), ctx, Some(mref.as_str()))?;
                (Some(m.id.clone()), None, Some(Box::new(m)))
            }
        }
        (None, Some(raw_file)) => {
            let mref = chip_project::MachineRef::file(&raw_file).map_err(|e| e.to_string())?;
            let base = output_path
                .as_deref()
                .and_then(Path::parent)
                .filter(|p| !p.as_os_str().is_empty())
                .or(ctx.project_dir.as_deref());
            let rm = chip_project::resolve_machine_ref_in(
                &mref,
                base,
                ctx.user_machines_dir().as_deref(),
                false,
            )
            .map_err(|e| e.to_string())?;
            (None, Some(raw_file), Some(Box::new(rm.machine)))
        }
        (None, None) => (None, None, None),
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

    let stock = if stock_diam.is_some() || stock_len.is_some() {
        let diameter_mm = stock_diam.ok_or_else(|| {
            "cylindrical stock requires both 'stock_diameter' and 'stock_length'".to_string()
        })?;
        let length_mm = stock_len.ok_or_else(|| {
            "cylindrical stock requires both 'stock_diameter' and 'stock_length'".to_string()
        })?;
        let axis = match arg_str(args, "stock_axis") {
            Some(a) => Some(parse_stock_axis(a)?),
            None => None,
        };
        Some(NewProjectStockSpec::FixedCylinder {
            diameter_mm,
            length_mm,
            axis,
        })
    } else if let (Some(sx), Some(sy)) = (stock_x, stock_y) {
        let z_align = match arg_str(args, "z_align") {
            Some(raw) => Some(parse_fixed_box_z_align(raw, pure_2d)?),
            None => None,
        };
        Some(NewProjectStockSpec::FixedBox {
            width_x_mm: sx,
            depth_y_mm: sy,
            height_z_mm: stock_z_opt.unwrap_or(12.0),
            z_align,
        })
    } else {
        None
    };

    let spec = NewProjectSpec {
        name,
        display_units: units,
        machine_id,
        machine_file,
        machine_definition,
        workpiece_material,
        pure_2d,
        pure_2d_sheet_thickness_mm: stock_z_opt,
        stock,
        starter_tools: None,
        enable_rotary,
        config_dir: ctx.effective_config_dir(),
    };
    let mut new_session = ProjectSession::create_new(spec).map_err(|e| e.to_string())?;

    if let Some(out) = output_path {
        new_session
            .save_to_path(&out, None)
            .map_err(|e| format!("failed to save project '{}': {e}", out.display()))?;
        ctx.project_dir = project_dir_from_file(&out);
        ctx.project_path = Some(out);
    } else {
        ctx.project_path = None;
        ctx.project_dir = None;
    }

    session.replace_document(new_session.into_document());
    *assets = LoadedCadAssets::default();
    *cache = ToolpathCache::new(256);
    *temp_guard = None;

    Ok(project_summary_json(session.doc(), ctx))
}

pub(crate) fn tool_project_open(
    session: &mut ProjectSession,
    assets: &mut LoadedCadAssets,
    cache: &mut ToolpathCache,
    ctx: &mut McpSessionContext,
    temp_guard: &mut Option<TempExtractGuard>,
    args: &Value,
) -> Result<Value, String> {
    let path = PathBuf::from(req_str(args, "path")?);
    let opened = ProjectSession::open_or_chipz(&path)
        .map_err(|e| format!("failed to open '{}': {e}", path.display()))?;
    let cad_load_warning = match assets.reload_for_project(opened.session.doc(), opened.dir()) {
        Ok(()) => None,
        Err(warn) => {
            *assets = LoadedCadAssets::default();
            Some(warn)
        }
    };
    session.replace_document(opened.session.into_document());
    *cache = ToolpathCache::new(256);
    ctx.project_path = Some(path);
    ctx.project_dir = opened.dir;
    *temp_guard = opened.guard;
    let mut summary = project_summary_json(session.doc(), ctx);
    if let Some(warn) = cad_load_warning
        && let Some(obj) = summary.as_object_mut()
    {
        obj.insert("cad_load_warning".to_string(), json!(warn));
    }
    Ok(summary)
}

pub(crate) fn tool_project_save(
    session: &mut ProjectSession,
    ctx: &mut McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let dest = arg_str(args, "output_path")
        .map(PathBuf::from)
        .or_else(|| ctx.project_path.clone())
        .ok_or_else(|| {
            "no project_path is set; pass 'output_path' to save a new .chip.toml file".to_string()
        })?;
    session
        .save_to_path(&dest, ctx.project_dir.as_deref())
        .map_err(|e| format!("failed to save '{}': {e}", dest.display()))?;
    ctx.project_path = Some(dest.clone());
    ctx.project_dir = project_dir_from_file(&dest);
    Ok(json!({
        "saved": true,
        "path": dest.display().to_string(),
        "schema_version": session.doc().schema_version,
        "project_name": session.doc().project_name,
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

    let machine_id_arg = match explicit_string_arg(args, "machine")? {
        Some(v) => Some(v),
        None => explicit_string_arg(args, "machine_id")?,
    };
    let machine_file_arg = explicit_string_arg(args, "machine_file")?;
    let (machine_id, machine_file, machine_definition) = match (machine_id_arg, machine_file_arg) {
        (Some(id), Some(file)) => {
            return Err(chip_project::ProfileRefError::AmbiguousMachineReference {
                preset_id: id,
                file_path: file,
            }
            .to_string());
        }
        (Some(raw), None) => {
            if raw.trim().is_empty() {
                (Some(raw), None, None)
            } else {
                let mref = chip_project::MachineRef::preset_id(&raw).map_err(|e| e.to_string())?;
                let machine = resolve_machine_for_session(session.doc(), ctx, Some(mref.as_str()))?;
                (Some(machine.id.clone()), None, Some(Box::new(machine)))
            }
        }
        (None, Some(raw_file)) => {
            let mref = chip_project::MachineRef::file(&raw_file).map_err(|e| e.to_string())?;
            let rm = chip_project::resolve_machine_ref_in(
                &mref,
                ctx.project_dir.as_deref(),
                ctx.user_machines_dir().as_deref(),
                false,
            )
            .map_err(|e| e.to_string())?;
            (None, Some(raw_file), Some(Box::new(rm.machine)))
        }
        (None, None) if sync_setups => {
            let machine = resolve_machine_for_session(session.doc(), ctx, None)?;
            (None, None, Some(Box::new(machine)))
        }
        (None, None) => (None, None, None),
    };

    let custom_fonts = session.doc().load_custom_fonts(ctx.project_dir.as_deref());
    let qctx = build_command_query_context(assets, ctx, None, Some(&custom_fonts));

    if name.is_none()
        && display_units.is_none()
        && machine_id.is_none()
        && machine_file.is_none()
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
                machine_file,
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
    let machine_id_arg = arg_str(args, "machine").or_else(|| arg_str(args, "machine_id"));
    let machine_file_arg = arg_str(args, "machine_file");
    let (target, target_machine_id, target_machine_file) = match (machine_id_arg, machine_file_arg)
    {
        (Some(id), Some(file)) => {
            return Err(chip_project::ProfileRefError::AmbiguousMachineReference {
                preset_id: id.to_string(),
                file_path: file.to_string(),
            }
            .to_string());
        }
        (Some(id), None) => {
            let mref = chip_project::MachineRef::preset_id(id).map_err(|e| e.to_string())?;
            let m = resolve_machine_for_session(session.doc(), ctx, Some(mref.as_str()))?;
            let mid = m.id.clone();
            (m, mid, None)
        }
        (None, Some(file)) => {
            let mref = chip_project::MachineRef::file(file).map_err(|e| e.to_string())?;
            let rm = chip_project::resolve_machine_ref_in(
                &mref,
                ctx.project_dir.as_deref(),
                ctx.user_machines_dir().as_deref(),
                false,
            )
            .map_err(|e| e.to_string())?;
            (rm.machine, String::new(), Some(file.to_string()))
        }
        (None, None) => {
            return Err("missing required argument 'machine' (or 'machine_file')".to_string());
        }
    };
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
                target_machine_id,
                target_machine_file,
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

fn resolve_model_index_arg(
    project: &ProjectDocument,
    args: &Value,
    default_primary_part: bool,
) -> Result<usize, String> {
    if let Some(idx) = arg_usize(args, "model_idx") {
        return Ok(idx);
    }
    if let Some(id) = arg_str(args, "model_id") {
        return project
            .models
            .iter()
            .position(|m| m.id.eq_ignore_ascii_case(id))
            .ok_or_else(|| format!("model '{id}' not found in project"));
    }
    if default_primary_part {
        project
            .models
            .iter()
            .position(|m| m.role.is_part())
            .ok_or_else(|| "project has no primary part model to reload".to_string())
    } else if !project.models.is_empty() {
        Ok(0)
    } else {
        Err("project has no models".to_string())
    }
}

pub(crate) fn tool_project_models(
    session: &mut ProjectSession,
    assets: &mut LoadedCadAssets,
    cache: &mut ToolpathCache,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let action = req_str(args, "action")?;
    match action {
        "list" => {
            let project = session.doc();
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
            let explicit_id = explicit_string_arg(args, "model_id")?;
            let stored_path = portable_path_for_session(ctx, &path);
            let doc = load_model_bytes_cad_doc(&path.display().to_string(), &bytes, unit_override)
                .map_err(|e| format!("failed to load CAD/mesh '{}': {e}", path.display()))?;
            let bodies_summary = summarize_cad_bodies(&doc);
            let mut entry = if role.is_fixture() {
                ModelEntry::new_fixture("", stored_path, sha256)
            } else {
                ModelEntry::new("", stored_path, sha256)
            };
            entry.unit_override = unit_override;

            let out = session
                .execute(ProjectCommand::AddModel {
                    entry,
                    explicit_id,
                    insert_at: None,
                    upsert: false,
                    record_undo: true,
                    undo_label: None,
                })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::ModelAdded {
                model_idx,
                model_id,
                model_count,
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } = out
            else {
                unreachable!("AddModel always yields ModelAdded");
            };

            if role.is_part() {
                assets.set_part(model_id.clone(), doc);
                *cache = ToolpathCache::new(256);
            } else {
                assets.fixture_cads.insert(model_id.clone(), doc);
            }
            let added_entry = &session.doc().models[model_idx];
            Ok(json!({
                "added": added_entry,
                "model_id": model_id,
                "model_idx": model_idx,
                "model_count": model_count,
                "bodies": bodies_summary,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "remove" => {
            let raw_id = req_str(args, "model_id")?;
            let canonical_id = session
                .doc()
                .models
                .iter()
                .find(|m| m.id.eq_ignore_ascii_case(raw_id))
                .map_or_else(|| raw_id.to_string(), |m| m.id.clone());
            let out = session
                .execute(ProjectCommand::RemoveModel {
                    model_id: canonical_id,
                })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::ModelRemoved {
                model_id,
                removed_placements,
                removed_fixtures,
                removed_patterns,
                remaining_models,
                invalidated_setup_ids,
                invalidated_op_ids,
            } = out
            else {
                unreachable!("RemoveModel always yields ModelRemoved");
            };
            assets.fixture_cads.remove(&model_id);
            assets.remove_part(&model_id);
            assets.primary_model_id = session.doc().primary_part_model().map(|m| m.id.clone());
            *cache = ToolpathCache::new(256);
            Ok(json!({
                "removed_model_id": model_id,
                "remaining_models": remaining_models,
                "removed_placements": removed_placements,
                "removed_fixtures": removed_fixtures,
                "removed_patterns": removed_patterns,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "update" => {
            let model_idx = resolve_model_index_arg(session.doc(), args, false)?;
            let role = match arg_str(args, "role") {
                Some("part") => Some(ModelRole::Part),
                Some("fixture") => Some(ModelRole::Fixture),
                Some(other) => {
                    return Err(format!(
                        "invalid role '{other}'; expected 'part' or 'fixture'"
                    ));
                }
                None => None,
            };
            let unit_override = match args.get("unit_override") {
                None => None,
                Some(Value::Null) => Some(None),
                Some(Value::String(s)) => {
                    let trimmed = s.trim();
                    if trimmed.is_empty()
                        || trimmed.eq_ignore_ascii_case("none")
                        || trimmed.eq_ignore_ascii_case("auto")
                    {
                        Some(None)
                    } else {
                        Some(Some(parse_mesh_unit(trimmed)?))
                    }
                }
                Some(_) => {
                    return Err(
                        "'unit_override' must be a unit string ('mm', 'in', 'cm', 'm', 'none') or null"
                            .to_string(),
                    );
                }
            };
            let out = session
                .execute(ProjectCommand::UpdateModelMetadata {
                    model_idx,
                    role,
                    unit_override,
                    undo_label: None,
                })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::ModelMetadataUpdated {
                model_idx,
                model_id,
                changed,
                invalidated_setup_ids,
                invalidated_op_ids,
            } = out
            else {
                unreachable!("UpdateModelMetadata always yields ModelMetadataUpdated");
            };
            if changed {
                let entry = &session.doc().models[model_idx];
                if assets
                    .reload_for_project(session.doc(), ctx.project_dir.as_deref())
                    .is_err()
                {
                    if entry.role.is_fixture() {
                        if let Some(doc) = assets.part_cads.remove(&model_id) {
                            assets.fixture_cads.insert(model_id.clone(), doc);
                        }
                    } else if let Some(doc) = assets.fixture_cads.remove(&model_id) {
                        assets.part_cads.insert(model_id.clone(), doc);
                    }
                    assets.primary_model_id =
                        session.doc().primary_part_model().map(|m| m.id.clone());
                    assets.cad_revision = assets.cad_revision.saturating_add(1).max(1);
                }
                *cache = ToolpathCache::new(256);
            }
            let updated = &session.doc().models[model_idx];
            Ok(json!({
                "model_idx": model_idx,
                "model_id": model_id,
                "role": updated.role,
                "unit_override": updated.unit_override,
                "changed": changed,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "transform" => {
            let model_idx = resolve_model_index_arg(session.doc(), args, false)?;
            let mut xform = if arg_bool(args, "reset").unwrap_or(false) {
                ModelTransform::IDENTITY
            } else {
                session
                    .doc()
                    .models
                    .get(model_idx)
                    .map_or(ModelTransform::IDENTITY, |m| m.transform)
            };
            if let Some(rot) = arg_vec3(args, "rot_xyz_deg")? {
                xform.rotate_deg = rot;
            }
            if let Some(tr) = arg_vec3(args, "translate_mm")? {
                xform.translate_mm = tr;
            }
            if let Some(scale_val) = args.get("scale").filter(|v| !v.is_null()) {
                let scale = scale_val
                    .as_f64()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| "'scale' must be a finite number".to_string())?;
                xform.scale = [scale, scale, scale];
            }
            if let Some(scale_xyz) = arg_vec3(args, "scale_xyz")? {
                xform.scale = scale_xyz;
            }
            if let Some(mirror_x) = arg_bool(args, "mirror_x") {
                xform.mirror_x = mirror_x;
            }
            let out = session
                .execute(ProjectCommand::TransformModel {
                    model_idx,
                    transform: xform,
                    undo_label: None,
                })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::ModelTransformed {
                model_idx,
                model_id,
                changed,
                invalidated_setup_ids,
                invalidated_op_ids,
            } = out
            else {
                unreachable!("TransformModel always yields ModelTransformed");
            };
            if changed {
                let entry_path = &session.doc().models[model_idx].path;
                let has_disk_or_builtin = is_builtin_asset_uri(entry_path)
                    || resolve_model_path(ctx.project_dir.as_deref(), entry_path).exists();
                if has_disk_or_builtin {
                    assets.reload_for_project(session.doc(), ctx.project_dir.as_deref())?;
                } else {
                    assets.cad_revision = assets.cad_revision.saturating_add(1).max(1);
                }
                *cache = ToolpathCache::new(256);
            }
            Ok(json!({
                "model_id": model_id,
                "model_idx": model_idx,
                "transform": xform,
                "changed": changed,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "reload" => {
            let part_idx = resolve_model_index_arg(session.doc(), args, true)?;
            let allow_needs_repick = arg_bool(args, "allow_needs_repick").unwrap_or(false);
            if part_idx >= session.doc().models.len() {
                session
                    .execute_with_context(
                        ProjectCommand::ReloadModelCad {
                            model_idx: part_idx,
                            new_sha256: String::new(),
                            new_stored_path: None,
                            allow_needs_repick,
                            undo_label: None,
                        },
                        &QueryContext::empty(),
                    )
                    .map_err(|e| e.to_string())?;
            }
            let target_model = &session.doc().models[part_idx];
            let target_is_part = target_model.role.is_part();
            let existing_xf = target_model.transform;
            let unit_override = target_model.unit_override;
            let target_path = target_model.path.clone();

            let (reloaded_display, source_name, bytes, stored) =
                if let Some(p) = arg_str(args, "path") {
                    let path = resolve_input_asset_path(ctx, p);
                    let raw = std::fs::read(&path)
                        .map_err(|e| format!("failed to read '{}': {e}", path.display()))?;
                    let disp = path.display().to_string();
                    let st = portable_path_for_session(ctx, &path);
                    (disp.clone(), disp, raw, st)
                } else if is_builtin_asset_uri(&target_path) {
                    let raw = read_project_asset_bytes(ctx.project_dir.as_deref(), &target_path)?;
                    let fname = builtin_sample_asset_filename(&target_path)
                        .unwrap_or("model.step")
                        .to_string();
                    (target_path.clone(), fname, raw, target_path)
                } else {
                    let path = resolve_model_path(ctx.project_dir.as_deref(), &target_path);
                    let raw = std::fs::read(&path)
                        .map_err(|e| format!("failed to read '{}': {e}", path.display()))?;
                    let disp = path.display().to_string();
                    let st = portable_path_for_session(ctx, &path);
                    (disp.clone(), disp, raw, st)
                };
            let new_sha = compute_sha256_hex(&bytes);
            let raw_doc = load_model_bytes_cad_doc(&source_name, &bytes, unit_override)
                .map_err(|e| format!("failed to load revised model '{reloaded_display}': {e}"))?;
            let new_doc = if existing_xf.is_identity() {
                raw_doc
            } else {
                raw_doc.transformed(&existing_xf)
            };
            let topo = TopologyGraph::build(&new_doc);
            let qctx = QueryContext::empty()
                .with_primary_cad(&new_doc)
                .with_reload_topo(&topo);
            let out = session
                .execute_with_context(
                    ProjectCommand::ReloadModelCad {
                        model_idx: part_idx,
                        new_sha256: new_sha,
                        new_stored_path: Some(stored.clone()),
                        allow_needs_repick,
                        undo_label: None,
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;
            let CommandOutcome::ModelCadReloaded {
                model_id, report, ..
            } = out
            else {
                unreachable!("ReloadModelCad always yields ModelCadReloaded");
            };
            if target_is_part {
                assets.set_part(model_id.clone(), new_doc);
            } else {
                assets.fixture_cads.insert(model_id.clone(), new_doc);
            }
            *cache = ToolpathCache::new(256);
            Ok(json!({
                "model_id": model_id,
                "reloaded_path": reloaded_display,
                "stored_path": stored,
                "new_sha256": report.new_sha256,
                "rebound_dirty_count": report.rebound_dirty_count,
                "needs_repick_count": report.needs_repick_count,
                "operation_outcomes": report.operation_outcomes,
                "setup_wcs_warnings": report.setup_wcs_warnings,
            }))
        }
        other => Err(format!(
            "unsupported project_models action '{other}'; expected list, add, remove, update, transform, or reload"
        )),
    }
}

pub(crate) fn tool_cad_import_mesh(
    session: &mut ProjectSession,
    assets: &mut LoadedCadAssets,
    cache: &mut ToolpathCache,
    ctx: &McpSessionContext,
    temp_guard: &mut Option<TempExtractGuard>,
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
        let name = match explicit_string_arg(args, "name")? {
            Some(raw) => raw,
            None => path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| "Imported Mesh Job".to_string()),
        };
        let tools = default_starter_tool_library().tools;
        let mid = entry.id.clone();
        let new_session =
            ProjectSession::from_mesh(name, entry, &tools, None).map_err(|e| e.to_string())?;
        session.replace_document(new_session.into_document());
        *assets = LoadedCadAssets::default();
        *temp_guard = None;
        mid
    } else {
        let explicit_id = explicit_string_arg(args, "model_id")?;
        let out = session
            .execute(ProjectCommand::AddModel {
                entry,
                explicit_id,
                insert_at: None,
                upsert: false,
                record_undo: true,
                undo_label: Some("Import Mesh Model".to_string()),
            })
            .map_err(|e| e.to_string())?;
        let CommandOutcome::ModelAdded { model_id, .. } = out else {
            unreachable!("AddModel always yields ModelAdded");
        };
        model_id
    };
    assets.set_part(model_id.clone(), doc);
    *cache = ToolpathCache::new(256);
    let imported_doc = assets
        .part_cads
        .get(&model_id)
        .unwrap_or_else(|| assets.primary_cad());
    Ok(json!({
        "model_id": model_id,
        "imported": super::inspect_measure::summarize_cad_doc(&path.display().to_string(), imported_doc),
        "project": project_summary_json(session.doc(), ctx),
    }))
}

pub(crate) fn tool_samples_manage(
    session: &mut ProjectSession,
    assets: &mut LoadedCadAssets,
    cache: &mut ToolpathCache,
    ctx: &mut McpSessionContext,
    temp_guard: &mut Option<TempExtractGuard>,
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

            let new_session = ProjectSession::from_sample(built, None, false);
            session.replace_document(new_session.into_document());
            let project = session.doc();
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
            *temp_guard = None;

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
