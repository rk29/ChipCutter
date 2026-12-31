//! Global & project tool libraries, coupled SFM/chipload/chip-thinning calculator,
//! preset matching, workpiece materials, machines, and post-processor profile management.

use std::path::PathBuf;

use chip_machines::{
    MachineDefinition, MachineLibraryCommand, MachineLibraryError, MachineLibraryOutcome,
    MachineLibrarySession, PostSwitchGCodePolicy, check_post_switch_gcode_divergence,
    export_machine_to_path, is_builtin_machine_id, load_available_machines_in,
    resolve_machine_definition_in,
};
use chip_math::DisplayUnit;
use chip_post::{
    PostProfile, PostProfileCommand, PostProfileOutcome, PostProfileSession, PostProfileSource,
    PostUnits, export_post_profile_to_path, is_builtin_post_id, load_available_post_profiles_in,
    resolve_post_profile,
};
use chip_project::{
    CommandOutcome, MachineRef, PostProfileRef, ProjectCommand, ProjectDocument, ProjectSession,
    resolve_effective_machine_gcode_in, resolve_machine_default_post_profile_in,
    resolve_post_profile_ref_in,
};
use chip_tools::{
    CutterGeometry, CutterKind, CuttingPreset, Tool, ToolId, ToolLibraryCommand,
    ToolLibraryOutcome, ToolLibrarySession, builtin_workpiece_material_by_id,
    builtin_workpiece_materials, chipload_from_feed, compute_adaptive_thinning_feed,
    compute_radial_chip_thinning, derive_preset_for_material, feed_from_chipload,
    import_fusion_library_path, match_best_preset_with_quality, rpm_from_surface_speed,
    surface_speed_from_rpm,
};
use serde_json::{Value, json};

use super::{
    LoadedCadAssets, McpSessionContext, arg_bool, arg_f64, arg_str, arg_u32, arg_usize, arg_vec3,
    build_command_query_context, find_tool_by_filter, load_global_catalog_for_session, req_str,
    resolve_machine_for_session,
    workholding_helpers::{explicit_string_arg, opt_f64_strict},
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
    session: &mut ProjectSession,
    assets: &LoadedCadAssets,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let action = req_str(args, "action")?;
    let scope = arg_str(args, "scope").unwrap_or("project");

    match action {
        "list" => tool_tools_list(session.doc(), ctx, args),
        "inspect" => {
            let sel = req_str(args, "tool")?;
            let found = if scope == "global" {
                let machine = arg_str(args, "machine").or(session.doc().machine_id.as_deref());
                let cat = load_global_catalog_for_session(ctx, machine);
                find_tool_by_filter(&cat.library.tools, sel).cloned()
            } else {
                find_tool_by_filter(&session.doc().tools, sel).cloned()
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
                session
                    .doc()
                    .tools
                    .iter()
                    .map(|t| t.tool_number)
                    .max()
                    .unwrap_or(0)
                    + 1
            });
            let id_str =
                match explicit_string_arg(args, "tool")?.or(explicit_string_arg(args, "id")?) {
                    Some(explicit) => explicit,
                    None => {
                        let mut n = next_num;
                        loop {
                            let cand = format!("tool_t{n}");
                            if !session.doc().tools.iter().any(|t| t.id.0 == cand) {
                                break cand;
                            }
                            n += 1;
                        }
                    }
                };
            let name = match explicit_string_arg(args, "name")? {
                Some(explicit) => explicit,
                None => format!(
                    "T{next_num} {:.2}mm {cutter_type}",
                    geometry.cutting_diameter_mm()
                ),
            };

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
            let mat = session.doc().effective_workpiece_material();
            new_tool
                .presets
                .push(derive_preset_for_material(&new_tool, &mat, None));

            if scope == "global" {
                let path = ctx
                    .user_global_tools_path()
                    .ok_or_else(|| "cannot resolve user global tool library path".to_string())?;
                let builtins = chip_machines::builtin_global_tool_ids();
                let mut lib_session = ToolLibrarySession::load_or_empty(path, builtins)
                    .map_err(|e| format!("failed to load global tools: {e}"))?;
                let _ = lib_session
                    .execute(ToolLibraryCommand::UpsertTool {
                        tool: Box::new(new_tool),
                    })
                    .map_err(|e| format!("failed to save global tool: {e}"))?;
                Ok(json!({
                    "added_tool_id": id_str,
                    "tool_number": next_num,
                    "name": name,
                    "scope": scope,
                }))
            } else {
                let qctx = build_command_query_context(assets, ctx, None, None);
                let out = session
                    .execute_with_context(
                        ProjectCommand::AddProjectTool {
                            tool: Box::new(new_tool),
                            undo_label: None,
                        },
                        &qctx,
                    )
                    .map_err(|e| e.to_string())?;
                let CommandOutcome::ProjectToolAdded {
                    tool_id,
                    tool_name,
                    tool_count,
                } = out
                else {
                    unreachable!("AddProjectTool always yields ProjectToolAdded");
                };
                Ok(json!({
                    "added_tool_id": tool_id.0,
                    "tool_number": next_num,
                    "name": tool_name,
                    "scope": scope,
                    "tool_count": tool_count,
                }))
            }
        }
        "edit" => {
            let sel = req_str(args, "tool")?;
            if scope == "global" {
                let path = ctx
                    .user_global_tools_path()
                    .ok_or_else(|| "cannot resolve user global tool library path".to_string())?;
                let builtins = chip_machines::builtin_global_tool_ids();
                let mut lib_session = ToolLibrarySession::load_or_empty(path, builtins)
                    .map_err(|e| format!("failed to load global tools: {e}"))?;
                let catalog =
                    load_global_catalog_for_session(ctx, session.doc().machine_id.as_deref());
                let orig = find_tool_by_filter(&catalog.library.tools, sel)
                    .ok_or_else(|| format!("tool '{sel}' not found in global library"))?
                    .clone();
                let orig_id = orig.id.clone();
                let mut edited = orig;
                if let Some(new_id) = explicit_string_arg(args, "new_id")? {
                    edited.id = ToolId(new_id);
                }
                if let Some(name) = explicit_string_arg(args, "name")? {
                    edited.name = name;
                }
                if let Some(num) = arg_u32(args, "tool_number") {
                    edited.tool_number = num;
                    edited.length_offset_number = num;
                    edited.diameter_offset_number = num;
                }
                if let Some(st) = opt_f64_strict(args, "stickout_mm")?
                    .or(opt_f64_strict(args, "stickout_length_mm")?)
                {
                    edited.stickout_length_mm = st;
                }
                apply_mcp_tool_geometry_edits(&mut edited.geometry, args);
                if orig_id != edited.id {
                    let _ = lib_session
                        .execute(ToolLibraryCommand::RenameTool {
                            tool_id: orig_id,
                            new_id: Some(edited.id.clone()),
                            new_name: Some(edited.name.clone()),
                        })
                        .map_err(|e| e.to_string())?;
                }
                let _ = lib_session
                    .execute(ToolLibraryCommand::UpsertTool {
                        tool: Box::new(edited.clone()),
                    })
                    .map_err(|e| e.to_string())?;
                return Ok(json!({
                    "updated_tool_id": edited.id.0,
                    "tool_number": edited.tool_number,
                    "name": edited.name,
                    "geometry": edited.geometry,
                    "scope": scope,
                    "changed": true,
                }));
            }
            let orig = find_tool_by_filter(&session.doc().tools, sel)
                .ok_or_else(|| format!("tool '{sel}' not found in project"))?
                .clone();
            let orig_id = orig.id.clone();
            let mut edited = orig;
            if let Some(new_id) = explicit_string_arg(args, "new_id")? {
                edited.id = ToolId(new_id);
            }
            if let Some(name) = explicit_string_arg(args, "name")? {
                edited.name = name;
            }
            if let Some(num) = arg_u32(args, "tool_number") {
                edited.tool_number = num;
                edited.length_offset_number = num;
                edited.diameter_offset_number = num;
            }
            if let Some(st) =
                opt_f64_strict(args, "stickout_mm")?.or(opt_f64_strict(args, "stickout_length_mm")?)
            {
                edited.stickout_length_mm = st;
            }
            apply_mcp_tool_geometry_edits(&mut edited.geometry, args);
            let qctx = build_command_query_context(assets, ctx, None, None);
            let out = session
                .execute_with_context(
                    ProjectCommand::UpdateProjectTool {
                        tool_id: orig_id,
                        tool: Box::new(edited),
                        undo_label: None,
                        undo_coalesce_key: None,
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;
            let CommandOutcome::ProjectToolUpdated {
                new_tool_id,
                changed,
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } = out
            else {
                unreachable!("UpdateProjectTool always yields ProjectToolUpdated");
            };
            let updated = session
                .doc()
                .tool(&new_tool_id)
                .ok_or_else(|| format!("updated tool '{}' missing", new_tool_id.0))?;
            Ok(json!({
                "updated_tool_id": updated.id.0,
                "tool_number": updated.tool_number,
                "name": updated.name,
                "geometry": updated.geometry,
                "changed": changed,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "duplicate" => {
            let sel = req_str(args, "tool")?;
            if scope == "global" {
                let path = ctx
                    .user_global_tools_path()
                    .ok_or_else(|| "cannot resolve user global tool library path".to_string())?;
                let builtins = chip_machines::builtin_global_tool_ids();
                let mut lib_session = ToolLibrarySession::load_or_empty(path, builtins)
                    .map_err(|e| format!("failed to load global tools: {e}"))?;
                let catalog =
                    load_global_catalog_for_session(ctx, session.doc().machine_id.as_deref());
                let src = find_tool_by_filter(&catalog.library.tools, sel)
                    .ok_or_else(|| format!("tool '{sel}' not found in global library"))?
                    .clone();
                let out = lib_session
                    .execute(ToolLibraryCommand::CloneBuiltinTool {
                        source_tool: Box::new(src),
                        new_id: explicit_string_arg(args, "new_id")?.map(ToolId),
                        new_name: explicit_string_arg(args, "name")?,
                        new_tool_number: arg_u32(args, "tool_number"),
                    })
                    .map_err(|e| e.to_string())?;
                let ToolLibraryOutcome::ToolCloned { new_tool_id, .. } = out else {
                    unreachable!("CloneBuiltinTool always yields ToolCloned");
                };
                let created = lib_session
                    .library()
                    .tool(&new_tool_id)
                    .ok_or_else(|| format!("cloned tool '{}' missing", new_tool_id.0))?;
                return Ok(json!({
                    "duplicated_tool_id": created.id.0,
                    "tool_number": created.tool_number,
                    "name": created.name,
                    "scope": scope,
                    "tool_count": lib_session.library().tools.len(),
                }));
            }
            let source_id = find_tool_by_filter(&session.doc().tools, sel)
                .map(|t| t.id.clone())
                .ok_or_else(|| format!("tool '{sel}' not found in project"))?;
            let new_id = explicit_string_arg(args, "new_id")?.map(ToolId);
            let new_name = explicit_string_arg(args, "name")?;
            let new_tool_number = arg_u32(args, "tool_number");
            let qctx = build_command_query_context(assets, ctx, None, None);
            let out = session
                .execute_with_context(
                    ProjectCommand::DuplicateProjectTool {
                        tool_id: source_id,
                        new_id,
                        new_name,
                        new_tool_number,
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;
            let CommandOutcome::ProjectToolDuplicated {
                new_tool_id,
                new_name,
                new_tool_number,
                tool_count,
                ..
            } = out
            else {
                unreachable!("DuplicateProjectTool always yields ProjectToolDuplicated");
            };
            Ok(json!({
                "duplicated_tool_id": new_tool_id.0,
                "tool_number": new_tool_number,
                "name": new_name,
                "tool_count": tool_count,
            }))
        }
        "remove" => {
            let sel = req_str(args, "tool")?;
            if scope == "global" {
                let path = ctx
                    .user_global_tools_path()
                    .ok_or_else(|| "cannot resolve user global tool library path".to_string())?;
                let builtins = chip_machines::builtin_global_tool_ids();
                let mut lib_session = ToolLibrarySession::load_or_empty(path, builtins)
                    .map_err(|e| format!("failed to load global tools: {e}"))?;
                let catalog =
                    load_global_catalog_for_session(ctx, session.doc().machine_id.as_deref());
                let target_id = find_tool_by_filter(&catalog.library.tools, sel)
                    .map(|t| t.id.clone())
                    .ok_or_else(|| format!("tool '{sel}' not found in global library"))?;
                let out = lib_session
                    .execute(ToolLibraryCommand::DeleteTool { tool_id: target_id })
                    .map_err(|e| e.to_string())?;
                let ToolLibraryOutcome::ToolDeleted {
                    tool_id,
                    remaining_tools,
                    ..
                } = out
                else {
                    unreachable!("DeleteTool always yields ToolDeleted");
                };
                return Ok(json!({
                    "removed_tool_id": tool_id.0,
                    "remaining_tools": remaining_tools,
                    "scope": scope,
                }));
            }
            let target_id = find_tool_by_filter(&session.doc().tools, sel)
                .map(|t| t.id.clone())
                .ok_or_else(|| format!("tool '{sel}' not found in project"))?;
            let force = arg_bool(args, "force").unwrap_or(false);
            let qctx = build_command_query_context(assets, ctx, None, None);
            let out = session
                .execute_with_context(
                    ProjectCommand::RemoveProjectTool {
                        tool_id: target_id,
                        force,
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;
            let CommandOutcome::ProjectToolRemoved {
                tool_id,
                detached_op_ids,
                remaining_tools,
                invalidated_setup_ids,
                invalidated_op_ids,
            } = out
            else {
                unreachable!("RemoveProjectTool always yields ProjectToolRemoved");
            };
            Ok(json!({
                "removed_tool_id": tool_id.0,
                "detached_op_ids": detached_op_ids,
                "remaining_tools": remaining_tools,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "prune_unused" => {
            let qctx = build_command_query_context(assets, ctx, None, None);
            let out = session
                .execute_with_context(
                    ProjectCommand::PruneUnusedProjectTools { undo_label: None },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;
            let CommandOutcome::UnusedProjectToolsPruned {
                removed_tool_ids,
                remaining_tools,
            } = out
            else {
                unreachable!("PruneUnusedProjectTools always yields UnusedProjectToolsPruned");
            };
            Ok(json!({
                "pruned_count": removed_tool_ids.len(),
                "removed_tool_ids": removed_tool_ids.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(),
                "remaining_tools": remaining_tools,
            }))
        }
        "sync_from_global" => {
            let machine = arg_str(args, "machine").or(session.doc().machine_id.as_deref());
            let catalog = load_global_catalog_for_session(ctx, machine);
            let tools_to_sync: Vec<Tool> = if let Some(sel) = arg_str(args, "tool") {
                let found = find_tool_by_filter(&catalog.library.tools, sel)
                    .cloned()
                    .ok_or_else(|| format!("tool '{sel}' not found in global library"))?;
                vec![found]
            } else {
                // Sync all global tools that match currently embedded project tools (or all when requested).
                let existing_ids: std::collections::BTreeSet<&ToolId> =
                    session.doc().tools.iter().map(|t| &t.id).collect();
                let matching: Vec<Tool> = catalog
                    .library
                    .tools
                    .iter()
                    .filter(|t| existing_ids.contains(&t.id))
                    .cloned()
                    .collect();
                if matching.is_empty() {
                    catalog.library.tools.clone()
                } else {
                    matching
                }
            };
            let overwrite_existing = arg_bool(args, "overwrite_existing").unwrap_or(true);
            let prune_unused = arg_bool(args, "prune_unused").unwrap_or(false);
            let qctx = build_command_query_context(assets, ctx, Some(&catalog.library), None);
            let out = session
                .execute_with_context(
                    ProjectCommand::SyncProjectTools {
                        tools: tools_to_sync,
                        overwrite_existing,
                        prune_unused,
                        undo_label: Some("Sync Project Tools from Global Library".to_string()),
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;
            let CommandOutcome::ProjectToolsSynced {
                added_ids,
                updated_ids,
                pruned_ids,
                tool_count,
                changed,
                invalidated_setup_ids,
                invalidated_op_ids,
            } = out
            else {
                unreachable!("SyncProjectTools always yields ProjectToolsSynced");
            };
            Ok(json!({
                "added_count": added_ids.len(),
                "updated_count": updated_ids.len(),
                "pruned_count": pruned_ids.len(),
                "added_ids": added_ids.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(),
                "updated_ids": updated_ids.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(),
                "pruned_ids": pruned_ids.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(),
                "changed": changed,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
                "total_project_tools": tool_count,
            }))
        }
        "sync_from_machine" => {
            let machine =
                resolve_machine_for_session(session.doc(), ctx, arg_str(args, "machine"))?;
            let overwrite_existing = arg_bool(args, "overwrite_existing").unwrap_or(true);
            let prune_unused = arg_bool(args, "prune_unused").unwrap_or(false);
            let qctx = build_command_query_context(assets, ctx, None, None);
            let out = session
                .execute_with_context(
                    ProjectCommand::SyncProjectTools {
                        tools: machine.tools.clone(),
                        overwrite_existing,
                        prune_unused,
                        undo_label: Some(format!("Sync Tools from Machine '{}'", machine.name)),
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;
            let CommandOutcome::ProjectToolsSynced {
                added_ids,
                updated_ids,
                pruned_ids,
                tool_count,
                changed,
                invalidated_setup_ids,
                invalidated_op_ids,
            } = out
            else {
                unreachable!("SyncProjectTools always yields ProjectToolsSynced");
            };
            Ok(json!({
                "machine_id": machine.id,
                "added_count": added_ids.len(),
                "updated_count": updated_ids.len(),
                "pruned_count": pruned_ids.len(),
                "added_ids": added_ids.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(),
                "updated_ids": updated_ids.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(),
                "pruned_ids": pruned_ids.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(),
                "changed": changed,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
                "total_project_tools": tool_count,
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
            let overwrite_existing = arg_bool(args, "overwrite_existing").unwrap_or(false);
            let mut deduped = Vec::with_capacity(imported_tools.len());
            let mut seen = std::collections::BTreeSet::new();
            for t in &imported_tools {
                if seen.insert(t.id.clone()) {
                    deduped.push(t.clone());
                }
            }
            let qctx = build_command_query_context(assets, ctx, None, None);
            let out = session
                .execute_with_context(
                    ProjectCommand::SyncProjectTools {
                        tools: deduped,
                        overwrite_existing,
                        prune_unused: false,
                        undo_label: Some("Import Fusion 360 Tools".to_string()),
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;
            let CommandOutcome::ProjectToolsSynced {
                added_ids,
                updated_ids,
                tool_count,
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } = out
            else {
                unreachable!("SyncProjectTools always yields ProjectToolsSynced");
            };
            Ok(json!({
                "imported_count": imported_tools.len(),
                "added_count": added_ids.len(),
                "updated_count": updated_ids.len(),
                "imported_preset_count": imported_preset_count,
                "warning_count": report.warnings.len(),
                "warnings": report.warnings,
                "imported_tools": imported_tools,
                "library": report.library,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
                "total_project_tools": tool_count,
            }))
        }
        "add_preset" | "upsert_preset" => {
            let sel = req_str(args, "tool")?;
            let target_tool = find_tool_by_filter(&session.doc().tools, sel)
                .ok_or_else(|| format!("tool '{sel}' not found in project"))?
                .clone();
            let (mut preset, mat_id_out) =
                if let Some(preset_val) = args.get("preset").filter(|v| v.is_object()) {
                    let parsed = serde_json::from_value::<CuttingPreset>(preset_val.clone())
                        .map_err(|e| format!("invalid 'preset' payload: {e}"))?;
                    let mid = parsed
                        .material_id
                        .clone()
                        .unwrap_or_else(|| parsed.material.clone());
                    (parsed, mid)
                } else {
                    let mat_id = arg_str(args, "material_id")
                        .map(ToOwned::to_owned)
                        .unwrap_or_else(|| session.doc().effective_workpiece_material().id);
                    let mat = builtin_workpiece_material_by_id(&mat_id)
                        .unwrap_or_else(|| session.doc().effective_workpiece_material());
                    let derived = derive_preset_for_material(&target_tool, &mat, None);
                    (derived, mat.id)
                };
            if let Some(pid) = explicit_string_arg(args, "preset_id")? {
                preset.id = pid;
            }
            if let Some(pname) = explicit_string_arg(args, "name")? {
                preset.name = pname;
            }
            if let Some(rpm) = opt_f64_strict(args, "spindle_rpm")?.or(opt_f64_strict(args, "rpm")?)
            {
                preset.spindle_rpm = rpm;
            }
            if let Some(feed) =
                opt_f64_strict(args, "cutting_feed_mm_min")?.or(opt_f64_strict(args, "feed")?)
            {
                preset.cutting_feed_mm_min = feed;
            }
            if let Some(plunge) =
                opt_f64_strict(args, "plunge_feed_mm_min")?.or(opt_f64_strict(args, "plunge_feed")?)
            {
                preset.plunge_feed_mm_min = plunge;
            }
            if let Some(ap) =
                opt_f64_strict(args, "default_stepdown_mm")?.or(opt_f64_strict(args, "stepdown")?)
            {
                preset.default_stepdown_mm = ap;
            }
            if let Some(ae) =
                opt_f64_strict(args, "default_stepover_mm")?.or(opt_f64_strict(args, "stepover")?)
            {
                preset.default_stepover_mm = ae;
            }
            let preset_json = serde_json::to_value(&preset).map_err(|e| e.to_string())?;
            let qctx = build_command_query_context(assets, ctx, None, None);
            let out = session
                .execute_with_context(
                    ProjectCommand::UpsertProjectToolPreset {
                        tool_id: target_tool.id,
                        preset: Box::new(preset),
                        undo_label: None,
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;
            let CommandOutcome::ProjectToolPresetUpserted {
                tool_id,
                preset_id,
                created,
                changed,
                invalidated_setup_ids,
                invalidated_op_ids,
            } = out
            else {
                unreachable!("UpsertProjectToolPreset always yields ProjectToolPresetUpserted");
            };
            Ok(json!({
                "tool_id": tool_id.0,
                "added_preset_id": preset_id,
                "preset_id": preset_id,
                "created": created,
                "changed": changed,
                "material_id": mat_id_out,
                "preset": preset_json,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "remove_preset" => {
            let sel = req_str(args, "tool")?;
            let target_id = find_tool_by_filter(&session.doc().tools, sel)
                .map(|t| t.id.clone())
                .ok_or_else(|| format!("tool '{sel}' not found in project"))?;
            let preset_id = arg_str(args, "preset_id")
                .or_else(|| arg_str(args, "preset"))
                .ok_or_else(|| "remove_preset requires 'preset_id'".to_string())?
                .to_string();
            let qctx = build_command_query_context(assets, ctx, None, None);
            let out = session
                .execute_with_context(
                    ProjectCommand::RemoveProjectToolPreset {
                        tool_id: target_id,
                        preset_id,
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;
            let CommandOutcome::ProjectToolPresetRemoved {
                tool_id,
                preset_id,
                invalidated_setup_ids,
                invalidated_op_ids,
            } = out
            else {
                unreachable!("RemoveProjectToolPreset always yields ProjectToolPresetRemoved");
            };
            Ok(json!({
                "tool_id": tool_id.0,
                "removed_preset_id": preset_id,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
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

fn parse_optional_gcode_override_arg(
    args: &Value,
    key: &str,
) -> Result<Option<Option<Vec<String>>>, String> {
    let Some(val) = args.get(key) else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(Some(None));
    }
    let arr = val
        .as_array()
        .ok_or_else(|| format!("'{key}' must be an array of G-code line strings or null"))?;
    let mut lines = Vec::with_capacity(arr.len());
    for item in arr {
        let s = item
            .as_str()
            .ok_or_else(|| format!("'{key}' elements must be strings"))?;
        lines.push(s.to_string());
    }
    Ok(Some(Some(lines)))
}

pub(crate) fn tool_machines_manage(ctx: &McpSessionContext, args: &Value) -> Result<Value, String> {
    let action = req_str(args, "action")?;
    let user_dir = ctx.user_machines_dir();
    let user_posts_dir = ctx.user_posts_dir();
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
                        "default_post_profile_file": m.default_post_profile_file,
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
            let id_opt = arg_str(args, "id");
            let file_opt = arg_str(args, "file");
            let (m, file_path) = match (id_opt, file_opt) {
                (Some(id), Some(file)) => {
                    return Err(chip_project::ProfileRefError::AmbiguousMachineReference {
                        preset_id: id.to_string(),
                        file_path: file.to_string(),
                    }
                    .to_string());
                }
                (Some(id), None) => {
                    let mref = MachineRef::preset_id(id).map_err(|e| e.to_string())?;
                    let def = resolve_machine_definition_in(
                        mref.as_str(),
                        user_dir.as_deref(),
                        ctx.project_dir.as_deref(),
                    )
                    .map_err(|e| format!("failed to resolve machine '{id}': {e}"))?;
                    (def, None)
                }
                (None, Some(file)) => {
                    let _ = MachineRef::explicit_file_arg(file).map_err(|e| e.to_string())?;
                    let p = PathBuf::from(file);
                    let def = MachineDefinition::load_from_path(&p)
                        .map_err(|e| format!("failed to load machine file '{file}': {e}"))?;
                    (def, Some(p))
                }
                (None, None) => {
                    return Err("missing required string argument 'id' (or 'file')".to_string());
                }
            };
            let effective = resolve_effective_machine_gcode_in(
                &m,
                file_path.as_deref(),
                ctx.project_dir.as_deref(),
                user_posts_dir.as_deref(),
            )
            .ok();
            let mut val = serde_json::to_value(&m).map_err(|e| e.to_string())?;
            if let Some(obj) = val.as_object_mut() {
                obj.insert("is_builtin".to_string(), json!(m.is_builtin));
                if let Some(eff) = effective {
                    obj.insert(
                        "effective_program_header".to_string(),
                        json!(eff.program_header),
                    );
                    obj.insert(
                        "effective_program_footer".to_string(),
                        json!(eff.program_footer),
                    );
                    obj.insert("preamble_source".to_string(), json!(eff.source.slug()));
                    obj.insert(
                        "header_customized".to_string(),
                        json!(eff.header_customized),
                    );
                    obj.insert(
                        "footer_customized".to_string(),
                        json!(eff.footer_customized),
                    );
                }
            }
            Ok(val)
        }
        "clone" => {
            let src_id = req_str(args, "id")?;
            let new_id = req_str(args, "new_id")?;
            let dir = user_dir
                .clone()
                .ok_or_else(|| "cannot resolve user machines directory".to_string())?;
            let mut lib_session =
                MachineLibrarySession::load(Some(dir), ctx.project_dir.as_deref());
            let out = lib_session
                .execute(MachineLibraryCommand::CloneMachine {
                    source_id: src_id.to_string(),
                    new_id: Some(new_id.to_string()),
                    new_name: arg_str(args, "name").map(ToOwned::to_owned),
                })
                .map_err(|e| format!("clone machine failed: {e}"))?;
            let MachineLibraryOutcome::MachineCloned { machine, .. } = out else {
                unreachable!("CloneMachine always yields MachineCloned");
            };
            Ok(json!({ "cloned_id": machine.id, "name": machine.name }))
        }
        "edit" => {
            let id_opt = arg_str(args, "id");
            let file_opt = arg_str(args, "file");
            let save_file_opt = arg_str(args, "save_file").map(PathBuf::from);
            let new_default_post_ref = match (
                arg_str(args, "default_post_profile"),
                arg_str(args, "default_post_profile_file"),
            ) {
                (Some(pid), Some(pfile)) => {
                    return Err(chip_project::ProfileRefError::AmbiguousPostReference {
                        context: "machines_manage(edit).default_post_profile".to_string(),
                        preset_id: pid.to_string(),
                        file_path: pfile.to_string(),
                    }
                    .to_string());
                }
                (Some(pid), None) => {
                    Some(PostProfileRef::preset_id(pid).map_err(|e| e.to_string())?)
                }
                (None, Some(pfile)) => {
                    Some(PostProfileRef::file_from_machine(pfile).map_err(|e| e.to_string())?)
                }
                (None, None) => None,
            };
            let new_default_post_4axis_ref = match (
                arg_str(args, "default_post_profile_4axis"),
                arg_str(args, "default_post_profile_4axis_file"),
            ) {
                (Some(pid), Some(pfile)) => {
                    return Err(chip_project::ProfileRefError::AmbiguousPostReference {
                        context: "machines_manage(edit).default_post_profile_4axis".to_string(),
                        preset_id: pid.to_string(),
                        file_path: pfile.to_string(),
                    }
                    .to_string());
                }
                (Some(pid), None) => {
                    Some(PostProfileRef::preset_id(pid).map_err(|e| e.to_string())?)
                }
                (None, Some(pfile)) => {
                    Some(PostProfileRef::file_from_machine(pfile).map_err(|e| e.to_string())?)
                }
                (None, None) => None,
            };

            let policy: Option<PostSwitchGCodePolicy> = match arg_str(args, "gcode_conflict_policy")
            {
                None => None,
                Some("keep") => Some(PostSwitchGCodePolicy::Keep),
                Some("overwrite") => Some(PostSwitchGCodePolicy::Overwrite),
                Some(other) => {
                    return Err(format!(
                        "invalid gcode_conflict_policy '{other}'; expected 'keep' or 'overwrite'"
                    ));
                }
            };

            let dir = user_dir
                .clone()
                .ok_or_else(|| "cannot resolve user machines directory".to_string())?;
            let mut lib_session =
                MachineLibrarySession::load(Some(dir.clone()), ctx.project_dir.as_deref());

            let (mut m, editing_file_path) = match (id_opt, file_opt) {
                (Some(id), Some(file)) => {
                    return Err(chip_project::ProfileRefError::AmbiguousMachineReference {
                        preset_id: id.to_string(),
                        file_path: file.to_string(),
                    }
                    .to_string());
                }
                (Some(id), None) => {
                    let mref = MachineRef::preset_id(id).map_err(|e| e.to_string())?;
                    if is_builtin_machine_id(mref.as_str()) {
                        return Err(format!(
                            "built-in machine '{}' is strictly read-only; clone it first",
                            mref.as_str()
                        ));
                    }
                    let loaded = resolve_machine_definition_in(
                        mref.as_str(),
                        Some(&dir),
                        ctx.project_dir.as_deref(),
                    )
                    .map_err(|e| format!("machine '{id}' not found: {e}"))?;
                    if loaded.is_builtin {
                        return Err(format!(
                            "built-in machine '{}' is strictly read-only; clone it first",
                            loaded.id
                        ));
                    }
                    (loaded, None)
                }
                (None, Some(file)) => {
                    let _ = MachineRef::explicit_file_arg(file).map_err(|e| e.to_string())?;
                    let p = PathBuf::from(file);
                    let loaded = MachineDefinition::load_from_path(&p)
                        .map_err(|e| format!("machine file '{file}' failed to load: {e}"))?;
                    (loaded, Some(p))
                }
                (None, None) => {
                    return Err("missing required string argument 'id' (or 'file')".to_string());
                }
            };

            if let Some(new_post_ref) = new_default_post_ref {
                let (current_post, _) = resolve_machine_default_post_profile_in(
                    &m,
                    editing_file_path.as_deref(),
                    ctx.project_dir.as_deref(),
                    user_posts_dir.as_deref(),
                    false,
                )
                .map_err(|e| e.to_string())?;
                let base_dir = editing_file_path
                    .as_deref()
                    .and_then(std::path::Path::parent)
                    .filter(|p| !p.as_os_str().is_empty())
                    .or(ctx.project_dir.as_deref());
                let (new_post, _) = resolve_post_profile_ref_in(
                    &new_post_ref,
                    base_dir,
                    ctx.project_dir.as_deref(),
                    user_posts_dir.as_deref(),
                    true,
                    false,
                )
                .map_err(|e| e.to_string())?;

                if editing_file_path.is_none() && save_file_opt.is_none() {
                    match lib_session.execute(MachineLibraryCommand::SwitchDefaultPostProfile {
                        machine_id: m.id.clone(),
                        new_post: new_post_ref,
                        current_post_header: current_post.program_header,
                        current_post_footer: current_post.program_footer,
                        new_post_header: new_post.program_header,
                        new_post_footer: new_post.program_footer,
                        policy,
                    }) {
                        Ok(MachineLibraryOutcome::DefaultPostProfileSwitched {
                            machine: updated,
                            ..
                        }) => {
                            m = *updated;
                        }
                        Err(MachineLibraryError::PostSwitchGCodeDivergence(div)) => {
                            return Ok(json!({
                                "confirmation_required": true,
                                "machine_id": m.id,
                                "divergence": div,
                            }));
                        }
                        Err(e) => return Err(format!("switch default post failed: {e}")),
                        Ok(_) => unreachable!(
                            "SwitchDefaultPostProfile yields DefaultPostProfileSwitched"
                        ),
                    }
                } else {
                    if let Some(div) = check_post_switch_gcode_divergence(
                        &m,
                        &current_post.program_header,
                        &current_post.program_footer,
                        &new_post.program_header,
                        &new_post.program_footer,
                    ) && policy.is_none()
                    {
                        return Ok(json!({
                            "confirmation_required": true,
                            "machine_id": m.id,
                            "divergence": div,
                        }));
                    }
                    m.set_default_post_profile_ref(new_post_ref)
                        .map_err(|e| e.to_string())?;
                    match policy {
                        Some(PostSwitchGCodePolicy::Keep) => {}
                        Some(PostSwitchGCodePolicy::Overwrite) | None => {
                            m.program_header_override = None;
                            m.program_footer_override = None;
                        }
                    }
                }
            }

            if let Some(post4_ref) = new_default_post_4axis_ref {
                let rot = m.rotary.as_mut().ok_or_else(|| {
                    "cannot set default_post_profile_4axis on a 3-axis machine without rotary"
                        .to_string()
                })?;
                rot.set_default_post_profile_4axis_ref(Some(post4_ref))
                    .map_err(|e| e.to_string())?;
            }

            if let Some(hdr_patch) =
                parse_optional_gcode_override_arg(args, "program_header_override")?
            {
                m.program_header_override = hdr_patch;
            }
            if arg_bool(args, "clear_preamble").unwrap_or(false) {
                m.program_header_override = None;
            }
            if let Some(ftr_patch) =
                parse_optional_gcode_override_arg(args, "program_footer_override")?
            {
                m.program_footer_override = ftr_patch;
            }
            if arg_bool(args, "clear_postamble").unwrap_or(false) {
                m.program_footer_override = None;
            }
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

            let target_file = save_file_opt.or(editing_file_path);
            let (machine, saved_path) = if let Some(dest) = target_file {
                let out = lib_session
                    .execute(MachineLibraryCommand::SaveMachineToFile {
                        machine: Box::new(m),
                        target_path: dest,
                    })
                    .map_err(|e| format!("save machine file failed: {e}"))?;
                let MachineLibraryOutcome::MachineSavedToFile {
                    machine,
                    target_path,
                } = out
                else {
                    unreachable!("SaveMachineToFile always yields MachineSavedToFile");
                };
                (*machine, Some(target_path))
            } else {
                let out = lib_session
                    .execute(MachineLibraryCommand::SaveUserMachine {
                        machine: Box::new(m),
                    })
                    .map_err(|e| format!("save machine failed: {e}"))?;
                let MachineLibraryOutcome::MachineSaved {
                    machine,
                    persisted_path,
                    ..
                } = out
                else {
                    unreachable!("SaveUserMachine always yields MachineSaved");
                };
                (*machine, persisted_path)
            };
            Ok(json!({
                "updated_machine_id": machine.id,
                "name": machine.name,
                "default_post_profile": machine.default_post_profile,
                "default_post_profile_file": machine.default_post_profile_file,
                "program_header_override": machine.program_header_override,
                "program_footer_override": machine.program_footer_override,
                "travel_mm": [machine.travel_mm.x_mm, machine.travel_mm.y_mm, machine.travel_mm.z_mm],
                "path": saved_path.map(|p| p.display().to_string()),
            }))
        }
        "delete" => {
            let id = req_str(args, "id")?;
            let dir = user_dir
                .clone()
                .ok_or_else(|| "cannot resolve user machines directory".to_string())?;
            let mut lib_session =
                MachineLibrarySession::load(Some(dir), ctx.project_dir.as_deref());
            let _ = lib_session
                .execute(MachineLibraryCommand::DeleteUserMachine { id: id.to_string() })
                .map_err(|e| format!("delete machine failed: {e}"))?;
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
                .clone()
                .ok_or_else(|| "cannot resolve user machines directory".to_string())?;
            let mut lib_session =
                MachineLibrarySession::load(Some(dir), ctx.project_dir.as_deref());
            let out = lib_session
                .execute(MachineLibraryCommand::ImportMachine {
                    source_path: path,
                    id_override: arg_str(args, "new_id").map(ToOwned::to_owned),
                })
                .map_err(|e| format!("import machine failed: {e}"))?;
            let MachineLibraryOutcome::MachineImported { machine, .. } = out else {
                unreachable!("ImportMachine always yields MachineImported");
            };
            Ok(json!({ "imported_machine_id": machine.id, "name": machine.name }))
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
            let id_opt = arg_str(args, "id");
            let file_opt = arg_str(args, "file");
            let found = match (id_opt, file_opt) {
                (Some(id), Some(file)) => {
                    return Err(chip_project::ProfileRefError::AmbiguousPostReference {
                        context: "posts_manage(inspect)".to_string(),
                        preset_id: id.to_string(),
                        file_path: file.to_string(),
                    }
                    .to_string());
                }
                (Some(id), None) => {
                    let pref = PostProfileRef::preset_id(id).map_err(|e| e.to_string())?;
                    let all = load_available_post_profiles_in(
                        user_dir.as_deref(),
                        ctx.project_dir.as_deref(),
                    );
                    all.into_iter()
                        .find(|p| p.id.eq_ignore_ascii_case(pref.as_str()))
                        .or_else(|| {
                            resolve_post_profile(pref.as_str(), ctx.project_dir.as_deref()).ok()
                        })
                        .ok_or_else(|| format!("post profile '{id}' not found"))?
                }
                (None, Some(file)) => {
                    let _ = PostProfileRef::explicit_file_arg(file).map_err(|e| e.to_string())?;
                    let mut prof = PostProfile::load_from_path(&PathBuf::from(file))
                        .map_err(|e| format!("failed to load post file '{file}': {e}"))?;
                    prof.is_builtin = false;
                    prof.source = PostProfileSource::ExplicitFile;
                    prof
                }
                (None, None) => {
                    return Err("missing required string argument 'id' (or 'file')".to_string());
                }
            };
            let mut val = serde_json::to_value(&found).map_err(|e| e.to_string())?;
            if let Some(obj) = val.as_object_mut() {
                obj.insert("is_builtin".to_string(), json!(found.is_builtin));
            }
            Ok(val)
        }
        "clone" => {
            let src_id = req_str(args, "id")?;
            let new_id = req_str(args, "new_id")?;
            let dir = user_dir
                .clone()
                .ok_or_else(|| "cannot resolve user posts directory".to_string())?;
            let mut lib_session = PostProfileSession::load(Some(dir), ctx.project_dir.as_deref());
            let out = lib_session
                .execute(PostProfileCommand::ClonePostProfile {
                    source_id: src_id.to_string(),
                    new_id: Some(new_id.to_string()),
                    new_name: arg_str(args, "name").map(ToOwned::to_owned),
                })
                .map_err(|e| format!("clone post failed: {e}"))?;
            let PostProfileOutcome::ProfileCloned { profile, .. } = out else {
                unreachable!("ClonePostProfile always yields ProfileCloned");
            };
            Ok(json!({ "cloned_post_id": profile.id, "name": profile.name }))
        }
        "edit" => {
            let id_opt = arg_str(args, "id");
            let file_opt = arg_str(args, "file");
            let save_file_opt = arg_str(args, "save_file").map(PathBuf::from);
            let dir = user_dir
                .clone()
                .ok_or_else(|| "cannot resolve user posts directory".to_string())?;
            let mut lib_session = PostProfileSession::load(Some(dir), ctx.project_dir.as_deref());
            let (mut p, editing_file_path) = match (id_opt, file_opt) {
                (Some(id), Some(file)) => {
                    return Err(chip_project::ProfileRefError::AmbiguousPostReference {
                        context: "posts_manage(edit)".to_string(),
                        preset_id: id.to_string(),
                        file_path: file.to_string(),
                    }
                    .to_string());
                }
                (Some(id), None) => {
                    let pref = PostProfileRef::preset_id(id).map_err(|e| e.to_string())?;
                    if is_builtin_post_id(pref.as_str()) {
                        return Err(format!(
                            "built-in post profile '{}' is strictly read-only; clone it first",
                            pref.as_str()
                        ));
                    }
                    let loaded = lib_session
                        .find(pref.as_str())
                        .cloned()
                        .ok_or_else(|| format!("custom post '{id}' not found"))?;
                    (loaded, None)
                }
                (None, Some(file)) => {
                    let _ = PostProfileRef::explicit_file_arg(file).map_err(|e| e.to_string())?;
                    let path = PathBuf::from(file);
                    let mut loaded = PostProfile::load_from_path(&path)
                        .map_err(|e| format!("failed to load post file '{file}': {e}"))?;
                    loaded.is_builtin = false;
                    loaded.source = PostProfileSource::ExplicitFile;
                    (loaded, Some(path))
                }
                (None, None) => {
                    return Err("missing required string argument 'id' (or 'file')".to_string());
                }
            };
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
            let target_file = save_file_opt.or(editing_file_path);
            let (profile, saved_path) = if let Some(dest) = target_file {
                let out = lib_session
                    .execute(PostProfileCommand::SavePostProfileToFile {
                        profile: Box::new(p),
                        target_path: dest,
                    })
                    .map_err(|e| format!("save post file failed: {e}"))?;
                let PostProfileOutcome::ProfileSavedToFile {
                    profile,
                    target_path,
                } = out
                else {
                    unreachable!("SavePostProfileToFile always yields ProfileSavedToFile");
                };
                (*profile, Some(target_path))
            } else {
                let out = lib_session
                    .execute(PostProfileCommand::SaveUserPostProfile {
                        profile: Box::new(p),
                    })
                    .map_err(|e| format!("save post failed: {e}"))?;
                let PostProfileOutcome::ProfileSaved {
                    profile,
                    persisted_path,
                    ..
                } = out
                else {
                    unreachable!("SaveUserPostProfile always yields ProfileSaved");
                };
                (*profile, persisted_path)
            };
            Ok(json!({
                "updated_post_id": profile.id,
                "name": profile.name,
                "coord_decimals": profile.coord_decimals,
                "path": saved_path.map(|p| p.display().to_string()),
            }))
        }
        "delete" => {
            let id = req_str(args, "id")?;
            let dir = user_dir
                .clone()
                .ok_or_else(|| "cannot resolve user posts directory".to_string())?;
            let mut lib_session = PostProfileSession::load(Some(dir), ctx.project_dir.as_deref());
            let _ = lib_session
                .execute(PostProfileCommand::DeleteUserPostProfile { id: id.to_string() })
                .map_err(|e| format!("delete post failed: {e}"))?;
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
                .clone()
                .ok_or_else(|| "cannot resolve user posts directory".to_string())?;
            let mut lib_session = PostProfileSession::load(Some(dir), ctx.project_dir.as_deref());
            let out = lib_session
                .execute(PostProfileCommand::ImportPostProfile { source_path: path })
                .map_err(|e| format!("import post failed: {e}"))?;
            let PostProfileOutcome::ProfileImported { profile, .. } = out else {
                unreachable!("ImportPostProfile always yields ProfileImported");
            };
            Ok(json!({ "imported_post_id": profile.id, "name": profile.name }))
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
        let mut session = ProjectSession::new(ProjectDocument::new("MCP Cutter Parity"));
        let assets = LoadedCadAssets::default();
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
                &mut session,
                &assets,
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
            let tool = session
                .doc()
                .tools
                .iter()
                .find(|t| t.id.0 == added_id)
                .unwrap();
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
            &mut session,
            &assets,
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
