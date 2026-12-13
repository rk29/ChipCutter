//! Setups, WCS, oriented stock, per-Setup model pose, 4th-axis rotary, workholding hardware/wizards,
//! and shared Avoid / Keep-Out regions.

use chip_cad::BodyId;
use chip_cam::{
    Block123Layout, Block123Orientation, Block123Standard, FixedBoxXyAlign, FixedBoxZAlign,
    FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin, FixturePlatePreset, FixtureZRef,
    GridCoord, InceptionJawMode, ParallelsPreset, ParallelsSpec, ResolvedStockGeometry,
    RotaryAxisKind, RotaryDriveMode, RotaryFixturePreset, SetupBlock123Spec, SetupModelTransform,
    SetupPartPlacement, SharedAvoidRegion, StockAxis, StockConfig, StockTransform, VBlockAxis,
    VBlockSeatMode, VBlockSpec, VBlockStockProfile, ViseClampAxis, VisePreset, WcsOrientationMode,
    WcsOriginMode, resolve_setup_fixtures,
};
use chip_math::ParamLength;
use chip_project::{
    FixturePlateWorkflowConfig, FlipAxis, FlipJigConfig, FlipJigPinCount, ProjectDocument,
    QuickFixturePreset, SoftJawBoltPattern, SoftJawConfig, UndoHistory,
    add_block123_fixture_in_setup, add_fixture_plate_in_setup, add_fixture_preset_in_setup,
    add_parallels_fixture_in_setup, add_plate_clamp, add_plate_dowel_pin,
    add_rotary_module_fixture_in_setup, add_setup_in_project, add_vblock_fixture_in_setup,
    add_vise_preset_in_setup, apply_fixture_plate_workflow_plan, apply_flip_jig_plan,
    apply_soft_jaw_plan, build_fixture_plate_workflow, build_soft_jaw_plan,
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
    let resolved_json = setup
        .resolve_with_sketches(&composed_doc, &project.sketches, project.display_units)
        .ok()
        .map(|r| {
            let sa = r.stock.aabb_wcs();
            let ma = r.model_aabb_wcs;
            json!({
                "stock_aabb_min_wcs": [sa.min.x, sa.min.y, sa.min.z],
                "stock_aabb_max_wcs": [sa.max.x, sa.max.y, sa.max.z],
                "stock_size_mm": [sa.size().x, sa.size().y, sa.size().z],
                "model_aabb_min_wcs": [ma.min.x, ma.min.y, ma.min.z],
                "model_aabb_max_wcs": [ma.max.x, ma.max.y, ma.max.z],
                "clearance_z_wcs": r.clearance_z_wcs,
                "retract_z_wcs": r.retract_z_wcs,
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
        "rotary": setup.rotary,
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
    let mode = req_str(args, "mode")?;
    let stock = match mode {
        "relative_box" => {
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
        "fixed_box" => {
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
        "cylinder" => {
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
    if let Some(rot) = arg_vec3(args, "stock_rot_xyz_deg")? {
        let xf =
            StockTransform::with_euler_deg(rot, project.setups[idx].stock_transform.translate_mm);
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

pub(crate) fn tool_setup_set_wcs(
    project: &mut ProjectDocument,
    args: &Value,
) -> Result<Value, String> {
    let idx = find_setup_index(project, arg_str(args, "setup"))?;
    let setup = &mut project.setups[idx];

    if let Some(slot_raw) = arg_str(args, "wcs_slot") {
        setup.wcs_slot = parse_wcs_slot(slot_raw)?;
    }

    if let Some(mode) = arg_str(args, "origin_mode") {
        let anchor = match arg_str(args, "anchor") {
            Some(a) => parse_box_anchor(a)?,
            None => chip_cam::BoxAnchor27::TOP_CENTER,
        };
        setup.wcs.origin = match mode {
            "stock_box_point" => WcsOriginMode::StockBoxPoint { anchor },
            "model_box_point" | "model_origin" | "fixed_point" => {
                WcsOriginMode::ModelBoxPoint { anchor }
            }
            other => {
                return Err(format!(
                    "invalid origin_mode '{other}'; expected stock_box_point, model_box_point, model_origin, or fixed_point"
                ));
            }
        };
    } else if let Some(a) = arg_str(args, "anchor") {
        let anchor = parse_box_anchor(a)?;
        setup.wcs.origin = WcsOriginMode::StockBoxPoint { anchor };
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

    Ok(json!({
        "setup_id": setup.id,
        "wcs_slot": setup.wcs_slot.label(),
        "wcs": setup.wcs,
        "heights": setup.heights,
    }))
}

pub(crate) fn tool_setup_set_model_pose(
    project: &mut ProjectDocument,
    args: &Value,
) -> Result<Value, String> {
    let idx = find_setup_index(project, arg_str(args, "setup"))?;
    let mut pose = if arg_bool(args, "reset").unwrap_or(false) {
        SetupModelTransform::IDENTITY
    } else {
        project.setups[idx].model_transform
    };
    if let Some(rot) = arg_vec3(args, "rot_xyz_deg")? {
        pose.rotate_deg = rot;
    }
    if let Some(tr) = arg_vec3(args, "translate_mm")? {
        pose.translate_mm = tr;
    }
    pose.validate().map_err(|e| e.to_string())?;
    project.apply_setup_model_transform(idx, pose);
    Ok(json!({
        "setup_id": project.setups[idx].id,
        "model_transform": pose,
    }))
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

    let included = arg_bool(args, "included").unwrap_or(existing.included);
    let mut pose = if arg_bool(args, "reset").unwrap_or(false) {
        SetupModelTransform::IDENTITY
    } else {
        existing.transform
    };
    if let Some(rot) = arg_vec3(args, "rotate_deg")?.or(arg_vec3(args, "rot_xyz_deg")?) {
        pose.rotate_deg = rot;
    }
    if let Some(tr) = arg_vec3(args, "translate_mm")? {
        pose.translate_mm = tr;
    }
    pose.validate().map_err(|e| e.to_string())?;

    let body_filter: Vec<BodyId> = body_index.map(BodyId).into_iter().collect();
    if arg_bool(args, "center_xy").unwrap_or(false) {
        let aabb = pose.posed_aabb_for_doc(part_doc, &body_filter);
        pose = pose.centered_xy_for_aabb(aabb);
    }
    if arg_bool(args, "drop_z0").unwrap_or(false) {
        let aabb = pose.posed_aabb_for_doc(part_doc, &body_filter);
        pose = pose.dropped_bottom_to_z0_for_aabb(aabb);
    } else if arg_bool(args, "align_top_z0").unwrap_or(false) {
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
            let preset = match arg_str(args, "plate_preset").unwrap_or("smw_metric") {
                "smw_imperial" => FixturePlatePreset::SmwImperialHalfInch,
                "smw_micro" => FixturePlatePreset::SmwMicro10mm,
                _ => FixturePlatePreset::SmwMetric20mm,
            };
            add_fixture_plate_in_setup(project, setup_idx, preset)
                .ok_or_else(|| "failed to add fixture plate".to_string())?
        }
        "pin" => {
            let plate_idx = project.setups[setup_idx]
                .fixtures
                .iter()
                .position(|f| matches!(f.kind, FixtureKind::FixturePlate { .. }))
                .ok_or_else(|| {
                    "no modular fixture plate found in setup; add kind='plate' first".to_string()
                })?;
            let gx = arg_f64(args, "x_mm").unwrap_or(0.0) as i32;
            let gy = arg_f64(args, "y_mm").unwrap_or(0.0) as i32;
            let pin = FixturePlatePin::new(
                "",
                arg_str(args, "name").unwrap_or("Dowel Pin"),
                GridCoord { col: gx, row: gy },
                6.0,
                16.0,
                false,
            );
            add_plate_dowel_pin(project, setup_idx, plate_idx, pin, true)
                .ok_or_else(|| "failed to add dowel pin to fixture plate".to_string())?;
            plate_idx
        }
        "plate_clamp" => {
            let plate_idx = project.setups[setup_idx]
                .fixtures
                .iter()
                .position(|f| matches!(f.kind, FixtureKind::FixturePlate { .. }))
                .ok_or_else(|| {
                    "no modular fixture plate found in setup; add kind='plate' first".to_string()
                })?;
            let gx = arg_f64(args, "x_mm").unwrap_or(0.0) as i32;
            let gy = arg_f64(args, "y_mm").unwrap_or(0.0) as i32;
            let clamp = FixturePlateClamp::default_at(
                "",
                arg_str(args, "name").unwrap_or("Plate Clamp"),
                GridCoord { col: gx, row: gy },
                0.0,
                6.0,
            );
            add_plate_clamp(project, setup_idx, plate_idx, clamp, true)
                .ok_or_else(|| "failed to add clamp to fixture plate".to_string())?;
            plate_idx
        }
        "rotary" => {
            let preset = match arg_str(args, "rotary_preset").unwrap_or("carvera_air") {
                "makera_z1" => RotaryFixturePreset::MakeraZ14thAxis,
                "generic" => RotaryFixturePreset::Custom,
                _ => RotaryFixturePreset::CarveraAir4thAxis,
            };
            add_rotary_module_fixture_in_setup(project, setup_idx, preset)
                .ok_or_else(|| "failed to add rotary module fixture".to_string())?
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
    Ok(resp)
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
    args: &Value,
) -> Result<Value, String> {
    let wizard = req_str(args, "wizard")?;
    let setup_idx = find_setup_index(project, arg_str(args, "setup"))?;
    let flip_axis = match arg_str(args, "flip_axis").unwrap_or("x") {
        "y" | "Y" => FlipAxis::YAxis,
        _ => FlipAxis::XAxis,
    };
    let pin_diam = arg_f64(args, "pin_diameter_mm").unwrap_or(6.0).max(1.0);

    let composed_doc = assets.composed_setup_cad(project, setup_idx)?;
    match wizard {
        "flip_jig" => {
            let pin_count = match arg_u32(args, "pin_count").unwrap_or(2) {
                4 => FlipJigPinCount::FourSymmetric,
                _ => FlipJigPinCount::TwoOnAxis,
            };
            let cfg = FlipJigConfig {
                flip_axis,
                pin_diameter_mm: pin_diam,
                pin_count,
                ..FlipJigConfig::default()
            };
            let plan = build_two_sided_flip_jig(
                &composed_doc,
                &project.setups[setup_idx],
                &project.sketches,
                project.display_units,
                &cfg,
            )
            .map_err(|e| format!("flip_jig wizard failed: {e}"))?;
            let pin_count = plan.pin_centers_setup1_wcs.len();
            apply_flip_jig_plan(project, setup_idx, plan);
            Ok(json!({
                "wizard": "flip_jig",
                "pin_count": pin_count,
                "setup_count": project.setups.len(),
            }))
        }
        "plate_flip_wizard" => {
            let cfg = FixturePlateWorkflowConfig {
                flip_axis,
                pin_diameter_mm: pin_diam,
                ..FixturePlateWorkflowConfig::default()
            };
            let plan = build_fixture_plate_workflow(
                &composed_doc,
                &project.setups[setup_idx],
                &project.sketches,
                &project.tools,
                project.display_units,
                &cfg,
            )
            .map_err(|e| format!("plate_flip_wizard failed: {e}"))?;
            let report = apply_fixture_plate_workflow_plan(project, setup_idx, plan)
                .map_err(|e| format!("plate_flip_wizard apply failed: {e}"))?;
            Ok(json!({
                "wizard": "plate_flip_wizard",
                "report": format!("{report:?}"),
                "setup_count": project.setups.len(),
            }))
        }
        "soft_jaws" => {
            let mut cfg = SoftJawConfig::default();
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
            apply_soft_jaw_plan(project, plan);
            Ok(json!({
                "wizard": "soft_jaws",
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
