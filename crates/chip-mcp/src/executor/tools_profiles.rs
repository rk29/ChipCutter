//! Global & project tool libraries, coupled SFM/chipload/chip-thinning calculator,
//! preset matching, workpiece materials, machines, and post-processor profile management.

use std::path::PathBuf;

use chip_machines::{
    clone_machine_definition, delete_user_machine_in, export_machine_to_path,
    import_machine_from_path_in, is_builtin_machine_id, load_available_machines_in,
    resolve_machine_definition_in, save_user_machine_in,
};
use chip_math::DisplayUnit;
use chip_post::{
    PostUnits, clone_post_profile, delete_user_post_profile_in, export_post_profile_to_path,
    import_post_profile_from_path_in, is_builtin_post_id, load_available_post_profiles_in,
    resolve_post_profile, save_user_post_profile_in,
};
use chip_project::ProjectDocument;
use chip_tools::{
    CutterGeometry, CutterKind, Tool, ToolId, builtin_workpiece_material_by_id,
    builtin_workpiece_materials, chipload_from_feed, compute_adaptive_thinning_feed,
    compute_radial_chip_thinning, derive_preset_for_material, feed_from_chipload,
    import_fusion_library_path, load_user_global_tool_library_from, match_best_preset_with_quality,
    rpm_from_surface_speed, save_user_global_tool_library_to, surface_speed_from_rpm,
};
use serde_json::{Value, json};

use super::{
    McpSessionContext, arg_f64, arg_str, arg_u32, arg_usize, arg_vec3, find_tool_by_filter,
    load_global_catalog_for_session, req_str, resolve_machine_for_session,
};

pub(crate) fn tool_tools_list(
    project: &ProjectDocument,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let scope = arg_str(args, "scope").unwrap_or("project");
    match scope {
        "global" => {
            let machine = arg_str(args, "machine").or(project.machine_id.as_deref());
            let catalog = load_global_catalog_for_session(ctx, machine);
            let preferred_count = catalog
                .library
                .tools
                .iter()
                .filter(|t| catalog.is_preferred(&t.id))
                .count();
            let tools: Vec<Value> = catalog
                .library
                .tools
                .iter()
                .map(|t| {
                    let is_builtin = catalog.is_builtin(&t.id);
                    json!({
                        "id": t.id.0,
                        "tool_number": t.tool_number,
                        "name": t.name,
                        "is_flat_endmill": matches!(t.geometry, CutterGeometry::FlatEndmill { .. }),
                        "diameter_mm": t.geometry.cutting_diameter_mm(),
                        "flute_length_mm": t.geometry.flute_length_mm(),
                        "flutes": t.geometry.flutes(),
                        "is_builtin": is_builtin,
                        "is_user": !is_builtin,
                        "is_preferred": catalog.is_preferred(&t.id),
                        "preset_count": t.presets.len(),
                    })
                })
                .collect();
            Ok(json!({
                "scope": "global",
                "count": tools.len(),
                "preferred_count": preferred_count,
                "tools": tools,
            }))
        }
        "project" => {
            let tools: Vec<Value> = project
                .tools
                .iter()
                .map(|t| {
                    json!({
                        "id": t.id.0,
                        "tool_number": t.tool_number,
                        "name": t.name,
                        "diameter_mm": t.geometry.cutting_diameter_mm(),
                        "flute_length_mm": t.geometry.flute_length_mm(),
                        "flutes": t.geometry.flutes(),
                        "preset_count": t.presets.len(),
                    })
                })
                .collect();
            Ok(json!({ "scope": "project", "count": tools.len(), "tools": tools }))
        }
        other => Err(format!(
            "invalid scope '{other}'; expected 'project' or 'global'"
        )),
    }
}

pub(crate) fn tool_tools_manage(
    project: &mut ProjectDocument,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let action = req_str(args, "action")?;
    let scope = arg_str(args, "scope").unwrap_or("project");

    match action {
        "inspect" => {
            let sel = req_str(args, "tool")?;
            let found = if scope == "global" {
                let machine = arg_str(args, "machine").or(project.machine_id.as_deref());
                let cat = load_global_catalog_for_session(ctx, machine);
                find_tool_by_filter(&cat.library.tools, sel).cloned()
            } else {
                find_tool_by_filter(&project.tools, sel).cloned()
            };
            let tool = found.ok_or_else(|| format!("tool '{sel}' not found in {scope} library"))?;
            Ok(serde_json::to_value(&tool).map_err(|e| e.to_string())?)
        }
        "add" => {
            let cutter_type = arg_str(args, "cutter_type").unwrap_or("flat");
            let kind = CutterKind::from_slug(cutter_type)?;
            let diameter_arg = match args.get("diameter_mm").filter(|v| !v.is_null()) {
                Some(v) => Some(
                    v.as_f64()
                        .filter(|x| x.is_finite() && *x > 0.0)
                        .ok_or_else(|| "diameter_mm must be finite and > 0".to_string())?,
                ),
                None => None,
            };
            let tip_opt = match args.get("tip_diameter_mm").filter(|v| !v.is_null()) {
                Some(v) => Some(
                    v.as_f64()
                        .filter(|x| x.is_finite() && *x >= 0.0)
                        .ok_or_else(|| "tip_diameter_mm must be finite and >= 0".to_string())?,
                ),
                None => None,
            };
            let base_d = if kind == CutterKind::TaperedBallEndmill {
                tip_opt.or(diameter_arg).unwrap_or(6.0)
            } else {
                diameter_arg.unwrap_or(6.0)
            };
            let flute_len_opt = arg_f64(args, "flute_length_mm");
            let overall_len_opt = arg_f64(args, "overall_length_mm");
            let shank_opt = arg_f64(args, "shank_diameter_mm");
            let flutes_opt = arg_u32(args, "flutes");
            let cr_opt = arg_f64(args, "corner_radius_mm");
            let inc_ang_opt = arg_f64(args, "included_angle_deg");
            let taper_opt = arg_f64(args, "taper_angle_deg");
            let point_ang_opt = arg_f64(args, "point_angle_deg").or(inc_ang_opt);
            let outside_dia_opt = arg_f64(args, "outside_diameter_mm");
            let neck_dia_opt = arg_f64(args, "neck_diameter_mm");
            let neck_len_opt = arg_f64(args, "neck_length_mm");
            let pitch_opt = arg_f64(args, "pitch_mm");
            let teeth_opt = arg_u32(args, "teeth_count");
            let thread_ang_opt = arg_f64(args, "thread_angle_deg");
            let cutting_thick_opt = arg_f64(args, "cutting_thickness_mm").or(flute_len_opt);
            let side_ang_opt = arg_f64(args, "side_angle_deg");
            let cutting_h_opt = arg_f64(args, "cutting_height_mm").or(flute_len_opt);

            let mut geometry = CutterGeometry::default_for_kind(kind, base_d);
            match &mut geometry {
                CutterGeometry::FlatEndmill {
                    flute_length_mm,
                    overall_length_mm,
                    shank_diameter_mm,
                    flutes,
                    ..
                }
                | CutterGeometry::BallEndmill {
                    flute_length_mm,
                    overall_length_mm,
                    shank_diameter_mm,
                    flutes,
                    ..
                } => {
                    if let Some(v) = flute_len_opt {
                        *flute_length_mm = v;
                    }
                    if let Some(v) = overall_len_opt {
                        *overall_length_mm = v;
                    } else if flute_len_opt.is_some() {
                        *overall_length_mm = (*flute_length_mm * 2.5).max(38.0);
                    }
                    if let Some(v) = shank_opt {
                        *shank_diameter_mm = v;
                    }
                    if let Some(v) = flutes_opt {
                        *flutes = v;
                    }
                }
                CutterGeometry::TaperedBallEndmill {
                    tip_diameter_mm,
                    taper_angle_deg,
                    flute_length_mm,
                    overall_length_mm,
                    shank_diameter_mm,
                    flutes,
                } => {
                    if let Some(v) = taper_opt {
                        *taper_angle_deg = v;
                    }
                    let (_, z_tan) = CutterGeometry::tapered_ball_tangent_point_mm(
                        *tip_diameter_mm,
                        *taper_angle_deg,
                    );
                    if let Some(v) = flute_len_opt {
                        *flute_length_mm = v;
                    } else {
                        *flute_length_mm = flute_length_mm.max(z_tan + 0.5);
                    }
                    if let Some(v) = overall_len_opt {
                        *overall_length_mm = v;
                    } else if flute_len_opt.is_some() {
                        *overall_length_mm = (*flute_length_mm * 2.5).max(38.0);
                    }
                    if let Some(v) = shank_opt {
                        *shank_diameter_mm = v;
                    }
                    if let Some(v) = flutes_opt {
                        *flutes = v;
                    }
                }
                CutterGeometry::BullNoseEndmill {
                    corner_radius_mm,
                    flute_length_mm,
                    overall_length_mm,
                    shank_diameter_mm,
                    flutes,
                    ..
                } => {
                    if let Some(v) = cr_opt {
                        *corner_radius_mm = v;
                    }
                    if let Some(v) = flute_len_opt {
                        *flute_length_mm = v;
                    }
                    if let Some(v) = overall_len_opt {
                        *overall_length_mm = v;
                    } else if flute_len_opt.is_some() {
                        *overall_length_mm = (*flute_length_mm * 2.5).max(38.0);
                    }
                    if let Some(v) = shank_opt {
                        *shank_diameter_mm = v;
                    }
                    if let Some(v) = flutes_opt {
                        *flutes = v;
                    }
                }
                CutterGeometry::ChamferMill {
                    tip_diameter_mm,
                    included_angle_deg,
                    flute_length_mm,
                    overall_length_mm,
                    shank_diameter_mm,
                    flutes,
                    ..
                } => {
                    if let Some(v) = tip_opt {
                        *tip_diameter_mm = v;
                    }
                    if let Some(v) = inc_ang_opt {
                        *included_angle_deg = v;
                    }
                    if let Some(v) = flute_len_opt {
                        *flute_length_mm = v;
                    }
                    if let Some(v) = overall_len_opt {
                        *overall_length_mm = v;
                    } else if flute_len_opt.is_some() {
                        *overall_length_mm = (*flute_length_mm * 2.5).max(38.0);
                    }
                    if let Some(v) = shank_opt {
                        *shank_diameter_mm = v;
                    }
                    if let Some(v) = flutes_opt {
                        *flutes = v;
                    }
                }
                CutterGeometry::TwistDrill {
                    point_angle_deg,
                    flute_length_mm,
                    overall_length_mm,
                    shank_diameter_mm,
                    flutes,
                    ..
                } => {
                    if let Some(v) = point_ang_opt {
                        *point_angle_deg = v;
                    }
                    if let Some(v) = flute_len_opt {
                        *flute_length_mm = v;
                    }
                    if let Some(v) = overall_len_opt {
                        *overall_length_mm = v;
                    } else if flute_len_opt.is_some() {
                        *overall_length_mm = (*flute_length_mm * 1.6).max(60.0);
                    }
                    if let Some(v) = shank_opt {
                        *shank_diameter_mm = v;
                    }
                    if let Some(v) = flutes_opt {
                        *flutes = v;
                    }
                }
                CutterGeometry::FaceMill {
                    outside_diameter_mm,
                    corner_radius_mm,
                    flute_length_mm,
                    overall_length_mm,
                    shank_diameter_mm,
                    flutes,
                    ..
                } => {
                    if let Some(v) = outside_dia_opt {
                        *outside_diameter_mm = v;
                    }
                    if let Some(v) = cr_opt {
                        *corner_radius_mm = v;
                    }
                    if let Some(v) = flute_len_opt {
                        *flute_length_mm = v;
                    }
                    if let Some(v) = overall_len_opt {
                        *overall_length_mm = v;
                    } else {
                        *overall_length_mm = overall_length_mm.max(*flute_length_mm);
                    }
                    if let Some(v) = shank_opt {
                        *shank_diameter_mm = v;
                    }
                    if let Some(v) = flutes_opt {
                        *flutes = v;
                    }
                }
                CutterGeometry::ThreadMill {
                    neck_diameter_mm,
                    neck_length_mm,
                    pitch_mm,
                    teeth_count,
                    thread_angle_deg,
                    flute_length_mm,
                    overall_length_mm,
                    shank_diameter_mm,
                    flutes,
                    ..
                } => {
                    if let Some(v) = pitch_opt {
                        *pitch_mm = v;
                    }
                    if let Some(v) = teeth_opt {
                        *teeth_count = v;
                    }
                    if let Some(v) = thread_ang_opt {
                        *thread_angle_deg = v;
                    }
                    if let Some(v) = neck_dia_opt {
                        *neck_diameter_mm = v;
                    }
                    if let Some(v) = flute_len_opt {
                        *flute_length_mm = v;
                    } else if pitch_opt.is_some() || teeth_opt.is_some() {
                        *flute_length_mm = *pitch_mm * f64::from(*teeth_count);
                    }
                    if let Some(v) = neck_len_opt {
                        *neck_length_mm = v;
                    } else {
                        *neck_length_mm = neck_length_mm.max(*flute_length_mm + 1.0);
                    }
                    if let Some(v) = overall_len_opt {
                        *overall_length_mm = v;
                    } else {
                        *overall_length_mm = overall_length_mm.max(*neck_length_mm + 4.0);
                    }
                    if let Some(v) = shank_opt {
                        *shank_diameter_mm = v;
                    }
                    if let Some(v) = flutes_opt {
                        *flutes = v;
                    }
                }
                CutterGeometry::LollipopEndmill {
                    diameter_mm,
                    neck_diameter_mm,
                    neck_length_mm,
                    flute_length_mm,
                    overall_length_mm,
                    shank_diameter_mm,
                    flutes,
                } => {
                    if let Some(v) = neck_dia_opt {
                        *neck_diameter_mm = v;
                    }
                    if let Some(v) = flute_len_opt {
                        *flute_length_mm = v;
                    } else if neck_dia_opt.is_some() {
                        *flute_length_mm = CutterGeometry::lollipop_sphere_height_mm(
                            *diameter_mm,
                            *neck_diameter_mm,
                        );
                    }
                    if let Some(v) = neck_len_opt {
                        *neck_length_mm = v;
                    } else {
                        *neck_length_mm = neck_length_mm.max(*flute_length_mm + 1.0);
                    }
                    if let Some(v) = overall_len_opt {
                        *overall_length_mm = v;
                    } else {
                        *overall_length_mm = overall_length_mm.max(*neck_length_mm + 4.0);
                    }
                    if let Some(v) = shank_opt {
                        *shank_diameter_mm = v;
                    }
                    if let Some(v) = flutes_opt {
                        *flutes = v;
                    }
                }
                CutterGeometry::SlotMill {
                    cutting_thickness_mm,
                    corner_radius_mm,
                    neck_diameter_mm,
                    neck_length_mm,
                    overall_length_mm,
                    shank_diameter_mm,
                    flutes,
                    ..
                } => {
                    if let Some(v) = cutting_thick_opt {
                        *cutting_thickness_mm = v;
                    }
                    if let Some(v) = cr_opt {
                        *corner_radius_mm = v;
                    }
                    if let Some(v) = neck_dia_opt {
                        *neck_diameter_mm = v;
                    }
                    if let Some(v) = neck_len_opt {
                        *neck_length_mm = v;
                    } else {
                        *neck_length_mm = neck_length_mm.max(*cutting_thickness_mm + 1.0);
                    }
                    if let Some(v) = overall_len_opt {
                        *overall_length_mm = v;
                    } else {
                        *overall_length_mm = overall_length_mm.max(*neck_length_mm + 4.0);
                    }
                    if let Some(v) = shank_opt {
                        *shank_diameter_mm = v;
                    }
                    if let Some(v) = flutes_opt {
                        *flutes = v;
                    }
                }
                CutterGeometry::DovetailCutter {
                    diameter_mm,
                    side_angle_deg,
                    cutting_height_mm,
                    corner_radius_mm,
                    neck_diameter_mm,
                    neck_length_mm,
                    overall_length_mm,
                    shank_diameter_mm,
                    flutes,
                } => {
                    if let Some(v) = cutting_h_opt {
                        *cutting_height_mm = v;
                    }
                    if let Some(v) = side_ang_opt {
                        *side_angle_deg = v;
                    }
                    if let Some(v) = cr_opt {
                        *corner_radius_mm = v;
                    }
                    if let Some(v) = neck_dia_opt {
                        *neck_diameter_mm = v;
                    } else if cutting_h_opt.is_some() || side_ang_opt.is_some() || cr_opt.is_some()
                    {
                        let top_d = CutterGeometry::dovetail_top_diameter_mm(
                            *diameter_mm,
                            *side_angle_deg,
                            *cutting_height_mm,
                            *corner_radius_mm,
                        );
                        *neck_diameter_mm = (0.85 * top_d).max(0.0);
                    }
                    if let Some(v) = neck_len_opt {
                        *neck_length_mm = v;
                    } else {
                        *neck_length_mm = neck_length_mm.max(*cutting_height_mm + 1.0);
                    }
                    if let Some(v) = overall_len_opt {
                        *overall_length_mm = v;
                    } else {
                        *overall_length_mm = overall_length_mm.max(*neck_length_mm + 4.0);
                    }
                    if let Some(v) = shank_opt {
                        *shank_diameter_mm = v;
                    }
                    if let Some(v) = flutes_opt {
                        *flutes = v;
                    }
                }
            }

            let stickout = arg_f64(args, "stickout_mm")
                .or_else(|| arg_f64(args, "stickout_length_mm"))
                .unwrap_or_else(|| geometry.default_stickout_length_mm());

            let next_num = arg_u32(args, "tool_number").unwrap_or_else(|| {
                project
                    .tools
                    .iter()
                    .map(|t| t.tool_number)
                    .max()
                    .unwrap_or(0)
                    + 1
            });
            let id_str = arg_str(args, "tool")
                .or_else(|| arg_str(args, "id"))
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("tool_t{next_num}"));
            let name = arg_str(args, "name")
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| {
                    format!(
                        "T{next_num} {:.2}mm {cutter_type}",
                        geometry.cutting_diameter_mm()
                    )
                });

            let mut new_tool = Tool {
                id: ToolId(id_str.clone()),
                tool_number: next_num,
                length_offset_number: next_num,
                diameter_offset_number: next_num,
                name: name.clone(),
                vendor: None,
                product_id: None,
                native_unit: chip_math::DisplayUnit::Millimeter,
                geometry,
                stickout_length_mm: stickout,
                spindle_direction: chip_tools::SpindleDirection::Cw,
                default_coolant: chip_tools::CoolantMode::Flood,
                presets: Vec::new(),
            };
            new_tool
                .validate()
                .map_err(|e| format!("invalid tool geometry: {e}"))?;
            let mat = project.effective_workpiece_material();
            new_tool
                .presets
                .push(derive_preset_for_material(&new_tool, &mat, None));

            if scope == "global" {
                let path = ctx
                    .user_global_tools_path()
                    .ok_or_else(|| "cannot resolve user global tool library path".to_string())?;
                let mut lib = load_user_global_tool_library_from(&path).unwrap_or_default();
                lib.tools.push(new_tool.clone());
                let builtins = chip_machines::builtin_global_tool_ids();
                save_user_global_tool_library_to(&lib, &path, &builtins)
                    .map_err(|e| format!("failed to save global tools: {e}"))?;
            } else {
                project.tools.push(new_tool.clone());
            }

            Ok(
                json!({ "added_tool_id": id_str, "tool_number": next_num, "name": name, "scope": scope }),
            )
        }
        "edit" => {
            let sel = req_str(args, "tool")?;
            let idx = project
                .tools
                .iter()
                .position(|t| {
                    t.id.0.eq_ignore_ascii_case(sel)
                        || t.name.eq_ignore_ascii_case(sel)
                        || format!("t{}", t.tool_number).eq_ignore_ascii_case(sel)
                        || t.tool_number.to_string() == sel
                })
                .ok_or_else(|| format!("tool '{sel}' not found in project"))?;
            let mut edited = project.tools[idx].clone();
            if let Some(name) = arg_str(args, "name") {
                edited.name = name.to_string();
            }
            if let Some(num) = arg_u32(args, "tool_number") {
                edited.tool_number = num;
                edited.length_offset_number = num;
                edited.diameter_offset_number = num;
            }
            if let Some(st) =
                arg_f64(args, "stickout_mm").or_else(|| arg_f64(args, "stickout_length_mm"))
            {
                edited.stickout_length_mm = st;
            }
            apply_mcp_tool_geometry_edits(&mut edited.geometry, args);
            edited
                .validate()
                .map_err(|e| format!("invalid edited tool geometry: {e}"))?;
            let resp = json!({
                "updated_tool_id": edited.id.0,
                "tool_number": edited.tool_number,
                "name": edited.name,
                "geometry": edited.geometry,
            });
            project.tools[idx] = edited;
            Ok(resp)
        }
        "duplicate" => {
            let sel = req_str(args, "tool")?;
            let orig = find_tool_by_filter(&project.tools, sel)
                .ok_or_else(|| format!("tool '{sel}' not found in project"))?
                .clone();
            let next_num = project
                .tools
                .iter()
                .map(|t| t.tool_number)
                .max()
                .unwrap_or(0)
                + 1;
            let mut copy = orig;
            copy.id = ToolId(format!("{}_copy_{next_num}", copy.id.0));
            copy.tool_number = next_num;
            copy.name = format!("{} (Copy)", copy.name);
            let cid = copy.id.0.clone();
            project.tools.push(copy);
            Ok(json!({ "duplicated_tool_id": cid, "tool_number": next_num }))
        }
        "remove" => {
            let sel = req_str(args, "tool")?;
            let target_id = find_tool_by_filter(&project.tools, sel)
                .map(|t| t.id.clone())
                .ok_or_else(|| format!("tool '{sel}' not found in project"))?;
            let referenced = project.setups.iter().any(|s| {
                s.operations
                    .iter()
                    .any(|o| o.tool_id.as_ref() == Some(&target_id))
            });
            if referenced {
                return Err(format!(
                    "tool '{}' is referenced by an operation; reassign or remove the operation first",
                    target_id.0
                ));
            }
            project.tools.retain(|t| t.id != target_id);
            Ok(json!({ "removed_tool_id": target_id.0 }))
        }
        "prune_unused" => {
            let before = project.tools.len();
            project.tools.retain(|t| {
                project.setups.iter().any(|s| {
                    s.operations
                        .iter()
                        .any(|o| o.tool_id.as_ref() == Some(&t.id))
                })
            });
            let pruned = before - project.tools.len();
            Ok(json!({ "pruned_count": pruned, "remaining_tools": project.tools.len() }))
        }
        "sync_from_machine" => {
            let machine = resolve_machine_for_session(project, ctx, None)?;
            let mut added = 0usize;
            for t in &machine.tools {
                if !project.tools.iter().any(|existing| existing.id == t.id) {
                    project.ensure_tool_embedded(t);
                    added += 1;
                }
            }
            Ok(json!({
                "machine_id": machine.id,
                "added_count": added,
                "total_project_tools": project.tools.len(),
            }))
        }
        "import_fusion" => {
            let path = PathBuf::from(req_str(args, "fusion_path")?);
            let lib_name = arg_str(args, "name");
            let report = import_fusion_library_path(&path, lib_name).map_err(|e| {
                format!(
                    "failed to import Fusion 360 tools '{}': {e}",
                    path.display()
                )
            })?;
            let imported_tools = report.library.tools.clone();
            let imported_preset_count: usize = imported_tools.iter().map(|t| t.presets.len()).sum();
            let mut imported = 0usize;
            for t in &imported_tools {
                project.ensure_tool_embedded(t);
                imported += 1;
            }
            Ok(json!({
                "imported_count": imported,
                "imported_preset_count": imported_preset_count,
                "warning_count": report.warnings.len(),
                "warnings": report.warnings,
                "imported_tools": imported_tools,
                "library": report.library,
                "total_project_tools": project.tools.len(),
            }))
        }
        "add_preset" => {
            let sel = req_str(args, "tool")?;
            let mat_id = arg_str(args, "material_id")
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| project.effective_workpiece_material().id);
            let mat = builtin_workpiece_material_by_id(&mat_id)
                .unwrap_or_else(|| project.effective_workpiece_material());
            let idx = project
                .tools
                .iter()
                .position(|t| {
                    t.id.0.eq_ignore_ascii_case(sel)
                        || t.name.eq_ignore_ascii_case(sel)
                        || format!("t{}", t.tool_number).eq_ignore_ascii_case(sel)
                })
                .ok_or_else(|| format!("tool '{sel}' not found in project"))?;
            let preset = derive_preset_for_material(&project.tools[idx], &mat, None);
            let pid = preset.id.clone();
            let preset_json = serde_json::to_value(&preset).map_err(|e| e.to_string())?;
            project.tools[idx].presets.push(preset);
            Ok(json!({
                "tool_id": project.tools[idx].id.0,
                "added_preset_id": pid,
                "material_id": mat.id,
                "preset": preset_json,
            }))
        }
        other => Err(format!("unsupported tools_manage action '{other}'")),
    }
}

fn apply_mcp_tool_geometry_edits(geom: &mut CutterGeometry, args: &Value) {
    let dia = arg_f64(args, "diameter_mm");
    let tip = arg_f64(args, "tip_diameter_mm");
    let inc_ang = arg_f64(args, "included_angle_deg");
    let taper_ang = arg_f64(args, "taper_angle_deg");
    let cr = arg_f64(args, "corner_radius_mm");
    let fl = arg_f64(args, "flute_length_mm");
    let oal = arg_f64(args, "overall_length_mm");
    let shank = arg_f64(args, "shank_diameter_mm");
    let flutes_arg = arg_u32(args, "flutes");

    match geom {
        CutterGeometry::FlatEndmill {
            diameter_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        }
        | CutterGeometry::BallEndmill {
            diameter_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        } => {
            if let Some(v) = dia {
                *diameter_mm = v;
            }
            if let Some(v) = fl {
                *flute_length_mm = v;
            }
            if let Some(v) = oal {
                *overall_length_mm = v;
            }
            if let Some(v) = shank {
                *shank_diameter_mm = v;
            }
            if let Some(v) = flutes_arg {
                *flutes = v;
            }
        }
        CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm,
            taper_angle_deg,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        } => {
            if let Some(v) = tip.or(dia) {
                *tip_diameter_mm = v;
            }
            if let Some(v) = taper_ang {
                *taper_angle_deg = v;
            }
            if let Some(v) = fl {
                *flute_length_mm = v;
            }
            if let Some(v) = oal {
                *overall_length_mm = v;
            }
            if let Some(v) = shank {
                *shank_diameter_mm = v;
            }
            if let Some(v) = flutes_arg {
                *flutes = v;
            }
        }
        CutterGeometry::BullNoseEndmill {
            diameter_mm,
            corner_radius_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        } => {
            if let Some(v) = dia {
                *diameter_mm = v;
            }
            if let Some(v) = cr {
                *corner_radius_mm = v;
            }
            if let Some(v) = fl {
                *flute_length_mm = v;
            }
            if let Some(v) = oal {
                *overall_length_mm = v;
            }
            if let Some(v) = shank {
                *shank_diameter_mm = v;
            }
            if let Some(v) = flutes_arg {
                *flutes = v;
            }
        }
        CutterGeometry::ChamferMill {
            diameter_mm,
            tip_diameter_mm,
            included_angle_deg,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        } => {
            if let Some(v) = dia {
                *diameter_mm = v;
            }
            if let Some(v) = tip {
                *tip_diameter_mm = v;
            }
            if let Some(v) = inc_ang {
                *included_angle_deg = v;
            }
            if let Some(v) = fl {
                *flute_length_mm = v;
            }
            if let Some(v) = oal {
                *overall_length_mm = v;
            }
            if let Some(v) = shank {
                *shank_diameter_mm = v;
            }
            if let Some(v) = flutes_arg {
                *flutes = v;
            }
        }
        CutterGeometry::TwistDrill {
            diameter_mm,
            point_angle_deg,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
        } => {
            if let Some(v) = dia {
                *diameter_mm = v;
            }
            if let Some(v) = inc_ang {
                *point_angle_deg = v;
            }
            if let Some(v) = fl {
                *flute_length_mm = v;
            }
            if let Some(v) = oal {
                *overall_length_mm = v;
            }
            if let Some(v) = shank {
                *shank_diameter_mm = v;
            }
            if let Some(v) = flutes_arg {
                *flutes = v;
            }
        }
        CutterGeometry::FaceMill {
            cutting_diameter_mm,
            corner_radius_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        } => {
            if let Some(v) = dia {
                *cutting_diameter_mm = v;
            }
            if let Some(v) = cr {
                *corner_radius_mm = v;
            }
            if let Some(v) = fl {
                *flute_length_mm = v;
            }
            if let Some(v) = oal {
                *overall_length_mm = v;
            }
            if let Some(v) = shank {
                *shank_diameter_mm = v;
            }
            if let Some(v) = flutes_arg {
                *flutes = v;
            }
        }
        CutterGeometry::ThreadMill {
            diameter_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        }
        | CutterGeometry::LollipopEndmill {
            diameter_mm,
            flute_length_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        } => {
            if let Some(v) = dia {
                *diameter_mm = v;
            }
            if let Some(v) = fl {
                *flute_length_mm = v;
            }
            if let Some(v) = oal {
                *overall_length_mm = v;
            }
            if let Some(v) = shank {
                *shank_diameter_mm = v;
            }
            if let Some(v) = flutes_arg {
                *flutes = v;
            }
        }
        CutterGeometry::SlotMill {
            diameter_mm,
            cutting_thickness_mm,
            corner_radius_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        } => {
            if let Some(v) = dia {
                *diameter_mm = v;
            }
            if let Some(v) = fl {
                *cutting_thickness_mm = v;
            }
            if let Some(v) = cr {
                *corner_radius_mm = v;
            }
            if let Some(v) = oal {
                *overall_length_mm = v;
            }
            if let Some(v) = shank {
                *shank_diameter_mm = v;
            }
            if let Some(v) = flutes_arg {
                *flutes = v;
            }
        }
        CutterGeometry::DovetailCutter {
            diameter_mm,
            cutting_height_mm,
            corner_radius_mm,
            overall_length_mm,
            shank_diameter_mm,
            flutes,
            ..
        } => {
            if let Some(v) = dia {
                *diameter_mm = v;
            }
            if let Some(v) = fl {
                *cutting_height_mm = v;
            }
            if let Some(v) = cr {
                *corner_radius_mm = v;
            }
            if let Some(v) = oal {
                *overall_length_mm = v;
            }
            if let Some(v) = shank {
                *shank_diameter_mm = v;
            }
            if let Some(v) = flutes_arg {
                *flutes = v;
            }
        }
    }
}

pub(crate) fn tool_tools_calc(args: &Value) -> Result<Value, String> {
    let diameter = arg_f64(args, "diameter_mm")
        .filter(|&d| d > 0.0)
        .ok_or_else(|| "diameter_mm must be > 0".to_string())?;
    let flutes = arg_u32(args, "flutes").unwrap_or(2).max(1);
    let rpm = if let Some(val) = args.get("rpm").filter(|v| !v.is_null()) {
        val.as_f64()
            .filter(|&v| v.is_finite() && v > 0.0)
            .ok_or_else(|| "invalid rpm: must be finite and > 0".to_string())?
    } else if let Some(val) = args.get("surface_speed_m_min").filter(|v| !v.is_null()) {
        let vc = val
            .as_f64()
            .filter(|&v| v.is_finite() && v > 0.0)
            .ok_or_else(|| "invalid surface_speed_m_min: must be finite and > 0".to_string())?;
        rpm_from_surface_speed(vc, diameter).unwrap_or(12_000.0)
    } else if let Some(val) = args.get("sfm").filter(|v| !v.is_null()) {
        let sfm = val
            .as_f64()
            .filter(|&v| v.is_finite() && v > 0.0)
            .ok_or_else(|| "invalid sfm: must be finite and > 0".to_string())?;
        rpm_from_surface_speed(sfm * 0.3048, diameter).unwrap_or(12_000.0)
    } else {
        12_000.0
    };
    let vc_m_min = surface_speed_from_rpm(rpm, diameter).unwrap_or(0.0);
    let sfm = vc_m_min / 0.3048;
    let (chipload, base_feed) = if let Some(val) = args.get("feed_mm_min").filter(|v| !v.is_null())
    {
        let vf = val
            .as_f64()
            .filter(|&v| v.is_finite() && v > 0.0)
            .ok_or_else(|| "invalid feed_mm_min: must be finite and > 0".to_string())?;
        let fz = chipload_from_feed(rpm, flutes, vf)
            .ok_or_else(|| "unable to derive chipload from feed_mm_min".to_string())?;
        (fz, vf)
    } else if let Some(val) = args.get("chipload_mm").filter(|v| !v.is_null()) {
        let fz = val
            .as_f64()
            .filter(|&v| v.is_finite() && v > 0.0)
            .ok_or_else(|| "invalid chipload_mm: must be finite and > 0".to_string())?;
        let vf = feed_from_chipload(rpm, flutes, fz);
        (fz, vf)
    } else {
        let fz = 0.03;
        let vf = feed_from_chipload(rpm, flutes, fz);
        (fz, vf)
    };
    let max_thinning_mult = arg_f64(args, "max_thinning_mult").unwrap_or(2.5);
    if !max_thinning_mult.is_finite() || max_thinning_mult < 1.0 {
        return Err("max_thinning_mult must be finite and >= 1.0".to_string());
    }

    let thinning = arg_f64(args, "ae_mm").map(|ae| {
        let adaptive_feed =
            compute_adaptive_thinning_feed(diameter, ae, base_feed, max_thinning_mult);
        let hint = compute_radial_chip_thinning(diameter, ae, chipload, base_feed);
        let (thinning_active, thickness_ratio, actual_hex_mm, uncapped_hint_feed_mm_min) =
            match hint {
                Some(h) => (
                    true,
                    h.thickness_ratio,
                    h.actual_hex_mm,
                    h.compensated_feed_mm_min,
                ),
                None => (false, 1.0, chipload, base_feed),
            };
        let applied_multiplier = if base_feed > 1e-9 {
            adaptive_feed / base_feed
        } else {
            1.0
        };
        let eff_fz = chipload_from_feed(rpm, flutes, adaptive_feed);
        json!({
            "ae_mm": ae,
            "ae_pct_of_diameter": (ae / diameter) * 100.0,
            "thinning_active": thinning_active,
            "thickness_ratio": thickness_ratio,
            "actual_hex_mm": actual_hex_mm,
            "max_thinning_mult": max_thinning_mult,
            "applied_multiplier": applied_multiplier,
            "compensated_feed_mm_min": adaptive_feed,
            "uncapped_hint_feed_mm_min": uncapped_hint_feed_mm_min,
            "effective_chipload_mm": eff_fz,
        })
    });

    Ok(json!({
        "diameter_mm": diameter,
        "flutes": flutes,
        "rpm": rpm,
        "surface_speed_m_min": vc_m_min,
        "sfm": sfm,
        "chipload_mm": chipload,
        "feed_mm_min": base_feed,
        "lead_feed_mm_min": 0.8 * base_feed,
        "ramp_feed_mm_min": 0.5 * base_feed,
        "plunge_feed_mm_min": (base_feed / 3.0).max(10.0),
        "chip_thinning": thinning,
    }))
}

pub(crate) fn tool_tools_match_preset(
    project: &ProjectDocument,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let sel = req_str(args, "tool")?;
    let scope = arg_str(args, "scope").unwrap_or("project");
    let tool = if scope == "global" {
        let cat = load_global_catalog_for_session(ctx, project.machine_id.as_deref());
        find_tool_by_filter(&cat.library.tools, sel).cloned()
    } else {
        find_tool_by_filter(&project.tools, sel).cloned()
    }
    .ok_or_else(|| format!("tool '{sel}' not found in {scope} library"))?;

    let mat = match arg_str(args, "material") {
        Some(mid) => builtin_workpiece_material_by_id(mid)
            .ok_or_else(|| format!("unknown workpiece material '{mid}'"))?,
        None => project.effective_workpiece_material(),
    };

    let matched = match_best_preset_with_quality(&tool, &mat);
    let derived = derive_preset_for_material(&tool, &mat, None);

    Ok(json!({
        "tool_id": tool.id.0,
        "tool_name": tool.name,
        "material_id": mat.id,
        "material_name": mat.name,
        "matched_preset": matched.map(|m| json!({
            "quality": format!("{:?}", m.quality),
            "preset": m.preset,
        })),
        "derived_preset": derived,
    }))
}

pub(crate) fn tool_materials_list() -> Result<Value, String> {
    let mats: Vec<Value> = builtin_workpiece_materials()
        .iter()
        .map(|m| {
            json!({
                "id": m.id,
                "name": m.name,
                "category": format!("{:?}", m.category),
                "recommended_sfm_range_m_min": m.recommended_sfm_range_m_min,
                "max_recommended_chipload_factor": m.max_recommended_chipload_factor,
                "specific_cutting_energy_w_s_mm3": m.specific_cutting_energy_w_s_mm3,
                "preferred_coolant": format!("{:?}", m.preferred_coolant),
            })
        })
        .collect();
    Ok(json!({ "count": mats.len(), "materials": mats }))
}

pub(crate) fn tool_machines_manage(ctx: &McpSessionContext, args: &Value) -> Result<Value, String> {
    let action = req_str(args, "action")?;
    let user_dir = ctx.user_machines_dir();
    match action {
        "list" => {
            let machines =
                load_available_machines_in(user_dir.as_deref(), ctx.project_dir.as_deref());
            let items: Vec<Value> = machines
                .iter()
                .map(|m| {
                    json!({
                        "id": m.id,
                        "name": m.name,
                        "is_builtin": m.is_builtin,
                        "default_post_profile": m.default_post_profile,
                        "travel_mm": [m.travel_mm.x_mm, m.travel_mm.y_mm, m.travel_mm.z_mm],
                        "spindle_rpm": [m.spindle.min_rpm, m.spindle.max_rpm],
                        "spindle_power_watts": m.spindle.power_watts,
                        "tool_count": m.tools.len(),
                    })
                })
                .collect();
            Ok(json!({ "count": items.len(), "machines": items }))
        }
        "inspect" => {
            let id = req_str(args, "id")?;
            let m =
                resolve_machine_definition_in(id, user_dir.as_deref(), ctx.project_dir.as_deref())
                    .map_err(|e| format!("failed to resolve machine '{id}': {e}"))?;
            Ok(serde_json::to_value(&m).map_err(|e| e.to_string())?)
        }
        "clone" => {
            let src_id = req_str(args, "id")?;
            let new_id = req_str(args, "new_id")?;
            let src = resolve_machine_definition_in(
                src_id,
                user_dir.as_deref(),
                ctx.project_dir.as_deref(),
            )
            .map_err(|e| format!("failed to resolve source machine '{src_id}': {e}"))?;
            let dir = user_dir
                .as_deref()
                .ok_or_else(|| "cannot resolve user machines directory".to_string())?;
            let name = arg_str(args, "name")
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("{} (Custom)", src.name));
            let cloned = clone_machine_definition(&src, new_id, &name)
                .map_err(|e| format!("clone machine failed: {e}"))?;
            save_user_machine_in(&cloned, dir)
                .map_err(|e| format!("failed to save cloned machine: {e}"))?;
            Ok(json!({ "cloned_id": cloned.id, "name": cloned.name }))
        }
        "edit" => {
            let id = req_str(args, "id")?;
            if is_builtin_machine_id(id) {
                return Err(format!(
                    "built-in machine '{id}' is strictly read-only; clone it first"
                ));
            }
            let dir = user_dir
                .as_deref()
                .ok_or_else(|| "cannot resolve user machines directory".to_string())?;
            let mut m = resolve_machine_definition_in(id, Some(dir), ctx.project_dir.as_deref())
                .map_err(|e| format!("machine '{id}' not found: {e}"))?;
            if let Some(name) = arg_str(args, "name") {
                m.name = name.to_string();
            }
            if let Some(max_rpm) = arg_f64(args, "max_rpm") {
                m.spindle.max_rpm = max_rpm;
            }
            if let Some(min_rpm) = arg_f64(args, "min_rpm") {
                m.spindle.min_rpm = min_rpm;
            }
            if let Some(watts) = arg_f64(args, "power_watts") {
                m.spindle.power_watts = Some(watts);
            }
            if let Some(travel_xyz) = arg_vec3(args, "travel_mm")? {
                m.travel_mm.x_mm = travel_xyz[0];
                m.travel_mm.y_mm = travel_xyz[1];
                m.travel_mm.z_mm = travel_xyz[2];
            }
            if let Some(tx) = arg_f64(args, "travel_x_mm") {
                m.travel_mm.x_mm = tx;
            }
            if let Some(ty) = arg_f64(args, "travel_y_mm") {
                m.travel_mm.y_mm = ty;
            }
            if let Some(tz) = arg_f64(args, "travel_z_mm") {
                m.travel_mm.z_mm = tz;
            }
            m.validate().map_err(|e| format!("invalid machine: {e}"))?;
            save_user_machine_in(&m, dir).map_err(|e| format!("save machine failed: {e}"))?;
            Ok(json!({
                "updated_machine_id": m.id,
                "name": m.name,
                "travel_mm": [m.travel_mm.x_mm, m.travel_mm.y_mm, m.travel_mm.z_mm],
            }))
        }
        "delete" => {
            let id = req_str(args, "id")?;
            let dir = user_dir
                .as_deref()
                .ok_or_else(|| "cannot resolve user machines directory".to_string())?;
            delete_user_machine_in(id, dir).map_err(|e| format!("delete machine failed: {e}"))?;
            Ok(json!({ "deleted_machine_id": id }))
        }
        "export" => {
            let id = req_str(args, "id")?;
            let path = PathBuf::from(req_str(args, "path")?);
            let m =
                resolve_machine_definition_in(id, user_dir.as_deref(), ctx.project_dir.as_deref())
                    .map_err(|e| format!("machine '{id}' not found: {e}"))?;
            export_machine_to_path(&m, &path).map_err(|e| format!("export failed: {e}"))?;
            Ok(json!({ "exported_machine_id": m.id, "path": path.display().to_string() }))
        }
        "import" => {
            let path = PathBuf::from(req_str(args, "path")?);
            let dir = user_dir
                .as_deref()
                .ok_or_else(|| "cannot resolve user machines directory".to_string())?;
            let existing: Vec<String> =
                load_available_machines_in(Some(dir), ctx.project_dir.as_deref())
                    .into_iter()
                    .map(|m| m.id)
                    .collect();
            let imported =
                import_machine_from_path_in(&path, dir, &existing, arg_str(args, "new_id"))
                    .map_err(|e| format!("import machine failed: {e}"))?;
            Ok(json!({ "imported_machine_id": imported.id, "name": imported.name }))
        }
        other => Err(format!("unsupported machines_manage action '{other}'")),
    }
}

pub(crate) fn tool_posts_manage(ctx: &McpSessionContext, args: &Value) -> Result<Value, String> {
    let action = req_str(args, "action")?;
    let user_dir = ctx.user_posts_dir();
    match action {
        "list" => {
            let posts =
                load_available_post_profiles_in(user_dir.as_deref(), ctx.project_dir.as_deref());
            let items: Vec<Value> = posts
                .iter()
                .map(|p| {
                    json!({
                        "id": p.id,
                        "name": p.name,
                        "is_builtin": is_builtin_post_id(&p.id),
                        "file_extension": p.extension,
                        "units": format!("{:?}", p.units),
                    })
                })
                .collect();
            Ok(json!({ "count": items.len(), "posts": items }))
        }
        "inspect" => {
            let id = req_str(args, "id")?;
            let all =
                load_available_post_profiles_in(user_dir.as_deref(), ctx.project_dir.as_deref());
            let found = all
                .into_iter()
                .find(|p| p.id.eq_ignore_ascii_case(id))
                .or_else(|| resolve_post_profile(id, ctx.project_dir.as_deref()).ok())
                .ok_or_else(|| format!("post profile '{id}' not found"))?;
            Ok(serde_json::to_value(&found).map_err(|e| e.to_string())?)
        }
        "clone" => {
            let src_id = req_str(args, "id")?;
            let new_id = req_str(args, "new_id")?;
            let dir = user_dir
                .as_deref()
                .ok_or_else(|| "cannot resolve user posts directory".to_string())?;
            let all = load_available_post_profiles_in(Some(dir), ctx.project_dir.as_deref());
            let src = all
                .into_iter()
                .find(|p| p.id.eq_ignore_ascii_case(src_id))
                .ok_or_else(|| format!("source post '{src_id}' not found"))?;
            let name = arg_str(args, "name")
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("{} (Custom)", src.name));
            let cloned = clone_post_profile(&src, new_id, &name)
                .map_err(|e| format!("clone post failed: {e}"))?;
            save_user_post_profile_in(&cloned, dir)
                .map_err(|e| format!("save cloned post failed: {e}"))?;
            Ok(json!({ "cloned_post_id": cloned.id, "name": cloned.name }))
        }
        "edit" => {
            let id = req_str(args, "id")?;
            if is_builtin_post_id(id) {
                return Err(format!(
                    "built-in post profile '{id}' is strictly read-only; clone it first"
                ));
            }
            let dir = user_dir
                .as_deref()
                .ok_or_else(|| "cannot resolve user posts directory".to_string())?;
            let mut p = load_available_post_profiles_in(Some(dir), ctx.project_dir.as_deref())
                .into_iter()
                .find(|x| x.id.eq_ignore_ascii_case(id))
                .ok_or_else(|| format!("custom post '{id}' not found"))?;
            if let Some(name) = arg_str(args, "name") {
                p.name = name.to_string();
            }
            if let Some(ext) = arg_str(args, "extension") {
                p.extension = ext.trim_start_matches('.').to_string();
            }
            if let Some(u) = arg_str(args, "units") {
                p.units = match DisplayUnit::parse(u)? {
                    DisplayUnit::Inch => PostUnits::Inch,
                    DisplayUnit::Millimeter => PostUnits::Mm,
                };
            }
            if let Some(dec) = arg_usize(args, "coord_decimals") {
                if dec == 0 || dec > 6 {
                    return Err(format!("invalid coord_decimals '{dec}'; expected 1..=6"));
                }
                p.coord_decimals = dec;
            }
            save_user_post_profile_in(&p, dir).map_err(|e| format!("save post failed: {e}"))?;
            Ok(json!({
                "updated_post_id": p.id,
                "name": p.name,
                "coord_decimals": p.coord_decimals,
            }))
        }
        "delete" => {
            let id = req_str(args, "id")?;
            let dir = user_dir
                .as_deref()
                .ok_or_else(|| "cannot resolve user posts directory".to_string())?;
            delete_user_post_profile_in(id, dir).map_err(|e| format!("delete post failed: {e}"))?;
            Ok(json!({ "deleted_post_id": id }))
        }
        "export" => {
            let id = req_str(args, "id")?;
            let path = PathBuf::from(req_str(args, "path")?);
            let p =
                load_available_post_profiles_in(user_dir.as_deref(), ctx.project_dir.as_deref())
                    .into_iter()
                    .find(|x| x.id.eq_ignore_ascii_case(id))
                    .ok_or_else(|| format!("post '{id}' not found"))?;
            export_post_profile_to_path(&p, &path)
                .map_err(|e| format!("export post failed: {e}"))?;
            Ok(json!({ "exported_post_id": p.id, "path": path.display().to_string() }))
        }
        "import" => {
            let path = PathBuf::from(req_str(args, "path")?);
            let dir = user_dir
                .as_deref()
                .ok_or_else(|| "cannot resolve user posts directory".to_string())?;
            let existing: Vec<String> =
                load_available_post_profiles_in(Some(dir), ctx.project_dir.as_deref())
                    .into_iter()
                    .map(|p| p.id)
                    .collect();
            let imported = import_post_profile_from_path_in(&path, dir, &existing)
                .map_err(|e| format!("import post failed: {e}"))?;
            Ok(json!({ "imported_post_id": imported.id, "name": imported.name }))
        }
        other => Err(format!("unsupported posts_manage action '{other}'")),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn mcp_tools_manage_add_supports_all_specialty_cutters_micro_bull_nose_and_rejects_unknown() {
        let mut proj = ProjectDocument::new("MCP Cutter Parity");
        let ctx = McpSessionContext::default();

        let cases = [
            ("thread-mill", CutterKind::ThreadMill, 8.0),
            ("lollipop-cutter", CutterKind::LollipopEndmill, 8.0),
            ("slot-mill", CutterKind::SlotMill, 10.0),
            ("dovetail-cutter", CutterKind::DovetailCutter, 10.0),
            ("face-mill", CutterKind::FaceMill, 12.0),
            ("twist-drill", CutterKind::TwistDrill, 6.0),
            ("bull-nose", CutterKind::BullNoseEndmill, 0.15),
        ];

        for (slug, expected_kind, dia) in cases {
            let tid = format!("mcp_{}", slug.replace('-', "_"));
            let res = tool_tools_manage(
                &mut proj,
                &ctx,
                &json!({
                    "action": "add",
                    "tool": tid,
                    "cutter_type": slug,
                    "diameter_mm": dia,
                }),
            )
            .unwrap_or_else(|e| panic!("MCP add failed for {slug}: {e}"));
            let added_id = res["added_tool_id"].as_str().unwrap();
            let tool = proj.tools.iter().find(|t| t.id.0 == added_id).unwrap();
            assert_eq!(tool.geometry.kind(), expected_kind);
            assert!((tool.geometry.cutting_diameter_mm() - dia).abs() < 1e-12);
            tool.validate().unwrap();
            if let CutterGeometry::BullNoseEndmill {
                diameter_mm,
                corner_radius_mm,
                ..
            } = tool.geometry
            {
                assert!(corner_radius_mm > 0.0 && corner_radius_mm < 0.5 * diameter_mm);
            }
            if let CutterGeometry::LollipopEndmill {
                diameter_mm,
                neck_diameter_mm,
                flute_length_mm,
                ..
            } = tool.geometry
            {
                let expected =
                    CutterGeometry::lollipop_sphere_height_mm(diameter_mm, neck_diameter_mm);
                assert!((flute_length_mm - expected).abs() < 1e-12);
            }
            if let CutterGeometry::FaceMill {
                cutting_diameter_mm,
                outside_diameter_mm,
                ..
            } = tool.geometry
            {
                assert!((outside_diameter_mm - (cutting_diameter_mm + 2.0)).abs() < 1e-12);
            }
            if let CutterGeometry::TwistDrill {
                flutes,
                point_angle_deg,
                ..
            } = tool.geometry
            {
                assert_eq!(flutes, 2);
                assert!((point_angle_deg - 118.0).abs() < 1e-12);
            }
        }

        // Unknown cutter type must fail explicitly (never silently fall back to FlatEndmill!)
        let err = tool_tools_manage(
            &mut proj,
            &ctx,
            &json!({
                "action": "add",
                "cutter_type": "plasma_torch",
                "diameter_mm": 6.0,
            }),
        )
        .unwrap_err();
        assert!(err.contains("cutter-kind"));
    }
}
