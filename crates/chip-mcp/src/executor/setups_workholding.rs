//! Setups, WCS, oriented stock, per-Setup model pose, 4th-axis rotary, workholding hardware/wizards,
//! and shared Avoid / Keep-Out regions.

use chip_cad::{BodyId, FaceId, SurfaceKind};
use chip_cam::{
    Block123Layout, Block123Orientation, Block123Standard, FixedBoxXyAlign, FixedBoxZAlign,
    FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin, FixturePlatePreset, FixtureZRef,
    GridCoord, InceptionJawMode, ParallelsPreset, ParallelsSpec, PinWcsZDatum,
    ResolvedStockGeometry, RotaryAxisKind, RotaryChuckKind, RotaryDriveMode, RotaryFixturePreset,
    RotaryJawOrientation, SetupBlock123Spec, SetupModelTransform, SetupPartPlacement,
    SharedAvoidRegion, StockAxis, StockConfig, StockTransform, VBlockAxis, VBlockSeatMode,
    VBlockSpec, VBlockStockProfile, ViseClampAxis, VisePreset, WcsOrientationMode, WcsOriginMode,
    resolve_setup_fixtures, validate_fixture_plate_slots,
};
use chip_math::{DVec3, ParamLength};
use chip_project::{
    ArrangePartsOptions, FixturePlateWorkflowConfig, FlipAxis, FlipJigConfig, FlipJigPinCount,
    PartAlignMode, ProjectDocument, QuickFixturePreset, SetupArrangeMode, SoftJawBoltPattern,
    SoftJawConfig, UndoHistory, ZGroundMode, add_block123_fixture_in_setup,
    add_fixture_plate_in_setup, add_fixture_preset_in_setup, add_parallels_fixture_in_setup,
    add_plate_clamp, add_plate_dowel_pin, add_rotary_module_fixture_in_setup, add_setup_in_project,
    add_vblock_fixture_in_setup, add_vise_preset_in_setup, align_setup_parts,
    apply_fixture_plate_workflow_plan, apply_flip_jig_plan, apply_soft_jaw_plan,
    arrange_setup_parts, build_fixture_plate_workflow, build_soft_jaw_plan,
    build_two_sided_flip_jig, duplicate_setup_in_project, mark_shared_avoid_dependents_dirty,
    move_setup_to_slot_in_project, next_shared_avoid_id_and_name,
    set_shared_avoid_for_all_setup_ops, toggle_shared_avoid_link,
};
use serde_json::{Value, json};

use super::{
    LoadedCadAssets, McpSessionContext, arg_bool, arg_f64, arg_str, arg_u32, arg_usize, arg_vec3,
    build_sketch_selections, find_avoid_index, find_op_indices, find_setup_index, parse_box_anchor,
    parse_wcs_slot, req_str,
};

pub(crate) fn tool_setup_list(project: &ProjectDocument) -> Result<Value, String> {
    let setups: Vec<Value> = project
        .setups
        .iter()
        .enumerate()
        .map(|(i, s)| {
            json!({
                "index": i,
                "id": s.id,
                "name": s.name,
                "wcs_slot": s.wcs_slot.label(),
                "post_profile": s.post_profile,
                "operation_count": s.operations.len(),
                "fixture_count": s.fixtures.len(),
                "carryover_from_setup_id": s.carryover_from_setup_id,
                "rotary_mode": format!("{:?}", s.rotary.mode),
            })
        })
        .collect();
    Ok(json!({ "setups": setups }))
}

pub(crate) fn tool_setup_inspect(
    project: &ProjectDocument,
    assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let idx = find_setup_index(project, arg_str(args, "setup"))?;
    let setup = &project.setups[idx];
    let composed_doc = assets
        .composed_setup_cad(project, idx)
        .unwrap_or_else(|_| assets.primary_cad().clone());
    let resolved_opt = setup
        .resolve_with_sketches(&composed_doc, &project.sketches, project.display_units)
        .ok();
    let wcs_frame_json = resolved_opt.as_ref().map(|r| {
        let f = r.frame;
        json!({
            "origin_mm": [f.origin_mm.x, f.origin_mm.y, f.origin_mm.z],
            "origin_world_mm": [f.origin_mm.x, f.origin_mm.y, f.origin_mm.z],
            "x_axis": [f.x_axis.x, f.x_axis.y, f.x_axis.z],
            "y_axis": [f.y_axis.x, f.y_axis.y, f.y_axis.z],
            "z_axis": [f.z_axis.x, f.z_axis.y, f.z_axis.z],
        })
    });
    let rotary_envelope_json = resolved_opt.as_ref().and_then(|r| {
        r.rotary.map(|rot| {
            json!({
                "mode": rot.mode,
                "axis": rot.axis,
                "direction": rot.direction,
                "axis_letter": rot.axis_letter,
                "center_wcs": [rot.center_wcs.x, rot.center_wcs.y, rot.center_wcs.z],
                "stock_u_min_mm": rot.stock_u_min,
                "stock_u_max_mm": rot.stock_u_max,
                "stock_outer_radius_mm": rot.stock_outer_radius_mm,
                "clearance_radius_mm": rot.clearance_radius_mm,
                "chuck_end_positive": rot.chuck_end_positive,
                "chuck_u_min_mm": rot.chuck_u_min,
                "chuck_u_max_mm": rot.chuck_u_max,
                "chuck_radius_mm": rot.chuck_radius_mm,
                "tailstock_tip_u_mm": rot.tailstock_tip_u_mm,
                "unwind_mode": rot.unwind_mode,
            })
        })
    });
    let stock_cylinder_json = resolved_opt.as_ref().and_then(|r| match r.stock {
        ResolvedStockGeometry::Cylinder {
            axis,
            center_wcs,
            axis_dir_wcs,
            radius_mm,
            min_axial_mm,
            max_axial_mm,
            ..
        } => Some(json!({
            "axis": axis,
            "center_wcs": [center_wcs.x, center_wcs.y, center_wcs.z],
            "axis_dir_wcs": [axis_dir_wcs.x, axis_dir_wcs.y, axis_dir_wcs.z],
            "radius_mm": radius_mm,
            "length_mm": (max_axial_mm - min_axial_mm).abs(),
            "min_axial_mm": min_axial_mm,
            "max_axial_mm": max_axial_mm,
        })),
        ResolvedStockGeometry::Box { .. } => None,
    });
    let probed_pin_datum_json = resolved_opt
        .as_ref()
        .and_then(|r| r.probed_pin_datum.as_ref())
        .map(|d| json!(d));
    let resolved_json = resolved_opt.as_ref().map(|r| {
        let sa = r.stock.aabb_wcs();
        let ma = r.model_aabb_wcs;
        json!({
            "wcs_frame": wcs_frame_json,
            "stock_aabb_min_wcs": [sa.min.x, sa.min.y, sa.min.z],
            "stock_aabb_max_wcs": [sa.max.x, sa.max.y, sa.max.z],
            "stock_size_mm": [sa.size().x, sa.size().y, sa.size().z],
            "stock_cylinder": stock_cylinder_json,
            "model_aabb_min_wcs": [ma.min.x, ma.min.y, ma.min.z],
            "model_aabb_max_wcs": [ma.max.x, ma.max.y, ma.max.z],
            "clearance_z_wcs": r.clearance_z_wcs,
            "retract_z_wcs": r.retract_z_wcs,
            "rotary_envelope": rotary_envelope_json,
            "probed_pin_datum": probed_pin_datum_json,
        })
    });

    let effective_parts = project.effective_setup_part_placements(idx, &assets.part_cads);
    let parts_json: Vec<Value> = effective_parts
        .iter()
        .map(|pl| {
            let doc_opt = assets.part_cads.get(&pl.model_id);
            let bounds = doc_opt.and_then(|doc| {
                let bodies: Vec<BodyId> = pl.body_index.map(BodyId).into_iter().collect();
                let aabb = pl.transform.posed_aabb_for_doc(doc, &bodies);
                aabb.is_valid().then(|| {
                    json!({
                        "min_mm": [aabb.min.x, aabb.min.y, aabb.min.z],
                        "max_mm": [aabb.max.x, aabb.max.y, aabb.max.z],
                        "size_mm": [aabb.size().x, aabb.size().y, aabb.size().z],
                    })
                })
            });
            json!({
                "model_id": pl.model_id,
                "body_index": pl.body_index,
                "body_name_hint": pl.body_name_hint,
                "included": pl.included,
                "transform": pl.transform,
                "aabb_mm": bounds,
            })
        })
        .collect();

    Ok(json!({
        "index": idx,
        "id": setup.id,
        "name": setup.name,
        "wcs_slot": setup.wcs_slot.label(),
        "post_profile": setup.post_profile,
        "target_bodies": setup.target_bodies.iter().map(|b| b.0).collect::<Vec<_>>(),
        "model_transform": setup.model_transform,
        "part_placements": setup.part_placements,
        "parts": parts_json,
        "stock": setup.stock,
        "stock_transform": setup.stock_transform,
        "wcs": setup.wcs,
        "wcs_frame": wcs_frame_json,
        "rotary": setup.rotary,
        "rotary_envelope": rotary_envelope_json,
        "stock_cylinder": stock_cylinder_json,
        "probed_pin_datum": probed_pin_datum_json,
        "emit_probe_datum_macro": setup.emit_probe_datum_macro,
        "heights": setup.heights,
        "carryover_from_setup_id": setup.carryover_from_setup_id,
        "fixture_count": setup.fixtures.len(),
        "operations": setup.operations.iter().map(|o| json!({
            "id": o.id,
            "name": o.name,
            "kind": o.kind,
            "tool_id": o.tool_id.as_ref().map(|t| t.0.as_str()),
            "suppressed": o.suppressed,
            "status": format!("{:?}", o.runtime_status),
        })).collect::<Vec<_>>(),
        "resolved": resolved_json,
    }))
}

pub(crate) fn tool_setup_manage(
    project: &mut ProjectDocument,
    args: &Value,
) -> Result<Value, String> {
    let action = req_str(args, "action")?;
    match action {
        "add" => {
            let (new_idx, _) = add_setup_in_project(project);
            if let Some(name) = arg_str(args, "name") {
                project.setups[new_idx].name = name.to_string();
            }
            if let Some(slot_raw) = arg_str(args, "wcs_slot") {
                project.setups[new_idx].wcs_slot = parse_wcs_slot(slot_raw)?;
            }
            let s = &project.setups[new_idx];
            Ok(json!({
                "index": new_idx,
                "id": s.id,
                "name": s.name,
                "wcs_slot": s.wcs_slot.label(),
            }))
        }
        "duplicate" => {
            let src = find_setup_index(project, arg_str(args, "setup"))?;
            let dst = duplicate_setup_in_project(project, src)
                .ok_or_else(|| format!("failed to duplicate setup #{src}"))?;
            let s = &project.setups[dst];
            Ok(json!({ "index": dst, "id": s.id, "name": s.name }))
        }
        "remove" => {
            if project.setups.len() <= 1 {
                return Err("cannot remove the last remaining setup in a project".to_string());
            }
            let idx = find_setup_index(project, arg_str(args, "setup"))?;
            let removed = project.setups.remove(idx);
            Ok(json!({ "removed_setup_id": removed.id, "remaining_setups": project.setups.len() }))
        }
        "reorder" => {
            let from = find_setup_index(project, arg_str(args, "setup"))?;
            let to_idx = arg_usize(args, "to_index")
                .ok_or_else(|| "reorder requires integer 'to_index'".to_string())?;
            let to_slot = if to_idx > from { to_idx + 1 } else { to_idx };
            let moved_to = move_setup_to_slot_in_project(project, from, to_slot).unwrap_or(from);
            Ok(json!({ "from_index": from, "to_index": moved_to }))
        }
        "set_post" => {
            let idx = find_setup_index(project, arg_str(args, "setup"))?;
            let post = req_str(args, "post")?.to_string();
            project.setups[idx].post_profile = post.clone();
            Ok(json!({ "setup_id": project.setups[idx].id, "post_profile": post }))
        }
        "set_target_bodies" => {
            let idx = find_setup_index(project, arg_str(args, "setup"))?;
            let bodies: Vec<BodyId> = args
                .get("target_bodies")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    "set_target_bodies requires integer array 'target_bodies'".to_string()
                })?
                .iter()
                .filter_map(|v| v.as_u64().and_then(|n| u32::try_from(n).ok()).map(BodyId))
                .collect();
            project.setups[idx].target_bodies = bodies.clone();
            for op in &mut project.setups[idx].operations {
                op.mark_dirty();
            }
            Ok(json!({
                "setup_id": project.setups[idx].id,
                "target_bodies": bodies.iter().map(|b| b.0).collect::<Vec<_>>(),
            }))
        }
        "set_carryover" => {
            let idx = find_setup_index(project, arg_str(args, "setup"))?;
            let upstream = arg_str(args, "carryover_from_setup_id").map(ToOwned::to_owned);
            project.setups[idx].carryover_from_setup_id = upstream.clone();
            for op in &mut project.setups[idx].operations {
                op.mark_dirty();
            }
            Ok(json!({
                "setup_id": project.setups[idx].id,
                "carryover_from_setup_id": upstream,
            }))
        }
        "rename" => {
            let idx = find_setup_index(project, arg_str(args, "setup"))?;
            let name = req_str(args, "name")?.to_string();
            project.setups[idx].name = name.clone();
            Ok(json!({ "setup_id": project.setups[idx].id, "name": name }))
        }
        other => Err(format!("unsupported setup_manage action '{other}'")),
    }
}

pub(crate) fn tool_setup_set_stock(
    project: &mut ProjectDocument,
    args: &Value,
) -> Result<Value, String> {
    let idx = find_setup_index(project, arg_str(args, "setup"))?;
    if let Some(mode) = arg_str(args, "mode") {
        let stock = match mode {
            "relative_box" | "relative-box" => {
                let sx = arg_f64(args, "side_x").unwrap_or(2.0).max(0.0);
                let sy = arg_f64(args, "side_y").unwrap_or(sx).max(0.0);
                let top_z = arg_f64(args, "top_z").unwrap_or(1.0).max(0.0);
                let bot_z = arg_f64(args, "bottom_z").unwrap_or(0.0).max(0.0);
                let sheet_z = arg_f64(args, "sheet_thickness_z").unwrap_or(12.0).max(0.5);
                let round = arg_f64(args, "round_increment_mm").filter(|&v| v > 0.0);
                StockConfig::RelativeBox {
                    side_pos_x: ParamLength::from_mm(sx),
                    side_neg_x: ParamLength::from_mm(sx),
                    side_pos_y: ParamLength::from_mm(sy),
                    side_neg_y: ParamLength::from_mm(sy),
                    symmetric_xy: (sx - sy).abs() < 1e-9,
                    top_offset_z: ParamLength::from_mm(top_z),
                    bottom_offset_z: ParamLength::from_mm(bot_z),
                    sheet_thickness_z: ParamLength::from_mm(sheet_z),
                    round_increment_mm: round,
                }
            }
            "fixed_box" | "fixed-box" => {
                let wx = arg_f64(args, "width_x")
                    .filter(|&v| v > 0.0)
                    .ok_or_else(|| "fixed_box requires positive 'width_x'".to_string())?;
                let dy = arg_f64(args, "depth_y")
                    .filter(|&v| v > 0.0)
                    .ok_or_else(|| "fixed_box requires positive 'depth_y'".to_string())?;
                let hz = arg_f64(args, "height_z")
                    .filter(|&v| v > 0.0)
                    .ok_or_else(|| "fixed_box requires positive 'height_z'".to_string())?;
                StockConfig::FixedBox {
                    width_x: ParamLength::from_mm(wx),
                    depth_y: ParamLength::from_mm(dy),
                    height_z: ParamLength::from_mm(hz),
                    xy_align: FixedBoxXyAlign::CenterXy,
                    z_align: FixedBoxZAlign::CenterZ,
                }
            }
            "cylinder" | "fixed_cylinder" | "fixed-cylinder" => {
                let diam = arg_f64(args, "diameter_mm")
                    .filter(|&v| v > 0.0)
                    .ok_or_else(|| "cylinder requires positive 'diameter_mm'".to_string())?;
                let len = arg_f64(args, "length_mm")
                    .filter(|&v| v > 0.0)
                    .ok_or_else(|| "cylinder requires positive 'length_mm'".to_string())?;
                let axis = match arg_str(args, "axis").unwrap_or("x") {
                    "y" | "Y" => StockAxis::Y,
                    "z" | "Z" => StockAxis::Z,
                    _ => StockAxis::X,
                };
                StockConfig::FixedCylinder {
                    axis,
                    diameter: ParamLength::from_mm(diam),
                    length: ParamLength::from_mm(len),
                    axial_top_offset: ParamLength::from_mm(0.0),
                }
            }
            other => {
                return Err(format!(
                    "invalid stock mode '{other}'; expected relative_box, fixed_box, or cylinder"
                ));
            }
        };
        project.setups[idx].stock = stock;
    }

    let rot_opt = arg_vec3(args, "stock_rot_xyz_deg")?;
    let tr_opt = arg_vec3(args, "stock_translate_mm")?;
    if rot_opt.is_some() || tr_opt.is_some() {
        let cur = project.setups[idx].stock_transform;
        let rot = rot_opt.unwrap_or(cur.rotate_deg);
        let tr = tr_opt.unwrap_or(cur.translate_mm);
        let xf = StockTransform::with_euler_deg(rot, tr);
        xf.validate().map_err(|e| e.to_string())?;
        project.setups[idx].stock_transform = xf;
    }
    for op in &mut project.setups[idx].operations {
        op.mark_dirty();
    }
    Ok(json!({
        "setup_id": project.setups[idx].id,
        "stock": project.setups[idx].stock,
        "stock_transform": project.setups[idx].stock_transform,
    }))
}

fn parse_pin_z_datum(raw: &str) -> Result<PinWcsZDatum, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "stock_top" | "stocktop" | "top_of_part" | "part_top" => Ok(PinWcsZDatum::StockTop),
        "plate_top" | "platetop" | "top_of_plate" => Ok(PinWcsZDatum::PlateTop),
        "pin_top" | "pintop" | "top_of_pin" => Ok(PinWcsZDatum::PinTop),
        "stock_bottom" | "stockbottom" | "bottom_of_part" | "part_bottom" => {
            Ok(PinWcsZDatum::StockBottom)
        }
        other => Err(format!(
            "invalid z_datum '{other}'; expected 'stock_top', 'plate_top', 'pin_top', 'stock_bottom', 'top_of_plate', 'top_of_part', 'bottom_of_part', or 'top_of_pin'"
        )),
    }
}

pub(crate) fn tool_setup_set_wcs(
    project: &mut ProjectDocument,
    assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let idx = find_setup_index(project, arg_str(args, "setup"))?;
    let setup = &mut project.setups[idx];

    if let Some(slot_raw) = arg_str(args, "wcs_slot") {
        setup.wcs_slot = parse_wcs_slot(slot_raw)?;
    }

    if let Some(mode) = arg_str(args, "origin_mode") {
        match mode.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "stock_box_point" => {
                let anchor = match arg_str(args, "anchor") {
                    Some(a) => parse_box_anchor(a)?,
                    None => chip_cam::BoxAnchor27::TOP_CENTER,
                };
                setup.wcs.origin = WcsOriginMode::StockBoxPoint { anchor };
            }
            "model_box_point" | "model_origin" | "fixed_point" => {
                let anchor = match arg_str(args, "anchor") {
                    Some(a) => parse_box_anchor(a)?,
                    None => chip_cam::BoxAnchor27::TOP_CENTER,
                };
                setup.wcs.origin = WcsOriginMode::ModelBoxPoint { anchor };
            }
            "fixture_pin" => {
                let fixture_id = arg_str(args, "fixture_id")
                    .or_else(|| arg_str(args, "fixture"))
                    .ok_or_else(|| "origin_mode='fixture_pin' requires 'fixture_id'".to_string())?
                    .to_string();
                let pin_id = arg_str(args, "pin_id")
                    .or_else(|| arg_str(args, "pin"))
                    .ok_or_else(|| "origin_mode='fixture_pin' requires 'pin_id'".to_string())?
                    .to_string();
                let z_datum = match arg_str(args, "z_datum") {
                    Some(z) => parse_pin_z_datum(z)?,
                    None => PinWcsZDatum::StockTop,
                };
                let has_pin = setup.fixtures.iter().any(|f| {
                    f.id.eq_ignore_ascii_case(&fixture_id)
                        && match &f.kind {
                            FixtureKind::FixturePlate { pins, .. } => {
                                pins.iter().any(|p| p.id.eq_ignore_ascii_case(&pin_id))
                            }
                            _ => false,
                        }
                });
                if !has_pin {
                    return Err(format!(
                        "fixture plate '{fixture_id}' with pin '{pin_id}' not found in setup '{}'",
                        setup.id
                    ));
                }
                setup.wcs.origin = WcsOriginMode::FixtureDatumPin {
                    fixture_id,
                    pin_id,
                    z_datum,
                };
            }
            other => {
                return Err(format!(
                    "invalid origin_mode '{other}'; expected stock_box_point, model_box_point, model_origin, fixed_point, or fixture_pin"
                ));
            }
        }
    } else if let Some(a) = arg_str(args, "anchor") {
        let anchor = parse_box_anchor(a)?;
        setup.wcs.origin = WcsOriginMode::StockBoxPoint { anchor };
    }

    if let Some(emit_macro) = arg_bool(args, "emit_probe_datum_macro") {
        setup.emit_probe_datum_macro = emit_macro;
    }

    if let Some(off) = arg_vec3(args, "offset_mm")? {
        setup.wcs.additional_offset_wcs = [
            ParamLength::from_mm(off[0]),
            ParamLength::from_mm(off[1]),
            ParamLength::from_mm(off[2]),
        ];
    }

    if let Some(flip_z) = arg_bool(args, "flip_z") {
        match &mut setup.wcs.orientation {
            WcsOrientationMode::ModelOrientation { flip_z: fz, .. }
            | WcsOrientationMode::SelectZAndX { flip_z: fz, .. }
            | WcsOrientationMode::SelectXYPlane { flip_z: fz, .. } => *fz = flip_z,
        }
    }

    if let Some(clock) = arg_f64(args, "clock_deg") {
        match &mut setup.wcs.orientation {
            WcsOrientationMode::ModelOrientation {
                extra_z_rot_deg, ..
            }
            | WcsOrientationMode::SelectZAndX {
                extra_z_rot_deg, ..
            }
            | WcsOrientationMode::SelectXYPlane {
                extra_z_rot_deg, ..
            } => *extra_z_rot_deg = clock,
        }
    }

    if let Some(clr) = arg_f64(args, "clearance_z_mm") {
        setup.heights.clearance.offset = ParamLength::from_mm(clr);
    }
    if let Some(ret) = arg_f64(args, "retract_z_mm") {
        setup.heights.retract.offset = ParamLength::from_mm(ret);
    }

    for op in &mut setup.operations {
        op.mark_dirty();
    }

    let composed_doc = assets
        .composed_setup_cad(project, idx)
        .unwrap_or_else(|_| assets.primary_cad().clone());
    let probed_pin_datum = project.setups[idx]
        .resolve_with_sketches(&composed_doc, &project.sketches, project.display_units)
        .ok()
        .and_then(|r| r.probed_pin_datum);
    let setup = &project.setups[idx];

    Ok(json!({
        "setup_id": setup.id,
        "wcs_slot": setup.wcs_slot.label(),
        "wcs": setup.wcs,
        "emit_probe_datum_macro": setup.emit_probe_datum_macro,
        "probed_pin_datum": probed_pin_datum,
        "heights": setup.heights,
    }))
}

pub(crate) fn tool_setup_set_model_pose(
    project: &mut ProjectDocument,
    assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let idx = find_setup_index(project, arg_str(args, "setup"))?;
    let rot_axis = arg_vec3(args, "rot_axis")?;
    let rot_angle = arg_f64(args, "rot_angle_deg");
    if rot_axis.is_some() != rot_angle.is_some() {
        return Err("'rot_axis' and 'rot_angle_deg' must be specified together".to_string());
    }

    let drop_z0 = arg_bool(args, "drop_z0").unwrap_or(false);
    let align_top_z0 = arg_bool(args, "align_top_z0").unwrap_or(false);
    if drop_z0 && align_top_z0 {
        return Err("'drop_z0' and 'align_top_z0' cannot both be true".to_string());
    }

    let mut pose = if arg_bool(args, "reset").unwrap_or(false) {
        SetupModelTransform::IDENTITY
    } else {
        project.setups[idx].model_transform
    };

    let composed_doc = assets
        .composed_setup_cad(project, idx)
        .unwrap_or_else(|_| assets.primary_cad().clone());
    let target_bodies = project.setups[idx].target_bodies.clone();

    if let (Some(ax), Some(angle_deg)) = (rot_axis, rot_angle) {
        let cur_aabb = pose.posed_aabb_for_doc(&composed_doc, &target_bodies);
        let pivot = if cur_aabb.is_valid() {
            cur_aabb.center()
        } else {
            DVec3::ZERO
        };
        pose = pose
            .rotated_axis_angle_deg(DVec3::new(ax[0], ax[1], ax[2]), angle_deg, pivot)
            .map_err(|e| e.to_string())?;
    }

    if let Some(rot) = arg_vec3(args, "rot_xyz_deg")? {
        pose.rotate_deg = rot;
    }
    if let Some(tr) = arg_vec3(args, "translate_mm")? {
        pose.translate_mm = tr;
    }
    pose.validate().map_err(|e| e.to_string())?;

    if arg_bool(args, "center_xy").unwrap_or(false) {
        let aabb = pose.posed_aabb_for_doc(&composed_doc, &target_bodies);
        pose = pose.centered_xy_for_aabb(aabb);
    }
    if drop_z0 {
        let aabb = pose.posed_aabb_for_doc(&composed_doc, &target_bodies);
        pose = pose.dropped_bottom_to_z0_for_aabb(aabb);
    } else if align_top_z0 {
        let aabb = pose.posed_aabb_for_doc(&composed_doc, &target_bodies);
        pose = pose.aligned_top_to_z0_for_aabb(aabb);
    }
    pose.validate().map_err(|e| e.to_string())?;
    project.apply_setup_model_transform(idx, pose);
    Ok(json!({
        "setup_id": project.setups[idx].id,
        "model_transform": pose,
    }))
}

fn parse_mcp_rot_axis(args: &Value) -> Result<Option<DVec3>, String> {
    let Some(val) = args.get("rot_axis") else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    if let Some(s) = val.as_str() {
        return match s.trim().to_ascii_lowercase().as_str() {
            "x" => Ok(Some(DVec3::X)),
            "y" => Ok(Some(DVec3::Y)),
            "z" => Ok(Some(DVec3::Z)),
            other => Err(format!(
                "invalid rot_axis '{other}'; expected 'x', 'y', 'z', or [ax, ay, az]"
            )),
        };
    }
    let arr = arg_vec3(args, "rot_axis")?;
    Ok(arr.map(|v| DVec3::new(v[0], v[1], v[2])))
}

fn parse_mcp_lay_flat_normal(
    val: &Value,
    part_doc: &chip_cad::CadDocument,
    model_id: &str,
) -> Result<DVec3, String> {
    if let Some(face_id) = val.as_u64() {
        let fid = u32::try_from(face_id)
            .map_err(|_| format!("lay_flat_face {face_id} exceeds u32 range"))?;
        let face = part_doc
            .face(FaceId(fid))
            .ok_or_else(|| format!("face ID {fid} not found in model '{model_id}'"))?;
        let SurfaceKind::Plane { normal, .. } = face.surface else {
            return Err(format!("face ID {fid} in model '{model_id}' is not planar"));
        };
        return Ok(normal);
    }
    if let Some(dir) = val.as_str() {
        return match dir.trim().to_ascii_lowercase().as_str() {
            "+x" => Ok(DVec3::X),
            "-x" => Ok(DVec3::NEG_X),
            "+y" => Ok(DVec3::Y),
            "-y" => Ok(DVec3::NEG_Y),
            "+z" => Ok(DVec3::Z),
            "-z" => Ok(DVec3::NEG_Z),
            other => Err(format!(
                "invalid lay_flat_face '{other}'; expected planar face ID or '+x'|'-x'|'+y'|'-y'|'+z'|'-z'"
            )),
        };
    }
    Err("lay_flat_face must be a planar face ID integer or cardinal direction string".to_string())
}

pub(crate) fn tool_setup_set_part_pose(
    project: &mut ProjectDocument,
    assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let idx = find_setup_index(project, arg_str(args, "setup"))?;
    let (model_id, body_index) = if let Some(part_raw) = arg_str(args, "part") {
        let trimmed = part_raw.trim();
        if trimmed.is_empty() {
            return Err("'part' must not be empty".to_string());
        }
        if let Some((mid, bstr)) = trimmed.split_once(':') {
            let bi: u32 = bstr
                .trim()
                .parse()
                .map_err(|_| format!("invalid body index '{bstr}' in part '{part_raw}'"))?;
            (mid.trim().to_string(), Some(bi))
        } else {
            (trimmed.to_string(), arg_u32(args, "body_index"))
        }
    } else if let Some(mid) = arg_str(args, "model_id") {
        (mid.trim().to_string(), arg_u32(args, "body_index"))
    } else {
        return Err("setup_set_part_pose requires 'part' or 'model_id'".to_string());
    };

    if !project
        .models
        .iter()
        .any(|m| m.role.is_part() && m.id == model_id)
    {
        return Err(format!("part model '{model_id}' not found in project"));
    }
    let part_doc = assets
        .part_cads
        .get(&model_id)
        .ok_or_else(|| format!("loaded CAD document missing for part model '{model_id}'"))?;
    if let Some(bi) = body_index
        && part_doc.body_display_name(BodyId(bi)).is_none()
    {
        return Err(format!(
            "body index {bi} not found in model '{}' ({} solid bodies)",
            model_id,
            part_doc.bodies.len()
        ));
    }

    let expand_mid = body_index.map(|_| model_id.as_str());
    project.seed_setup_part_placements(idx, &assets.part_cads, expand_mid);

    let existing = project.setups[idx]
        .part_placements
        .iter()
        .find(|p| p.matches_key(&model_id, body_index))
        .cloned()
        .unwrap_or_else(|| match body_index {
            Some(bi) => SetupPartPlacement::for_body(
                model_id.clone(),
                bi,
                part_doc
                    .body_display_name(BodyId(bi))
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
            ),
            None => SetupPartPlacement::new(model_id.clone()),
        });

    let rot_axis = parse_mcp_rot_axis(args)?;
    let rot_angle = arg_f64(args, "rot_angle_deg");
    if rot_axis.is_some() != rot_angle.is_some() {
        return Err("'rot_axis' and 'rot_angle_deg' must be specified together".to_string());
    }
    let drop_z0 = arg_bool(args, "drop_z0").unwrap_or(false);
    let align_top_z0 = arg_bool(args, "align_top_z0").unwrap_or(false);
    if drop_z0 && align_top_z0 {
        return Err("'drop_z0' and 'align_top_z0' cannot both be true".to_string());
    }

    let included = arg_bool(args, "included").unwrap_or(existing.included);
    let body_filter: Vec<BodyId> = body_index.map(BodyId).into_iter().collect();
    let mut pose = if arg_bool(args, "reset").unwrap_or(false) {
        SetupModelTransform::IDENTITY
    } else {
        existing.transform
    };

    if let Some(lff) = args.get("lay_flat_face").filter(|v| !v.is_null()) {
        let normal = parse_mcp_lay_flat_normal(lff, part_doc, &model_id)?;
        let posed_normal = if lff.is_u64() {
            pose.transform_dir(normal)
        } else {
            normal
        };
        let cur_aabb = pose.posed_aabb_for_doc(part_doc, &body_filter);
        let pivot = if cur_aabb.is_valid() {
            cur_aabb.center()
        } else {
            DVec3::ZERO
        };
        pose = pose.laid_flat_normal_to_neg_z(posed_normal, pivot);
    }

    if arg_bool(args, "y_up_to_z_up").unwrap_or(false) {
        let cur_aabb = pose.posed_aabb_for_doc(part_doc, &body_filter);
        let pivot = if cur_aabb.is_valid() {
            cur_aabb.center()
        } else {
            DVec3::ZERO
        };
        pose = pose
            .rotated_axis_angle_deg(DVec3::X, 90.0, pivot)
            .map_err(|e| e.to_string())?;
    }

    if let (Some(axis), Some(angle_deg)) = (rot_axis, rot_angle) {
        let cur_aabb = pose.posed_aabb_for_doc(part_doc, &body_filter);
        let pivot = if cur_aabb.is_valid() {
            cur_aabb.center()
        } else {
            DVec3::ZERO
        };
        pose = pose
            .rotated_axis_angle_deg(axis, angle_deg, pivot)
            .map_err(|e| e.to_string())?;
    }

    if let Some(rot) = arg_vec3(args, "rotate_deg")?.or(arg_vec3(args, "rot_xyz_deg")?) {
        pose.rotate_deg = rot;
    }
    if let Some(tr) = arg_vec3(args, "translate_mm")? {
        pose.translate_mm = tr;
    }
    pose.validate().map_err(|e| e.to_string())?;

    if arg_bool(args, "center_xy").unwrap_or(false) {
        let aabb = pose.posed_aabb_for_doc(part_doc, &body_filter);
        pose = pose.centered_xy_for_aabb(aabb);
    }
    if drop_z0 {
        let aabb = pose.posed_aabb_for_doc(part_doc, &body_filter);
        pose = pose.dropped_bottom_to_z0_for_aabb(aabb);
    } else if align_top_z0 {
        let aabb = pose.posed_aabb_for_doc(part_doc, &body_filter);
        pose = pose.aligned_top_to_z0_for_aabb(aabb);
    }
    pose.validate().map_err(|e| e.to_string())?;

    let updated = SetupPartPlacement {
        model_id: model_id.clone(),
        body_index,
        body_name_hint: existing.body_name_hint,
        included,
        transform: pose,
    };
    project.apply_setup_part_placement(idx, updated.clone());

    let posed_aabb = pose.posed_aabb_for_doc(part_doc, &body_filter);
    Ok(json!({
        "setup_id": project.setups[idx].id,
        "placement": updated,
        "posed_aabb_min_mm": [posed_aabb.min.x, posed_aabb.min.y, posed_aabb.min.z],
        "posed_aabb_max_mm": [posed_aabb.max.x, posed_aabb.max.y, posed_aabb.max.z],
        "part_placements_count": project.setups[idx].part_placements.len(),
    }))
}

pub(crate) fn tool_setup_arrange_parts(
    project: &mut ProjectDocument,
    assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let setup_sel = arg_str(args, "setup").or_else(|| arg_str(args, "setup_id"));
    let idx = find_setup_index(project, setup_sel)?;
    let mode_raw = arg_str(args, "mode").unwrap_or("linear_x");
    let mode = match mode_raw
        .trim()
        .to_ascii_lowercase()
        .replace('-', "_")
        .as_str()
    {
        "linear_x" | "linear" => SetupArrangeMode::LinearX,
        "linear_y" => SetupArrangeMode::LinearY,
        "grid_xy" | "grid" => {
            let max_w = arg_f64(args, "max_row_width_mm")
                .ok_or("'max_row_width_mm' is required when mode is 'grid_xy'")?;
            SetupArrangeMode::GridXY {
                max_row_width_mm: max_w,
            }
        }
        other => {
            return Err(format!(
                "invalid mode '{other}'; expected 'linear_x', 'linear_y', or 'grid_xy'"
            ));
        }
    };
    let gap_mm = arg_f64(args, "gap_mm").unwrap_or(5.0);
    let ground_z = match args.get("ground_z") {
        None | Some(Value::Null) => ZGroundMode::Zero,
        Some(v) if v.is_number() => {
            let z = v.as_f64().ok_or("ground_z must be finite")?;
            ZGroundMode::CustomZ(z)
        }
        Some(v) if v.is_string() => {
            let s = v
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
                .replace('-', "_");
            match s.as_str() {
                "zero" | "z0" => ZGroundMode::Zero,
                "stock_bottom" | "stock" => ZGroundMode::StockBottom,
                other => {
                    let z: f64 = other.parse().map_err(|_| {
                        format!("invalid ground_z '{other}'; expected 'zero', 'stock_bottom', or numeric Z")
                    })?;
                    ZGroundMode::CustomZ(z)
                }
            }
        }
        _ => return Err("ground_z must be 'zero', 'stock_bottom', or a number".to_string()),
    };
    let part_selectors: Vec<String> = args
        .get("parts")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();

    let options = ArrangePartsOptions {
        mode,
        gap_mm,
        ground_z,
        part_selectors,
    };
    let report = arrange_setup_parts(project, idx, &assets.part_cads, &options)
        .map_err(|e| e.to_string())?;
    serde_json::to_value(report).map_err(|e| e.to_string())
}

pub(crate) fn tool_setup_align_parts(
    project: &mut ProjectDocument,
    assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let setup_sel = arg_str(args, "setup").or_else(|| arg_str(args, "setup_id"));
    let idx = find_setup_index(project, setup_sel)?;
    let align_raw = req_str(args, "align")?;
    let mode = match align_raw
        .trim()
        .to_ascii_lowercase()
        .replace('-', "_")
        .as_str()
    {
        "bottoms" | "bottom" => PartAlignMode::Bottoms,
        "tops" | "top" => PartAlignMode::Tops,
        "center_x" | "centerx" => PartAlignMode::CenterX,
        "center_y" | "centery" => PartAlignMode::CenterY,
        other => {
            return Err(format!(
                "invalid align '{other}'; expected 'bottoms', 'tops', 'center_x', or 'center_y'"
            ));
        }
    };
    let part_selectors: Vec<String> = args
        .get("parts")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let reference_part = arg_str(args, "reference_part").or_else(|| arg_str(args, "reference"));

    let report = align_setup_parts(
        project,
        idx,
        &assets.part_cads,
        mode,
        &part_selectors,
        reference_part,
    )
    .map_err(|e| e.to_string())?;
    serde_json::to_value(report).map_err(|e| e.to_string())
}

pub(crate) fn tool_setup_set_rotary(
    project: &mut ProjectDocument,
    args: &Value,
) -> Result<Value, String> {
    let idx = find_setup_index(project, arg_str(args, "setup"))?;
    let setup = &mut project.setups[idx];
    if let Some(enabled) = arg_bool(args, "enabled") {
        setup.rotary.mode = if enabled {
            RotaryDriveMode::Indexed3Plus1
        } else {
            RotaryDriveMode::Disabled3Axis
        };
    }
    if let Some(ax) = arg_str(args, "axis") {
        setup.rotary.axis = match ax.to_ascii_lowercase().as_str() {
            "a" | "x" => RotaryAxisKind::XAxis,
            "b" | "y" => RotaryAxisKind::YAxis,
            "c" | "z" => RotaryAxisKind::ZAxis,
            other => {
                return Err(format!(
                    "invalid rotary axis '{other}'; expected a/x, b/y, or c/z"
                ));
            }
        };
    }
    if let Some(d) = arg_f64(args, "chuck_diameter_mm") {
        setup.rotary.chuck_diameter = ParamLength::from_mm(d.max(5.0));
    }
    if let Some(l) = arg_f64(args, "chuck_length_mm") {
        setup.rotary.chuck_length = ParamLength::from_mm(l.max(1.0));
    }
    if let Some(cr) = arg_f64(args, "clearance_radius_mm") {
        setup.rotary.clearance_radial_offset = ParamLength::from_mm(cr.max(1.0));
    }
    setup.sync_rotary_fixtures_from_rotary();
    for op in &mut setup.operations {
        op.mark_dirty();
    }
    Ok(json!({
        "setup_id": setup.id,
        "rotary": setup.rotary,
    }))
}

pub(crate) fn tool_workholding_list(
    project: &ProjectDocument,
    assets: &LoadedCadAssets,
    _ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let setup_indices: Vec<usize> = if let Some(sf) = arg_str(args, "setup") {
        vec![find_setup_index(project, Some(sf))?]
    } else {
        (0..project.setups.len()).collect()
    };

    let mut out = Vec::new();
    for si in setup_indices {
        let setup = &project.setups[si];
        let composed_doc = assets
            .composed_setup_cad(project, si)
            .unwrap_or_else(|_| assets.primary_cad().clone());
        let resolved_setup = setup
            .resolve_with_sketches(&composed_doc, &project.sketches, project.display_units)
            .ok();
        let resolved_solids = resolved_setup
            .as_ref()
            .and_then(|r| {
                resolve_setup_fixtures(setup, r, project.display_units, |mid| {
                    assets.fixture_cads.get(mid)
                })
                .ok()
            })
            .unwrap_or_default();

        let fixtures: Vec<Value> = setup
            .fixtures
            .iter()
            .enumerate()
            .map(|(fi, f)| {
                let solid = resolved_solids.get(fi);
                let mut row = json!({
                    "index": fi,
                    "id": f.id,
                    "name": f.name,
                    "kind": f.kind.short_badge(),
                    "enabled": f.enabled,
                    "collision_margin_mm": f.clearance_margin.value_mm,
                    "triangle_count": solid.map(|s| s.mesh_wcs.triangles.len()).unwrap_or(0),
                    "aabb_min_wcs": solid.map(|s| [s.aabb_wcs.min.x, s.aabb_wcs.min.y, s.aabb_wcs.min.z]),
                    "aabb_max_wcs": solid.map(|s| [s.aabb_wcs.max.x, s.aabb_wcs.max.y, s.aabb_wcs.max.z]),
                });
                if let Some(telemetry) =
                    fixture_telemetry_json(f, resolved_setup.as_ref().map(|r| &r.stock))
                    && let Some(obj) = row.as_object_mut()
                {
                    obj.insert("telemetry".to_string(), telemetry);
                }
                row
            })
            .collect();

        out.push(json!({
            "setup_id": setup.id,
            "setup_name": setup.name,
            "fixtures": fixtures,
        }));
    }
    Ok(json!({ "setups": out }))
}

fn fixture_telemetry_json(f: &FixtureBody, stock: Option<&ResolvedStockGeometry>) -> Option<Value> {
    match &f.kind {
        FixtureKind::ViseJaws {
            preset,
            jaw_mode,
            include_vise_body,
            max_jaw_opening,
            clamp_axis,
            ..
        } => {
            let stock_span = stock.map(|s| {
                let b = s.aabb_wcs();
                match clamp_axis {
                    ViseClampAxis::Y => (b.max.y - b.min.y).max(0.0),
                    ViseClampAxis::X => (b.max.x - b.min.x).max(0.0),
                }
            });
            let within_capacity = if max_jaw_opening.value_mm > 1e-4 {
                stock_span.map(|span| span <= max_jaw_opening.value_mm + 1e-4)
            } else {
                None
            };
            let preset_str = match preset {
                VisePreset::Generic => "generic",
                VisePreset::InceptionLowProfile => "inception_low_profile",
            };
            let jaw_mode_str = match jaw_mode {
                InceptionJawMode::Serrated => "serrated",
                InceptionJawMode::StepSmooth3mm => "step_smooth_3mm",
            };
            Some(json!({
                "vise_preset": preset_str,
                "jaw_mode": jaw_mode_str,
                "include_vise_body": include_vise_body,
                "max_jaw_opening_mm": max_jaw_opening.value_mm,
                "stock_clamp_span_mm": stock_span,
                "within_jaw_capacity": within_capacity,
            }))
        }
        FixtureKind::VBlock(spec) => {
            let seating = stock.map(|s| spec.resolve_seating(s));
            Some(json!({
                "axis": spec.axis,
                "v_angle_deg": spec.v_angle_deg,
                "pair_count": spec.pair_count,
                "pair_spacing_mm": spec.pair_spacing.value_mm,
                "stock_profile": spec.stock_profile,
                "seat_mode": vblock_seat_mode_str(spec.seat_mode),
                "center_offset_xy_mm": [
                    spec.center_offset_xy[0].value_mm,
                    spec.center_offset_xy[1].value_mm,
                ],
                "z_ref": fixture_z_ref_str(spec.z_ref),
                "z_offset_mm": spec.z_offset.value_mm,
                "include_bridge_clamp": spec.include_bridge_clamp,
                "v_vertex_z_wcs_mm": seating.map(|s| s.v_vertex_z_wcs_mm),
                "block_top_z_wcs_mm": seating.map(|s| s.block_top_z_wcs_mm),
                "contacts_v_walls": seating.map(|s| s.contacts_v_walls),
            }))
        }
        FixtureKind::ParallelsPair(spec) => {
            let elev = stock.map(|s| spec.resolved_elevation_summary(s));
            let preset_str = match spec.preset {
                ParallelsPreset::ThinEighthInch => "thin_eighth_inch",
                ParallelsPreset::Thin3mm => "thin_3mm",
                ParallelsPreset::HeavyQuarterInch => "heavy_quarter_inch",
                ParallelsPreset::Heavy6mm => "heavy_6mm",
                ParallelsPreset::Custom => "custom",
            };
            Some(json!({
                "preset": preset_str,
                "clamp_axis": spec.clamp_axis,
                "parallel_width_mm": spec.parallel_width.value_mm,
                "parallel_height_mm": spec.parallel_height.value_mm,
                "parallel_length_mm": spec.parallel_length.value_mm,
                "auto_space_to_stock": spec.auto_space_to_stock,
                "z_ref": fixture_z_ref_str(spec.z_top_ref),
                "z_offset_mm": spec.z_offset.value_mm,
                "stock_bottom_z_wcs_mm": elev.map(|e| e.stock_bottom_z_wcs_mm),
                "bed_z_wcs_mm": elev.map(|e| e.bed_z_wcs_mm),
                "clear_channel_width_mm": elev.map(|e| e.clear_channel_width_mm),
                "through_cut_clearance_mm": elev.map(|e| e.through_cut_clearance_mm),
            }))
        }
        FixtureKind::SetupBlock123(spec) => {
            let standard_str = match spec.standard {
                Block123Standard::Imperial123 => "imperial_123",
                Block123Standard::Metric255075 => "metric_255075",
            };
            let orientation_str = match spec.orientation {
                Block123Orientation::Flat1Up => "flat_1_up",
                Block123Orientation::OnEdge2Up => "on_edge_2_up",
                Block123Orientation::Standing3Up => "standing_3_up",
            };
            let layout_str = match spec.layout {
                Block123Layout::RiserPair => "riser_pair",
                Block123Layout::Single => "single",
                Block123Layout::EndStop => "end_stop",
            };
            Some(json!({
                "standard": standard_str,
                "orientation": orientation_str,
                "layout": layout_str,
                "block_dimensions_mm": spec.block_dimensions_mm(),
                "height_mm": spec.height_mm(),
                "anchor_xy_mm": [
                    spec.anchor_xy[0].value_mm,
                    spec.anchor_xy[1].value_mm,
                ],
                "pair_spacing_mm": spec.pair_spacing.value_mm,
                "z_ref": fixture_z_ref_str(spec.z_ref),
                "z_offset_mm": spec.z_offset.value_mm,
                "yaw_deg": spec.yaw_deg,
            }))
        }
        _ => None,
    }
}

fn require_positive_mm(field: &str, val: f64) -> Result<f64, String> {
    if !val.is_finite() || val <= 0.0 {
        return Err(format!(
            "invalid {field} '{val}'; expected a finite number > 0"
        ));
    }
    Ok(val)
}

fn require_non_negative_mm(field: &str, val: f64) -> Result<f64, String> {
    if !val.is_finite() || val < 0.0 {
        return Err(format!(
            "invalid {field} '{val}'; expected a finite number >= 0"
        ));
    }
    Ok(val)
}

fn require_finite(field: &str, val: f64) -> Result<f64, String> {
    if !val.is_finite() {
        return Err(format!("invalid {field} '{val}'; expected a finite number"));
    }
    Ok(val)
}

fn fixture_z_ref_str(z_ref: FixtureZRef) -> &'static str {
    match z_ref {
        FixtureZRef::StockTop => "stock_top",
        FixtureZRef::StockBottom => "stock_bottom",
        FixtureZRef::WcsOrigin => "wcs_origin",
    }
}

fn parse_fixture_z_ref(raw: &str) -> Result<FixtureZRef, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "stock_top" | "stock-top" | "top" => Ok(FixtureZRef::StockTop),
        "stock_bottom" | "stock-bottom" | "bottom" => Ok(FixtureZRef::StockBottom),
        "wcs_origin" | "wcs-origin" | "wcs_z0" | "wcs-z0" | "wcs" | "origin" => {
            Ok(FixtureZRef::WcsOrigin)
        }
        other => Err(format!(
            "invalid z_ref '{other}'; expected 'stock_bottom', 'stock_top', or 'wcs_origin'"
        )),
    }
}

fn vblock_seat_mode_str(mode: VBlockSeatMode) -> &'static str {
    match mode {
        VBlockSeatMode::AutoSeatStock => "auto_seat_stock",
        VBlockSeatMode::ExplicitZ => "explicit_z",
    }
}

fn parse_vblock_seat_mode(raw: &str) -> Result<VBlockSeatMode, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "auto" | "auto_seat_stock" | "auto-seat-stock" | "auto_seat" | "auto-seat" => {
            Ok(VBlockSeatMode::AutoSeatStock)
        }
        "explicit_z" | "explicit-z" | "explicit" => Ok(VBlockSeatMode::ExplicitZ),
        other => Err(format!(
            "invalid seat_mode '{other}'; expected 'auto_seat_stock' or 'explicit_z'"
        )),
    }
}

pub(crate) fn tool_workholding_add(
    project: &mut ProjectDocument,
    assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let kind = req_str(args, "kind")?;
    let setup_idx = find_setup_index(project, arg_str(args, "setup"))?;
    let margin_override = match arg_f64(args, "margin_mm") {
        Some(margin) => Some(require_non_negative_mm("margin_mm", margin)?),
        None => None,
    };

    let added_idx = match kind {
        "vise" => {
            let preset = match arg_str(args, "vise_preset").unwrap_or("generic") {
                "generic" | "standard" | "custom" => VisePreset::Generic,
                "inception_low_profile" | "inception-low-profile" | "inception" => {
                    VisePreset::InceptionLowProfile
                }
                other => {
                    return Err(format!(
                        "invalid vise_preset '{other}'; expected 'generic' or 'inception_low_profile'"
                    ));
                }
            };
            let jaw_mode = match arg_str(args, "jaw_mode").unwrap_or("serrated") {
                "serrated" | "flush" => InceptionJawMode::Serrated,
                "step_smooth_3mm" | "step-smooth-3mm" | "reversible_step_3mm" => {
                    InceptionJawMode::StepSmooth3mm
                }
                other => {
                    return Err(format!(
                        "invalid jaw_mode '{other}'; expected 'serrated' or 'step_smooth_3mm'"
                    ));
                }
            };
            let clamp_axis_override = match arg_str(args, "clamp_axis")
                .or_else(|| arg_str(args, "axis"))
            {
                Some(ax) => Some(match ax.to_ascii_lowercase().as_str() {
                    "x" => ViseClampAxis::X,
                    "y" => ViseClampAxis::Y,
                    other => {
                        return Err(format!("invalid clamp_axis '{other}'; expected 'y' or 'x'"));
                    }
                }),
                None => None,
            };
            let fi = add_vise_preset_in_setup(project, setup_idx, preset, jaw_mode)
                .ok_or_else(|| "failed to add vise fixture".to_string())?;
            if let FixtureKind::ViseJaws {
                clamp_axis,
                include_vise_body,
                ..
            } = &mut project.setups[setup_idx].fixtures[fi].kind
            {
                if let Some(ax) = clamp_axis_override {
                    *clamp_axis = ax;
                }
                if let Some(inc) = arg_bool(args, "include_vise_body") {
                    *include_vise_body = inc;
                }
            }
            fi
        }
        "vblock" => {
            let mut spec = VBlockSpec::default();
            if let Some(ax) = arg_str(args, "axis") {
                spec.axis = match ax.to_ascii_lowercase().as_str() {
                    "x" => VBlockAxis::X,
                    "y" => VBlockAxis::Y,
                    other => {
                        return Err(format!(
                            "invalid vblock axis '{other}'; expected 'x' or 'y'"
                        ));
                    }
                };
            }
            if let Some(angle) = arg_f64(args, "v_angle_deg") {
                if !angle.is_finite() || !(30.0..=150.0).contains(&angle) {
                    return Err(format!(
                        "invalid v_angle_deg '{angle}'; expected a finite angle in [30.0, 150.0] degrees"
                    ));
                }
                spec.v_angle_deg = angle;
            }
            if let Some(w) = arg_f64(args, "block_width_mm").or_else(|| arg_f64(args, "width_mm")) {
                spec.block_width = ParamLength::from_mm(require_positive_mm("block_width_mm", w)?);
            }
            if let Some(l) = arg_f64(args, "block_length_mm").or_else(|| arg_f64(args, "length_mm"))
            {
                spec.block_length =
                    ParamLength::from_mm(require_positive_mm("block_length_mm", l)?);
            }
            if let Some(h) = arg_f64(args, "block_height_mm").or_else(|| arg_f64(args, "height_mm"))
            {
                spec.block_height =
                    ParamLength::from_mm(require_positive_mm("block_height_mm", h)?);
            }
            if let Some(gd) = arg_f64(args, "groove_depth_mm") {
                spec.groove_depth =
                    ParamLength::from_mm(require_positive_mm("groove_depth_mm", gd)?);
            }
            if let Some(pc) = arg_u32(args, "pair_count") {
                if pc == 0 || pc > 2 {
                    return Err(format!("invalid pair_count '{pc}'; expected 1 or 2"));
                }
                spec.pair_count = pc;
            }
            if let Some(ps) = arg_f64(args, "pair_spacing_mm") {
                spec.pair_spacing =
                    ParamLength::from_mm(require_positive_mm("pair_spacing_mm", ps)?);
            }
            if let Some(sp) = arg_str(args, "stock_profile") {
                spec.stock_profile = match sp.to_ascii_lowercase().as_str() {
                    "round_bar" | "round" => VBlockStockProfile::RoundBar,
                    "square_on_diamond" | "square_diamond" | "square" => {
                        VBlockStockProfile::SquareOnDiamond
                    }
                    other => {
                        return Err(format!(
                            "invalid stock_profile '{other}'; expected 'round_bar' or 'square_on_diamond'"
                        ));
                    }
                };
            }
            if let Some(sm) = arg_str(args, "seat_mode") {
                spec.seat_mode = parse_vblock_seat_mode(sm)?;
            }
            if let Some(x) = arg_f64(args, "x_mm").or_else(|| arg_f64(args, "offset_x_mm")) {
                spec.center_offset_xy[0] = ParamLength::from_mm(require_finite("x_mm", x)?);
            }
            if let Some(y) = arg_f64(args, "y_mm").or_else(|| arg_f64(args, "offset_y_mm")) {
                spec.center_offset_xy[1] = ParamLength::from_mm(require_finite("y_mm", y)?);
            }
            if let Some(zr) = arg_str(args, "z_ref") {
                spec.z_ref = parse_fixture_z_ref(zr)?;
            }
            if let Some(zo) = arg_f64(args, "z_offset_mm") {
                spec.z_offset = ParamLength::from_mm(require_finite("z_offset_mm", zo)?);
            }
            if let Some(bc) =
                arg_bool(args, "include_bridge_clamp").or_else(|| arg_bool(args, "bridge_clamp"))
            {
                spec.include_bridge_clamp = bc;
            }
            add_vblock_fixture_in_setup(project, setup_idx, spec)
                .ok_or_else(|| "failed to add V-block fixture".to_string())?
        }
        "parallels" => {
            let preset_raw = arg_str(args, "preset")
                .or_else(|| arg_str(args, "parallels_preset"))
                .unwrap_or("thin_3mm");
            let preset = match preset_raw.to_ascii_lowercase().as_str() {
                "thin_eighth_inch" | "thin-eighth" | "thin_eighth" => {
                    ParallelsPreset::ThinEighthInch
                }
                "thin_3mm" | "thin-3mm" => ParallelsPreset::Thin3mm,
                "heavy_quarter_inch" | "heavy-quarter" | "heavy_quarter" => {
                    ParallelsPreset::HeavyQuarterInch
                }
                "heavy_6mm" | "heavy-6mm" | "metric_6mm" => ParallelsPreset::Heavy6mm,
                "custom" => ParallelsPreset::Custom,
                other => {
                    return Err(format!(
                        "invalid parallels preset '{other}'; expected thin_eighth_inch, thin_3mm, heavy_quarter_inch, heavy_6mm, or custom"
                    ));
                }
            };
            let mut spec = ParallelsSpec::from_preset(preset);
            if let Some(ax) = arg_str(args, "clamp_axis").or_else(|| arg_str(args, "axis")) {
                spec.clamp_axis = match ax.to_ascii_lowercase().as_str() {
                    "x" => ViseClampAxis::X,
                    "y" => ViseClampAxis::Y,
                    other => {
                        return Err(format!("invalid clamp_axis '{other}'; expected 'y' or 'x'"));
                    }
                };
            }
            if let Some(t) =
                arg_f64(args, "thickness_mm").or_else(|| arg_f64(args, "parallel_width_mm"))
            {
                spec.parallel_width = ParamLength::from_mm(require_positive_mm("thickness_mm", t)?);
            }
            if let Some(h) =
                arg_f64(args, "height_mm").or_else(|| arg_f64(args, "parallel_height_mm"))
            {
                spec.parallel_height = ParamLength::from_mm(require_positive_mm("height_mm", h)?);
            }
            if let Some(l) =
                arg_f64(args, "length_mm").or_else(|| arg_f64(args, "parallel_length_mm"))
            {
                spec.parallel_length = ParamLength::from_mm(require_positive_mm("length_mm", l)?);
            }
            if let Some(sm) = arg_str(args, "spacing_mode") {
                spec.auto_space_to_stock = match sm.to_ascii_lowercase().as_str() {
                    "auto" | "auto_space" => true,
                    "explicit" => false,
                    other => {
                        return Err(format!(
                            "invalid spacing_mode '{other}'; expected 'auto' or 'explicit'"
                        ));
                    }
                };
            }
            if let Some(span) =
                arg_f64(args, "explicit_span_mm").or_else(|| arg_f64(args, "span_mm"))
            {
                spec.explicit_spacing =
                    ParamLength::from_mm(require_positive_mm("explicit_span_mm", span)?);
                if arg_str(args, "spacing_mode").is_none() {
                    spec.auto_space_to_stock = false;
                }
            }
            if let Some(zr) = arg_str(args, "z_ref") {
                spec.z_top_ref = parse_fixture_z_ref(zr)?;
            }
            if let Some(zo) = arg_f64(args, "z_offset_mm") {
                spec.z_offset = ParamLength::from_mm(require_finite("z_offset_mm", zo)?);
            }
            add_parallels_fixture_in_setup(project, setup_idx, spec)
                .ok_or_else(|| "failed to add parallels fixture".to_string())?
        }
        "block_123" => {
            let mut spec = SetupBlock123Spec::default();
            if let Some(std_raw) = arg_str(args, "standard") {
                spec.standard = match std_raw.to_ascii_lowercase().as_str() {
                    "imperial_123" | "imperial" => Block123Standard::Imperial123,
                    "metric_255075" | "metric" => Block123Standard::Metric255075,
                    other => {
                        return Err(format!(
                            "invalid standard '{other}'; expected 'imperial_123' or 'metric_255075'"
                        ));
                    }
                };
            }
            if let Some(ori_raw) = arg_str(args, "orientation") {
                spec.orientation = match ori_raw.to_ascii_lowercase().as_str() {
                    "flat_1_up" | "1-up" | "flat" => Block123Orientation::Flat1Up,
                    "on_edge_2_up" | "2-up" | "on_edge" | "edge2_up" => {
                        Block123Orientation::OnEdge2Up
                    }
                    "standing_3_up" | "3-up" | "standing" | "upright3_up" => {
                        Block123Orientation::Standing3Up
                    }
                    other => {
                        return Err(format!(
                            "invalid orientation '{other}'; expected 'flat_1_up', 'on_edge_2_up', or 'standing_3_up'"
                        ));
                    }
                };
            }
            if let Some(lay_raw) = arg_str(args, "layout") {
                spec.layout = match lay_raw.to_ascii_lowercase().as_str() {
                    "riser_pair" | "riser-pair" => Block123Layout::RiserPair,
                    "single" => Block123Layout::Single,
                    "end_stop" | "end-stop" => Block123Layout::EndStop,
                    other => {
                        return Err(format!(
                            "invalid layout '{other}'; expected 'riser_pair', 'single', or 'end_stop'"
                        ));
                    }
                };
            }
            if let Some(x) = arg_f64(args, "x_mm") {
                spec.anchor_xy[0] = ParamLength::from_mm(require_finite("x_mm", x)?);
            }
            if let Some(y) = arg_f64(args, "y_mm") {
                spec.anchor_xy[1] = ParamLength::from_mm(require_finite("y_mm", y)?);
            }
            if let Some(yaw) = arg_f64(args, "yaw_deg") {
                spec.yaw_deg = require_finite("yaw_deg", yaw)?;
            }
            if let Some(ps) = arg_f64(args, "pair_spacing_mm") {
                spec.pair_spacing =
                    ParamLength::from_mm(require_positive_mm("pair_spacing_mm", ps)?);
            }
            if let Some(zr) = arg_str(args, "z_ref") {
                spec.z_ref = parse_fixture_z_ref(zr)?;
            }
            if let Some(zo) = arg_f64(args, "z_offset_mm") {
                spec.z_offset = ParamLength::from_mm(require_finite("z_offset_mm", zo)?);
            }
            add_block123_fixture_in_setup(project, setup_idx, spec)
                .ok_or_else(|| "failed to add 1-2-3 setup block fixture".to_string())?
        }
        "clamp" => {
            let fi = add_fixture_preset_in_setup(project, setup_idx, QuickFixturePreset::ToeClamp)
                .ok_or_else(|| "failed to add toe clamp".to_string())?;
            if let FixtureKind::ToeClamp { anchor_xy, .. } =
                &mut project.setups[setup_idx].fixtures[fi].kind
            {
                if let Some(x) = arg_f64(args, "x_mm") {
                    anchor_xy[0] = ParamLength::from_mm(x);
                }
                if let Some(y) = arg_f64(args, "y_mm") {
                    anchor_xy[1] = ParamLength::from_mm(y);
                }
            }
            fi
        }
        "spoilboard" => {
            let t_override = match arg_f64(args, "thickness_mm") {
                Some(t) => Some(require_positive_mm("thickness_mm", t)?),
                None => None,
            };
            let ov_override = match arg_f64(args, "allowed_overcut_mm") {
                Some(ov) => Some(require_non_negative_mm("allowed_overcut_mm", ov)?),
                None => None,
            };
            let fi =
                add_fixture_preset_in_setup(project, setup_idx, QuickFixturePreset::Spoilboard)
                    .ok_or_else(|| "failed to add spoilboard".to_string())?;
            if let FixtureKind::Spoilboard { thickness, .. } =
                &mut project.setups[setup_idx].fixtures[fi].kind
                && let Some(t) = t_override
            {
                *thickness = ParamLength::from_mm(t);
            }
            if let Some(ov) = ov_override {
                project.setups[setup_idx].fixtures[fi].allowed_overcut = ParamLength::from_mm(ov);
            }
            fi
        }
        "plate" => {
            let preset = parse_plate_preset(arg_str(args, "plate_preset").unwrap_or("smw_metric"))?;
            add_fixture_plate_in_setup(project, setup_idx, preset)
                .ok_or_else(|| "failed to add fixture plate".to_string())?
        }
        "pin" => {
            let plate_idx = find_fixture_plate_index(project, setup_idx, args)?;
            let (gx, gy, has_explicit_grid) = parse_plate_grid_arg(args)?;
            let default_dia = match &project.setups[setup_idx].fixtures[plate_idx].kind {
                FixtureKind::FixturePlate { dowel_hole_dia, .. } => dowel_hole_dia.value_mm,
                _ => 6.0,
            };
            let diameter = arg_f64(args, "diameter_mm").unwrap_or(default_dia);
            let protrusion = arg_f64(args, "protrusion_mm").unwrap_or(6.0);
            let is_ref = arg_bool(args, "is_reference_datum")
                .or_else(|| arg_bool(args, "reference_datum"))
                .unwrap_or(false);
            let snap = arg_bool(args, "snap_to_nearest_valid")
                .or_else(|| arg_bool(args, "snap"))
                .unwrap_or(!has_explicit_grid);
            let pin = FixturePlatePin::new(
                "",
                arg_str(args, "name").unwrap_or("Dowel Pin"),
                GridCoord { col: gx, row: gy },
                diameter,
                protrusion,
                is_ref,
            );
            let pin_idx =
                add_plate_dowel_pin(project, setup_idx, plate_idx, pin, snap).ok_or_else(|| {
                    format!(
                        "failed to add dowel pin at grid ({gx},{gy}) on fixture plate (incompatible or occupied hole slot)"
                    )
                })?;
            if let FixtureKind::FixturePlate {
                hole_pattern,
                grid_pitch,
                plate_width_x,
                plate_depth_y,
                threaded_hole_dia,
                dowel_hole_dia,
                pins,
                clamps,
                ..
            } = &mut project.setups[setup_idx].fixtures[plate_idx].kind
            {
                let slot_issues = validate_fixture_plate_slots(
                    grid_pitch.value_mm,
                    *hole_pattern,
                    plate_width_x.value_mm,
                    plate_depth_y.value_mm,
                    threaded_hole_dia.value_mm,
                    dowel_hole_dia.value_mm,
                    pins,
                    clamps,
                );
                if let Some(err_issue) = slot_issues.iter().find(|i| i.is_error()) {
                    let msg = err_issue.message.clone();
                    if pin_idx < pins.len() {
                        pins.remove(pin_idx);
                    }
                    return Err(format!("invalid plate pin placement: {msg}"));
                }
            }
            plate_idx
        }
        "plate_clamp" => {
            let plate_idx = find_fixture_plate_index(project, setup_idx, args)?;
            let (gx, gy, has_explicit_grid) = parse_plate_grid_arg(args)?;
            let yaw_deg = arg_f64(args, "yaw_deg").unwrap_or(0.0);
            let snap = arg_bool(args, "snap_to_nearest_valid")
                .or_else(|| arg_bool(args, "snap"))
                .unwrap_or(!has_explicit_grid);
            let mut clamp = FixturePlateClamp::default_at(
                "",
                arg_str(args, "name").unwrap_or("Plate Clamp"),
                GridCoord { col: gx, row: gy },
                yaw_deg,
                arg_f64(args, "strap_height_mm").unwrap_or(6.0),
            );
            if let Some(strap) = arg_vec3(args, "strap_mm")? {
                clamp.strap_length =
                    ParamLength::from_mm(require_positive_mm("strap_mm[0]", strap[0])?);
                clamp.strap_width =
                    ParamLength::from_mm(require_positive_mm("strap_mm[1]", strap[1])?);
                clamp.strap_height =
                    ParamLength::from_mm(require_positive_mm("strap_mm[2]", strap[2])?);
            }
            if let Some(l) = arg_f64(args, "strap_length_mm") {
                clamp.strap_length =
                    ParamLength::from_mm(require_positive_mm("strap_length_mm", l)?);
            }
            if let Some(w) = arg_f64(args, "strap_width_mm") {
                clamp.strap_width = ParamLength::from_mm(require_positive_mm("strap_width_mm", w)?);
            }
            if let Some(h) = arg_f64(args, "strap_height_mm") {
                clamp.strap_height =
                    ParamLength::from_mm(require_positive_mm("strap_height_mm", h)?);
            }
            if let Some(nose) = arg_f64(args, "nose_overhang_mm") {
                clamp.nose_overhang =
                    ParamLength::from_mm(require_non_negative_mm("nose_overhang_mm", nose)?);
            }
            if let Some(zr) = arg_str(args, "z_ref") {
                clamp.z_reference = parse_fixture_z_ref(zr)?;
            }
            if let Some(zo) = arg_f64(args, "z_offset_mm") {
                clamp.z_offset = ParamLength::from_mm(require_finite("z_offset_mm", zo)?);
            }
            let clamp_idx =
                add_plate_clamp(project, setup_idx, plate_idx, clamp, snap).ok_or_else(|| {
                    format!(
                        "failed to add clamp at grid ({gx},{gy}) on fixture plate (incompatible or occupied hole slot)"
                    )
                })?;
            if let FixtureKind::FixturePlate {
                hole_pattern,
                grid_pitch,
                plate_width_x,
                plate_depth_y,
                threaded_hole_dia,
                dowel_hole_dia,
                pins,
                clamps,
                ..
            } = &mut project.setups[setup_idx].fixtures[plate_idx].kind
            {
                let slot_issues = validate_fixture_plate_slots(
                    grid_pitch.value_mm,
                    *hole_pattern,
                    plate_width_x.value_mm,
                    plate_depth_y.value_mm,
                    threaded_hole_dia.value_mm,
                    dowel_hole_dia.value_mm,
                    pins,
                    clamps,
                );
                if let Some(err_issue) = slot_issues.iter().find(|i| i.is_error()) {
                    let msg = err_issue.message.clone();
                    if clamp_idx < clamps.len() {
                        clamps.remove(clamp_idx);
                    }
                    return Err(format!("invalid plate clamp placement: {msg}"));
                }
            }
            plate_idx
        }
        "rotary" => {
            let preset = match arg_str(args, "rotary_preset")
                .unwrap_or("carvera_air")
                .trim()
                .to_ascii_lowercase()
                .replace('-', "_")
                .as_str()
            {
                "makera_z1" | "makera_z1_4th_axis" => RotaryFixturePreset::MakeraZ14thAxis,
                "generic" | "custom" => RotaryFixturePreset::Custom,
                _ => RotaryFixturePreset::CarveraAir4thAxis,
            };
            let fi = add_rotary_module_fixture_in_setup(project, setup_idx, preset)
                .ok_or_else(|| "failed to add rotary module fixture".to_string())?;
            if let FixtureKind::RotaryModule(ref mut spec) =
                project.setups[setup_idx].fixtures[fi].kind
            {
                if let Some(chuck_raw) =
                    arg_str(args, "chuck_kind").or_else(|| arg_str(args, "chuck"))
                {
                    spec.chuck_kind = match chuck_raw
                        .trim()
                        .to_ascii_lowercase()
                        .replace('-', "_")
                        .as_str()
                    {
                        "3_jaw" | "three_jaw" | "3jaw" => RotaryChuckKind::ThreeJaw,
                        "4_jaw" | "four_jaw" | "4jaw" => RotaryChuckKind::FourJaw,
                        other => {
                            return Err(format!(
                                "invalid chuck_kind '{other}'; expected 'three_jaw' or 'four_jaw'"
                            ));
                        }
                    };
                }
                if let Some(jaw_raw) =
                    arg_str(args, "jaw_orientation").or_else(|| arg_str(args, "jaws"))
                {
                    spec.jaw_orientation = match jaw_raw.trim().to_ascii_lowercase().as_str() {
                        "forward" => RotaryJawOrientation::Forward,
                        "reverse" => RotaryJawOrientation::Reverse,
                        other => {
                            return Err(format!(
                                "invalid jaw_orientation '{other}'; expected 'forward' or 'reverse'"
                            ));
                        }
                    };
                }
                if let Some(tail) =
                    arg_bool(args, "include_tailstock").or_else(|| arg_bool(args, "tailstock"))
                {
                    spec.include_tailstock = tail;
                }
            }
            fi
        }
        "model" => {
            let model_id = req_str(args, "model_id")?;
            let model_entry = project
                .models
                .iter()
                .find(|m| m.id.eq_ignore_ascii_case(model_id))
                .ok_or_else(|| format!("model '{model_id}' not found in project"))?;
            let id = format!(
                "fixture_model_{}",
                project.setups[setup_idx].fixtures.len() + 1
            );
            let name = arg_str(args, "name").unwrap_or(&model_entry.id).to_string();
            let body = FixtureBody {
                id,
                name,
                enabled: true,
                clearance_margin: ParamLength::from_mm(arg_f64(args, "margin_mm").unwrap_or(2.0)),
                allowed_overcut: ParamLength::from_mm(0.0),
                kind: FixtureKind::ImportedModel {
                    model_id: model_entry.id.clone(),
                    offset_wcs: [
                        ParamLength::from_mm(0.0),
                        ParamLength::from_mm(0.0),
                        ParamLength::from_mm(0.0),
                    ],
                    rotate_deg: [0.0, 0.0, 0.0],
                },
                color_rgba: None,
            };
            project.setups[setup_idx].fixtures.push(body);
            project.setups[setup_idx].fixtures.len() - 1
        }
        other => {
            return Err(format!(
                "unsupported workholding kind '{other}'; expected vise, vblock, parallels, block_123, clamp, spoilboard, plate, pin, plate_clamp, rotary, or model"
            ));
        }
    };

    if let Some(name) = arg_str(args, "name")
        && kind != "pin"
        && kind != "plate_clamp"
    {
        project.setups[setup_idx].fixtures[added_idx].name = name.to_string();
    }
    if let Some(valid_margin) = margin_override {
        project.setups[setup_idx].fixtures[added_idx].clearance_margin =
            ParamLength::from_mm(valid_margin);
    }

    let composed_doc = assets
        .composed_setup_cad(project, setup_idx)
        .unwrap_or_else(|_| assets.primary_cad().clone());
    let resolved_setup = project.setups[setup_idx]
        .resolve_with_sketches(&composed_doc, &project.sketches, project.display_units)
        .ok();
    let resolved_solids = resolved_setup
        .as_ref()
        .and_then(|r| {
            resolve_setup_fixtures(
                &project.setups[setup_idx],
                r,
                project.display_units,
                |mid| assets.fixture_cads.get(mid),
            )
            .ok()
        })
        .unwrap_or_default();
    let solid = resolved_solids.get(added_idx);
    let f = &project.setups[setup_idx].fixtures[added_idx];
    let mut resp = json!({
        "setup_id": project.setups[setup_idx].id,
        "fixture_id": f.id,
        "fixture_name": f.name,
        "kind": f.kind.short_badge(),
        "fixture_count": project.setups[setup_idx].fixtures.len(),
        "triangle_count": solid.map(|s| s.mesh_wcs.triangles.len()).unwrap_or(0),
        "aabb_min_wcs": solid.map(|s| [s.aabb_wcs.min.x, s.aabb_wcs.min.y, s.aabb_wcs.min.z]),
        "aabb_max_wcs": solid.map(|s| [s.aabb_wcs.max.x, s.aabb_wcs.max.y, s.aabb_wcs.max.z]),
    });
    if let Some(telemetry) = fixture_telemetry_json(f, resolved_setup.as_ref().map(|r| &r.stock))
        && let Some(obj) = resp.as_object_mut()
    {
        obj.insert("telemetry".to_string(), telemetry);
    }
    if let FixtureKind::FixturePlate {
        preset,
        hole_pattern,
        grid_pitch,
        plate_width_x,
        plate_depth_y,
        threaded_hole_dia,
        dowel_hole_dia,
        pins,
        clamps,
        ..
    } = &f.kind
        && let Some(obj) = resp.as_object_mut()
    {
        let slot_issues = validate_fixture_plate_slots(
            grid_pitch.value_mm,
            *hole_pattern,
            plate_width_x.value_mm,
            plate_depth_y.value_mm,
            threaded_hole_dia.value_mm,
            dowel_hole_dia.value_mm,
            pins,
            clamps,
        );
        obj.insert("plate_preset".to_string(), json!(preset));
        obj.insert("grid_pitch_mm".to_string(), json!(grid_pitch.value_mm));
        obj.insert("pin_count".to_string(), json!(pins.len()));
        obj.insert("clamp_count".to_string(), json!(clamps.len()));
        obj.insert("slot_issues".to_string(), json!(slot_issues));
        if kind == "pin"
            && let Some(last_pin) = pins.last()
        {
            obj.insert("pin_id".to_string(), json!(last_pin.id));
            obj.insert(
                "grid".to_string(),
                json!([last_pin.grid.col, last_pin.grid.row]),
            );
        }
        if kind == "plate_clamp"
            && let Some(last_clamp) = clamps.last()
        {
            obj.insert("clamp_id".to_string(), json!(last_clamp.id));
            obj.insert(
                "bolt_grid".to_string(),
                json!([last_clamp.bolt_grid.col, last_clamp.bolt_grid.row]),
            );
        }
    }
    Ok(resp)
}

fn parse_plate_preset(raw: &str) -> Result<FixturePlatePreset, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "smw_metric" | "smw_20mm" | "smw_metric_20mm" | "20mm" | "metric_20mm" => {
            Ok(FixturePlatePreset::SmwMetric20mm)
        }
        "smw_carvera_air" | "smw_carvera_air_20mm" | "carvera_air" | "carvera_air_20mm" => {
            Ok(FixturePlatePreset::SmwCarveraAir20mm)
        }
        "smw_imperial" | "smw_half_inch" | "smw_imperial_half_inch" | "half_inch" => {
            Ok(FixturePlatePreset::SmwImperialHalfInch)
        }
        "smw_imperial_1in" | "smw_1in" | "smw_one_inch" | "smw_imperial_one_inch" | "1in" => {
            Ok(FixturePlatePreset::SmwImperialOneInch)
        }
        "smw_micro" | "smw_10mm" | "smw_micro_10mm" | "10mm" => {
            Ok(FixturePlatePreset::SmwMicro10mm)
        }
        "custom" => Ok(FixturePlatePreset::Custom),
        other => Err(format!(
            "invalid plate_preset '{other}'; expected smw_metric, smw_carvera_air, smw_imperial, smw_imperial_1in, smw_micro, or custom"
        )),
    }
}

fn find_fixture_plate_index(
    project: &ProjectDocument,
    setup_idx: usize,
    args: &Value,
) -> Result<usize, String> {
    if let Some(fid) = arg_str(args, "fixture_id").or_else(|| arg_str(args, "fixture")) {
        project.setups[setup_idx]
            .fixtures
            .iter()
            .position(|f| {
                matches!(f.kind, FixtureKind::FixturePlate { .. })
                    && (f.id.eq_ignore_ascii_case(fid) || f.name.eq_ignore_ascii_case(fid))
            })
            .ok_or_else(|| format!("fixture plate '{fid}' not found in setup"))
    } else {
        project.setups[setup_idx]
            .fixtures
            .iter()
            .position(|f| matches!(f.kind, FixtureKind::FixturePlate { .. }))
            .ok_or_else(|| {
                "no modular fixture plate found in setup; add kind='plate' first".to_string()
            })
    }
}

fn parse_plate_grid_arg(args: &Value) -> Result<(i32, i32, bool), String> {
    if let Some(arr) = args.get("grid").and_then(Value::as_array) {
        if arr.len() != 2 {
            return Err("'grid' must be a 2-element integer array [col, row]".to_string());
        }
        let col = arr[0]
            .as_i64()
            .and_then(|v| i32::try_from(v).ok())
            .ok_or_else(|| "'grid[0]' must be an integer".to_string())?;
        let row = arr[1]
            .as_i64()
            .and_then(|v| i32::try_from(v).ok())
            .ok_or_else(|| "'grid[1]' must be an integer".to_string())?;
        return Ok((col, row, true));
    }
    if let (Some(c), Some(r)) = (
        args.get("col")
            .and_then(Value::as_i64)
            .and_then(|v| i32::try_from(v).ok()),
        args.get("row")
            .and_then(Value::as_i64)
            .and_then(|v| i32::try_from(v).ok()),
    ) {
        return Ok((c, r, true));
    }
    let gx = arg_f64(args, "x_mm").unwrap_or(0.0) as i32;
    let gy = arg_f64(args, "y_mm").unwrap_or(0.0) as i32;
    Ok((gx, gy, false))
}

pub(crate) fn tool_workholding_remove(
    project: &mut ProjectDocument,
    args: &Value,
) -> Result<Value, String> {
    let setup_idx = find_setup_index(project, arg_str(args, "setup"))?;
    let sel = req_str(args, "fixture")?;
    let fixtures = &mut project.setups[setup_idx].fixtures;
    let pos = fixtures
        .iter()
        .position(|f| f.id.eq_ignore_ascii_case(sel) || f.name.eq_ignore_ascii_case(sel))
        .or_else(|| sel.parse::<usize>().ok().filter(|&i| i < fixtures.len()))
        .ok_or_else(|| format!("fixture '{sel}' not found in setup"))?;
    let removed = project.setups[setup_idx].fixtures.remove(pos);
    let setup_id = project.setups[setup_idx].id.clone();
    let remaining = project.setups[setup_idx].fixtures.len();
    Ok(json!({
        "setup_id": setup_id,
        "removed_fixture_id": removed.id,
        "remaining_fixtures": remaining,
    }))
}

pub(crate) fn tool_workholding_wizard(
    project: &mut ProjectDocument,
    assets: &LoadedCadAssets,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let wizard = req_str(args, "wizard")?;
    let setup_idx = find_setup_index(project, arg_str(args, "setup"))?;
    let flip_axis = match arg_str(args, "flip_axis").unwrap_or("x") {
        "y" | "Y" => FlipAxis::YAxis,
        _ => FlipAxis::XAxis,
    };

    let composed_doc = assets.composed_setup_cad(project, setup_idx)?;
    match wizard {
        "flip_jig" => {
            let mut cfg = FlipJigConfig {
                flip_axis,
                ..FlipJigConfig::default()
            };
            if let Some(d) = arg_f64(args, "pin_diameter_mm") {
                cfg.pin_diameter_mm = d.max(1.0);
            }
            if let Some(pc) = arg_u32(args, "pin_count") {
                cfg.pin_count = match pc {
                    4 => FlipJigPinCount::FourSymmetric,
                    _ => FlipJigPinCount::TwoOnAxis,
                };
            }
            if let Some(c) = arg_f64(args, "pin_fit_clearance_mm") {
                cfg.pin_fit_clearance_mm = c;
            }
            if let Some(py) = arg_f64(args, "poka_yoke_offset_mm") {
                cfg.poka_yoke_offset_mm = py;
            }
            if let Some(em) = arg_f64(args, "edge_margin_mm") {
                cfg.edge_margin_mm = em;
            }
            if let Some(pd) = arg_f64(args, "pin_depth_mm") {
                cfg.stock_pin_depth_mm = pd;
            }
            if let Some(sb) = arg_bool(args, "include_spoilboard_setup") {
                cfg.include_spoilboard_setup = sb;
            }
            let plan = build_two_sided_flip_jig(
                &composed_doc,
                &project.setups[setup_idx],
                &project.sketches,
                project.display_units,
                &cfg,
            )
            .map_err(|e| format!("flip_jig wizard failed: {e}"))?;
            let pin_centers_s1: Vec<[f64; 2]> = plan
                .pin_centers_setup1_wcs
                .iter()
                .map(|p| [p.x, p.y])
                .collect();
            let pin_centers_s2: Vec<[f64; 2]> = plan
                .pin_centers_setup2_wcs
                .iter()
                .map(|p| [p.x, p.y])
                .collect();
            let flip_centerline_mm = plan.flip_centerline_mm;
            let hole_diameter_mm = plan.hole_diameter_mm;
            let max_symmetry_error_mm = plan.max_symmetry_error_mm;
            let min_part_clearance_mm = plan.min_part_clearance_mm;
            let pin_sketch_entity_count = plan.pin_sketch.entities.len();
            let created_setup_id = plan.setup2_flip.id.clone();
            apply_flip_jig_plan(project, setup_idx, plan);
            Ok(json!({
                "wizard": "flip_jig",
                "flip_axis": match cfg.flip_axis { FlipAxis::XAxis => "x", FlipAxis::YAxis => "y" },
                "flip_centerline_mm": flip_centerline_mm,
                "hole_diameter_mm": hole_diameter_mm,
                "pin_count": pin_centers_s1.len(),
                "pin_centers_setup1_wcs": pin_centers_s1,
                "pin_centers_setup2_wcs": pin_centers_s2,
                "max_symmetry_error_mm": max_symmetry_error_mm,
                "min_part_clearance_mm": min_part_clearance_mm,
                "pin_sketch_entity_count": pin_sketch_entity_count,
                "created_setup_id": created_setup_id,
                "setup_count": project.setups.len(),
                "warnings": Vec::<String>::new(),
            }))
        }
        "plate_flip_wizard" => {
            let preset = match arg_str(args, "plate_preset").or_else(|| arg_str(args, "preset")) {
                Some(raw) => parse_plate_preset(raw)?,
                None => FixturePlatePreset::SmwMetric20mm,
            };
            let mut cfg = FixturePlateWorkflowConfig::for_preset(preset);
            cfg.flip_axis = flip_axis;
            if let Some(pc) = arg_u32(args, "pin_count") {
                cfg.pin_count = match pc {
                    4 => FlipJigPinCount::FourSymmetric,
                    _ => FlipJigPinCount::TwoOnAxis,
                };
            }
            if let Some(d) = arg_f64(args, "pin_diameter_mm") {
                cfg.pin_diameter_mm = d.max(1.0);
            }
            if let Some(p) = arg_f64(args, "pin_protrusion_mm") {
                cfg.pin_protrusion_mm = p;
            }
            if let Some(bd) = arg_f64(args, "pin_bore_depth_mm") {
                cfg.pin_bore_depth_mm = bd;
            }
            if let Some(cc) = arg_u32(args, "clamp_count") {
                cfg.clamp_count = u8::try_from(cc).unwrap_or(2);
            }
            if let Some(vp) = arg_bool(args, "include_vise_prep_setup")
                .or_else(|| arg_bool(args, "include_vise_prep"))
            {
                cfg.include_vise_prep_setup = vp;
            }
            if let Some(anc) = arg_bool(args, "anchor_wcs_to_reference_pin")
                .or_else(|| arg_bool(args, "probed_pin_wcs"))
            {
                cfg.anchor_wcs_to_reference_pin = anc;
            }
            if let Some(zd) = arg_str(args, "z_datum") {
                cfg.z_datum = parse_pin_z_datum(zd)?;
            }
            if let Some(lf) = arg_bool(args, "include_localized_facing")
                .or_else(|| arg_bool(args, "localized_facing"))
            {
                cfg.include_localized_facing = lf;
            }
            if let Some(pt) = arg_bool(args, "include_perimeter_tabs")
                .or_else(|| arg_bool(args, "perimeter_tabs"))
            {
                cfg.include_perimeter_tabs = pt;
            }
            if let Some(em) = arg_bool(args, "emit_probe_datum_macro")
                .or_else(|| arg_bool(args, "emit_probe_macro"))
            {
                cfg.emit_probe_datum_macro = em;
            }
            let plan = build_fixture_plate_workflow(
                &composed_doc,
                &project.setups[setup_idx],
                &project.sketches,
                &project.tools,
                project.display_units,
                &cfg,
            )
            .map_err(|e| format!("plate_flip_wizard failed: {e}"))?;
            let grid_pitch_mm = plan.grid_pitch_mm;
            let pin_spacing_mm = plan.pin_spacing_mm;
            let max_flip_alignment_error_mm = plan.max_flip_alignment_error_mm;
            let pin_grid_coords: Vec<[i32; 2]> = plan
                .pin_grid_coords
                .iter()
                .map(|g| [g.col, g.row])
                .collect();
            let setup2_pin_grid_coords: Vec<[i32; 2]> = plan
                .setup2_pin_grid_coords
                .iter()
                .map(|g| [g.col, g.row])
                .collect();
            let clamp_grid_coords: Vec<[i32; 2]> = plan
                .clamp_grid_coords
                .iter()
                .map(|g| [g.col, g.row])
                .collect();
            let report = apply_fixture_plate_workflow_plan(project, setup_idx, plan)
                .map_err(|e| format!("plate_flip_wizard apply failed: {e}"))?;
            let created_setup_id = project.setups.get(report.setup2_idx).map(|s| s.id.clone());
            Ok(json!({
                "wizard": "plate_flip_wizard",
                "preset": cfg.plate_preset,
                "grid_pitch_mm": grid_pitch_mm,
                "pin_spacing_mm": pin_spacing_mm,
                "max_flip_alignment_error_mm": max_flip_alignment_error_mm,
                "pin_grid_coords": pin_grid_coords,
                "setup2_pin_grid_coords": setup2_pin_grid_coords,
                "clamp_grid_coords": clamp_grid_coords,
                "vise_prep_setup_idx": report.vise_prep_setup_idx,
                "setup1_idx": report.setup1_idx,
                "setup2_idx": report.setup2_idx,
                "probed_pin_wcs": cfg.anchor_wcs_to_reference_pin,
                "emit_probe_macro": cfg.emit_probe_datum_macro,
                "pin_sketch_id": report.pin_sketch_id,
                "setup1_plate_fixture_id": report.setup1_plate_fixture_id,
                "created_setup_id": created_setup_id,
                "warnings": report.warnings,
                "setup_count": project.setups.len(),
            }))
        }
        "soft_jaws" => {
            let mut cfg = SoftJawConfig::default();
            if let Some(ax) = arg_str(args, "clamp_axis").or_else(|| arg_str(args, "axis")) {
                cfg.clamp_axis = match ax.trim().to_ascii_lowercase().as_str() {
                    "x" => ViseClampAxis::X,
                    "y" => ViseClampAxis::Y,
                    other => {
                        return Err(format!("invalid clamp_axis '{other}'; expected 'x' or 'y'"));
                    }
                };
            }
            if let Some(v) = arg_f64(args, "jaw_width_mm") {
                cfg.jaw_width_mm = v;
            }
            if let Some(v) = arg_f64(args, "jaw_depth_mm") {
                cfg.jaw_depth_mm = v;
            }
            if let Some(v) = arg_f64(args, "jaw_height_mm") {
                cfg.jaw_height_mm = v;
            }
            if let Some(v) = arg_f64(args, "jaw_gap_mm") {
                cfg.jaw_gap_mm = v;
            }
            if let Some(v) = arg_f64(args, "grip_depth_mm") {
                cfg.grip_depth_mm = v;
            }
            if let Some(v) = arg_f64(args, "part_clearance_mm") {
                cfg.part_clearance_mm = v;
            }
            if let Some(v) = arg_f64(args, "corner_relief_radius_mm") {
                cfg.corner_relief_radius_mm = v;
            }
            if let Some(create_setup) =
                arg_bool(args, "create_machining_setup").or_else(|| arg_bool(args, "add_setup"))
            {
                cfg.output_mode = if create_setup {
                    chip_project::SoftJawOutputMode::Both
                } else {
                    chip_project::SoftJawOutputMode::PrintableStl
                };
            }
            if let Some(bp) = arg_str(args, "bolt_pattern") {
                cfg.mounting_bolt_pattern = match bp.to_ascii_lowercase().as_str() {
                    "none" | "blank" => SoftJawBoltPattern::None,
                    "kurt6" | "kurt-6" | "kurt" => SoftJawBoltPattern::Kurt6Inch,
                    "milo4" | "milo-4" | "milo" => SoftJawBoltPattern::Milo4Inch,
                    "carvera" | "carvera-mod" => SoftJawBoltPattern::CarveraModVise,
                    "inception_low_profile" | "inception-low-profile" | "inception" => {
                        SoftJawBoltPattern::InceptionLowProfile
                    }
                    other => {
                        return Err(format!(
                            "invalid bolt_pattern '{other}'; expected none, kurt6, milo4, carvera, or inception_low_profile"
                        ));
                    }
                };
            }
            let plan = build_soft_jaw_plan(
                &composed_doc,
                &project.setups[setup_idx],
                &project.sketches,
                project.display_units,
                &cfg,
            )
            .map_err(|e| format!("soft_jaws wizard failed: {e}"))?;

            let mut exported_fixed: Option<String> = None;
            let mut exported_movable: Option<String> = None;
            if let Some(dir_raw) = arg_str(args, "export_stl_dir") {
                let stl_dir = super::backplot::resolve_workspace_scoped_output_path(
                    ctx,
                    dir_raw,
                    "export_stl_dir",
                )?;
                std::fs::create_dir_all(&stl_dir).map_err(|e| {
                    format!(
                        "failed to create export_stl_dir '{}': {e}",
                        stl_dir.display()
                    )
                })?;
                if let Some(ref bytes) = plan.fixed_jaw_stl {
                    let p = stl_dir.join("fixed_jaw.stl");
                    std::fs::write(&p, bytes)
                        .map_err(|e| format!("failed to write '{}': {e}", p.display()))?;
                    exported_fixed = Some(p.display().to_string());
                }
                if let Some(ref bytes) = plan.movable_jaw_stl {
                    let p = stl_dir.join("movable_jaw.stl");
                    std::fs::write(&p, bytes)
                        .map_err(|e| format!("failed to write '{}': {e}", p.display()))?;
                    exported_movable = Some(p.display().to_string());
                }
            }

            let jaw_width_mm = plan.jaw_width_mm;
            let jaw_depth_mm = plan.jaw_depth_mm;
            let jaw_height_mm = plan.jaw_height_mm;
            let grip_depth_mm = plan.grip_depth_mm;
            let part_clearance_mm = plan.part_clearance_mm;
            let corner_relief_count = plan.corner_relief_count;
            let has_both_pockets = !plan.fixed_pocket_2d.regions.is_empty()
                && !plan.movable_pocket_2d.regions.is_empty();
            let fixed_jaw_triangle_count = plan.fixed_jaw_triangle_count;
            let movable_jaw_triangle_count = plan.movable_jaw_triangle_count;
            let created_setup_id = plan.machining_setup.as_ref().map(|s| s.id.clone());
            apply_soft_jaw_plan(project, plan);
            Ok(json!({
                "wizard": "soft_jaws",
                "jaw_width_mm": jaw_width_mm,
                "jaw_depth_mm": jaw_depth_mm,
                "jaw_height_mm": jaw_height_mm,
                "grip_depth_mm": grip_depth_mm,
                "part_clearance_mm": part_clearance_mm,
                "corner_relief_count": corner_relief_count,
                "has_both_pockets": has_both_pockets,
                "fixed_jaw_triangle_count": fixed_jaw_triangle_count,
                "movable_jaw_triangle_count": movable_jaw_triangle_count,
                "exported_fixed_jaw_stl": exported_fixed,
                "exported_movable_jaw_stl": exported_movable,
                "created_setup_id": created_setup_id,
                "warnings": Vec::<String>::new(),
                "setup_count": project.setups.len(),
            }))
        }
        other => Err(format!(
            "unsupported wizard '{other}'; expected flip_jig, plate_flip_wizard, or soft_jaws"
        )),
    }
}

pub(crate) fn tool_keepout_manage(
    project: &mut ProjectDocument,
    args: &Value,
) -> Result<Value, String> {
    let action = req_str(args, "action")?;
    match action {
        "list" => {
            let list: Vec<Value> = project
                .avoid_regions
                .iter()
                .map(|r| {
                    json!({
                        "id": r.id,
                        "name": r.name,
                        "clearance_mm": r.radial_clearance.as_ref().map(|c| c.value_mm),
                        "selection_count": r.selections.len(),
                    })
                })
                .collect();
            Ok(json!({ "keepouts": list }))
        }
        "add" => {
            let (default_id, default_name) =
                next_shared_avoid_id_and_name(project, arg_str(args, "name"));
            let id = arg_str(args, "id")
                .map(ToOwned::to_owned)
                .unwrap_or(default_id);
            let name = arg_str(args, "name")
                .map(ToOwned::to_owned)
                .unwrap_or(default_name);
            let clearance =
                ParamLength::from_mm(arg_f64(args, "clearance_mm").unwrap_or(2.0).max(0.0));
            let sketch_sels: Vec<String> = args
                .get("sketch_entities")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(ToOwned::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let selections = build_sketch_selections(project, &sketch_sels)?;
            project.avoid_regions.push(SharedAvoidRegion {
                id: id.clone(),
                name: name.clone(),
                selections,
                fixture_ids: Vec::new(),
                radial_clearance: Some(clearance),
                axial_clearance: None,
                suppressed: false,
            });
            Ok(json!({ "id": id, "name": name }))
        }
        "edit" => {
            let idx = find_avoid_index(project, req_str(args, "id")?)?;
            if let Some(name) = arg_str(args, "name") {
                project.avoid_regions[idx].name = name.to_string();
            }
            if let Some(c) = arg_f64(args, "clearance_mm") {
                project.avoid_regions[idx].radial_clearance =
                    Some(ParamLength::from_mm(c.max(0.0)));
            }
            if let Some(arr) = args.get("sketch_entities").and_then(Value::as_array) {
                let sels: Vec<String> = arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect();
                project.avoid_regions[idx].selections = build_sketch_selections(project, &sels)?;
            }
            let rid = project.avoid_regions[idx].id.clone();
            mark_shared_avoid_dependents_dirty(project, &rid);
            Ok(json!({ "updated_keepout_id": rid }))
        }
        "remove" => {
            let idx = find_avoid_index(project, req_str(args, "id")?)?;
            let removed = project.avoid_regions.remove(idx);
            for setup in &mut project.setups {
                for op in &mut setup.operations {
                    op.avoid.shared_region_ids.retain(|s| s != &removed.id);
                    op.mark_dirty();
                }
            }
            Ok(json!({ "removed_keepout_id": removed.id }))
        }
        "link" | "unlink" => {
            let idx = find_avoid_index(project, req_str(args, "id")?)?;
            let rid = project.avoid_regions[idx].id.clone();
            let (si, oi) = find_op_indices(project, req_str(args, "op")?, arg_str(args, "setup"))?;
            let want_linked = action == "link";
            let currently_linked = project.setups[si].operations[oi]
                .avoid
                .shared_region_ids
                .iter()
                .any(|s| s == &rid);
            if currently_linked != want_linked {
                let mut hist = UndoHistory::default();
                toggle_shared_avoid_link(project, &mut hist, si, oi, &rid);
            }
            Ok(json!({
                "keepout_id": rid,
                "op_id": project.setups[si].operations[oi].id,
                "linked": want_linked,
            }))
        }
        "apply_to_setup" => {
            let idx = find_avoid_index(project, req_str(args, "id")?)?;
            let rid = project.avoid_regions[idx].id.clone();
            let si = find_setup_index(project, arg_str(args, "setup"))?;
            let mut hist = UndoHistory::default();
            let changed = set_shared_avoid_for_all_setup_ops(project, &mut hist, si, &rid, true);
            Ok(json!({
                "keepout_id": rid,
                "setup_id": project.setups[si].id,
                "changed": changed,
            }))
        }
        other => Err(format!("unsupported keepout_manage action '{other}'")),
    }
}
