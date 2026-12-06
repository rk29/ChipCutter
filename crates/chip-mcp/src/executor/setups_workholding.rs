//! Setups, WCS, oriented stock, per-Setup model pose, 4th-axis rotary, workholding hardware/wizards,
//! and shared Avoid / Keep-Out regions.

use chip_cad::BodyId;
use chip_cam::{
    FixedBoxXyAlign, FixedBoxZAlign, FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin,
    FixturePlatePreset, GridCoord, RotaryAxisKind, RotaryDriveMode, RotaryFixturePreset,
    SetupModelTransform, SharedAvoidRegion, StockAxis, StockConfig, StockTransform,
    WcsOrientationMode, WcsOriginMode, resolve_setup_fixtures,
};
use chip_math::ParamLength;
use chip_project::{
    FixturePlateWorkflowConfig, FlipAxis, FlipJigConfig, FlipJigPinCount, ProjectDocument,
    QuickFixturePreset, SoftJawConfig, UndoHistory, add_fixture_plate_in_setup,
    add_fixture_preset_in_setup, add_plate_clamp, add_plate_dowel_pin,
    add_rotary_module_fixture_in_setup, add_setup_in_project, apply_fixture_plate_workflow_plan,
    apply_flip_jig_plan, apply_soft_jaw_plan, build_fixture_plate_workflow, build_soft_jaw_plan,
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
    let resolved_json = setup
        .resolve_with_sketches(
            &assets.primary_cad,
            &project.sketches,
            project.display_units,
        )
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

    Ok(json!({
        "index": idx,
        "id": setup.id,
        "name": setup.name,
        "wcs_slot": setup.wcs_slot.label(),
        "post_profile": setup.post_profile,
        "target_bodies": setup.target_bodies.iter().map(|b| b.0).collect::<Vec<_>>(),
        "model_transform": setup.model_transform,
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
        let resolved_solids = setup
            .resolve_with_sketches(
                &assets.primary_cad,
                &project.sketches,
                project.display_units,
            )
            .ok()
            .and_then(|r| {
                resolve_setup_fixtures(setup, &r, project.display_units, |mid| {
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
                json!({
                    "index": fi,
                    "id": f.id,
                    "name": f.name,
                    "enabled": f.enabled,
                    "collision_margin_mm": f.clearance_margin.value_mm,
                    "triangle_count": solid.map(|s| s.mesh_wcs.triangles.len()).unwrap_or(0),
                    "aabb_min_wcs": solid.map(|s| [s.aabb_wcs.min.x, s.aabb_wcs.min.y, s.aabb_wcs.min.z]),
                    "aabb_max_wcs": solid.map(|s| [s.aabb_wcs.max.x, s.aabb_wcs.max.y, s.aabb_wcs.max.z]),
                })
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

pub(crate) fn tool_workholding_add(
    project: &mut ProjectDocument,
    _assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let kind = req_str(args, "kind")?;
    let setup_idx = find_setup_index(project, arg_str(args, "setup"))?;

    let added_idx = match kind {
        "vise" => add_fixture_preset_in_setup(project, setup_idx, QuickFixturePreset::ViseJaws)
            .ok_or_else(|| "failed to add vise fixture".to_string())?,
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
            let fi =
                add_fixture_preset_in_setup(project, setup_idx, QuickFixturePreset::Spoilboard)
                    .ok_or_else(|| "failed to add spoilboard".to_string())?;
            if let FixtureKind::Spoilboard { thickness, .. } =
                &mut project.setups[setup_idx].fixtures[fi].kind
                && let Some(t) = arg_f64(args, "thickness_mm")
            {
                *thickness = ParamLength::from_mm(t.max(1.0));
            }
            if let Some(ov) = arg_f64(args, "allowed_overcut_mm") {
                project.setups[setup_idx].fixtures[fi].allowed_overcut =
                    ParamLength::from_mm(ov.max(0.0));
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
                "unsupported workholding kind '{other}'; expected vise, clamp, spoilboard, plate, pin, plate_clamp, rotary, or model"
            ));
        }
    };

    if let Some(name) = arg_str(args, "name")
        && kind != "pin"
        && kind != "plate_clamp"
    {
        project.setups[setup_idx].fixtures[added_idx].name = name.to_string();
    }
    if let Some(margin) = arg_f64(args, "margin_mm") {
        project.setups[setup_idx].fixtures[added_idx].clearance_margin =
            ParamLength::from_mm(margin.max(0.0));
    }

    let f = &project.setups[setup_idx].fixtures[added_idx];
    Ok(json!({
        "setup_id": project.setups[setup_idx].id,
        "fixture_id": f.id,
        "fixture_name": f.name,
        "fixture_count": project.setups[setup_idx].fixtures.len(),
    }))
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
                &assets.primary_cad,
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
                &assets.primary_cad,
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
            let cfg = SoftJawConfig::default();
            let plan = build_soft_jaw_plan(
                &assets.primary_cad,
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
