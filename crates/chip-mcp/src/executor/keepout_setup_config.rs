//! D1 Setup Configuration (`setup_manage`, `setup_set_stock`, `setup_set_wcs`, `setup_set_rotary`)
//! and D3 Keep-Out / Shared Avoid Region (`keepout_manage`) MCP tool handlers routed exclusively
//! through [`ProjectSession::execute`].

use chip_cad::BodyId;
use chip_cam::{
    BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, FixtureKind, PinWcsZDatum, RotaryAxisKind,
    RotaryDriveMode, StockAxis, StockConfig, StockTransform, WcsOrientationMode, WcsOriginMode,
    WorkOffsetSlot,
};
use chip_math::ParamLength;
use chip_project::{CommandOutcome, ProjectCommand, ProjectSession};
use serde_json::{Value, json};

use super::{
    LoadedCadAssets, arg_bool, arg_str, arg_usize, arg_vec3, build_sketch_selections,
    find_avoid_index, find_op_indices, find_setup_index, req_str,
    workholding_helpers::parse_pin_z_datum,
};

fn opt_f64_arg(args: &Value, key: &str) -> Result<Option<f64>, String> {
    let Some(val) = args.get(key) else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    let num = val
        .as_f64()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("'{key}' must be a finite number"))?;
    Ok(Some(num))
}

fn opt_string_array_arg(args: &Value, key: &str) -> Result<Option<Vec<String>>, String> {
    let Some(val) = args.get(key) else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    let arr = val
        .as_array()
        .ok_or_else(|| format!("'{key}' must be an array of strings"))?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let s = item
            .as_str()
            .ok_or_else(|| format!("'{key}' elements must be strings"))?;
        out.push(s.to_string());
    }
    Ok(Some(out))
}

fn parse_stock_axis(raw: &str) -> Result<StockAxis, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "x" => Ok(StockAxis::X),
        "y" => Ok(StockAxis::Y),
        "z" => Ok(StockAxis::Z),
        other => Err(format!("invalid stock axis '{other}'; expected x, y, or z")),
    }
}

fn has_non_null_key(args: &Value, keys: &[&str]) -> bool {
    keys.iter()
        .any(|k| args.get(*k).is_some_and(|v| !v.is_null()))
}

pub(crate) fn tool_setup_manage(
    session: &mut ProjectSession,
    args: &Value,
) -> Result<Value, String> {
    use CommandOutcome as Out;
    use ProjectCommand as Cmd;

    let action = req_str(args, "action")?;
    let name = args.get("name").and_then(Value::as_str).map(str::to_string);
    let cmd = if action == "add" {
        let work_offset = arg_str(args, "wcs_slot")
            .map(WorkOffsetSlot::parse)
            .transpose()?;
        let post_id = arg_str(args, "post")
            .or_else(|| arg_str(args, "post_profile"))
            .map(str::to_string);
        let post_file = arg_str(args, "post_profile_file").map(str::to_string);
        Cmd::AddSetup {
            name,
            work_offset,
            explicit_id: None,
            post_profile: post_id,
            post_profile_file: post_file,
        }
    } else {
        let setup_idx = find_setup_index(session.doc(), arg_str(args, "setup"))?;
        match action {
            "duplicate" => Cmd::DuplicateSetup { setup_idx, name },
            "remove" => Cmd::RemoveSetup { setup_idx },
            "reorder" => {
                let to =
                    arg_usize(args, "to_index").ok_or("reorder requires integer 'to_index'")?;
                let n = session.doc().setups.len();
                if to >= n {
                    return Err(format!(
                        "to_index {to} out of range (project has {n} setup(s))"
                    ));
                }
                let to_slot = if to > setup_idx { to + 1 } else { to };
                Cmd::ReorderSetup {
                    from_idx: setup_idx,
                    to_slot,
                }
            }
            "rename" => Cmd::RenameSetup {
                setup_idx,
                name: name.ok_or("missing required string argument 'name'")?,
            },
            "set_post" => {
                let post_id_opt = args
                    .get("post")
                    .or_else(|| args.get("post_profile"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let post_file_opt = args
                    .get("post_profile_file")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let (post_profile, post_profile_file) = match (post_id_opt, post_file_opt) {
                    (Some(id), Some(file)) => {
                        return Err(chip_project::ProfileRefError::AmbiguousPostReference {
                            context: "setup_manage(set_post)".to_string(),
                            preset_id: id,
                            file_path: file,
                        }
                        .to_string());
                    }
                    (Some(id), None) => (id, None),
                    (None, Some(file)) => (String::new(), Some(file)),
                    (None, None) => {
                        return Err(
                            "missing required string argument 'post' (or 'post_profile_file')"
                                .to_string(),
                        );
                    }
                };
                Cmd::SetSetupPostProfile {
                    setup_idx,
                    post_profile,
                    post_profile_file,
                }
            }
            "set_target_bodies" => {
                let arr = args
                    .get("target_bodies")
                    .and_then(Value::as_array)
                    .ok_or("set_target_bodies requires integer array 'target_bodies'")?;
                let mut target_bodies = Vec::with_capacity(arr.len());
                for v in arr {
                    let n = v
                        .as_u64()
                        .and_then(|n| u32::try_from(n).ok())
                        .ok_or("target_bodies elements must be non-negative 32-bit integers")?;
                    target_bodies.push(BodyId(n));
                }
                Cmd::SetSetupTargetBodies {
                    setup_idx,
                    target_bodies,
                }
            }
            "set_carryover" => {
                let carryover_from_setup_id =
                    arg_str(args, "carryover_from_setup_id").map(ToOwned::to_owned);
                Cmd::SetSetupCarryover {
                    setup_idx,
                    carryover_from_setup_id,
                }
            }
            other => return Err(format!("unsupported setup_manage action '{other}'")),
        }
    };
    match session.execute(cmd).map_err(|e| e.to_string())? {
        Out::SetupAdded {
            setup_idx: i,
            setup_id: id,
            wcs_slot: w,
        }
        | Out::SetupDuplicated {
            setup_idx: i,
            setup_id: id,
            wcs_slot: w,
            ..
        } => Ok(json!({
            "index": i, "id": id, "name": session.doc().setups[i].name, "wcs_slot": w.label(),
        })),
        Out::SetupRemoved {
            removed_id: id,
            remaining_setups: n,
            ..
        } => Ok(json!({ "removed_setup_id": id, "remaining_setups": n })),
        Out::SetupReordered {
            from_idx, to_idx, ..
        } => Ok(json!({ "from_index": from_idx, "to_index": to_idx })),
        Out::SetupRenamed {
            setup_id, new_name, ..
        } => Ok(json!({ "setup_id": setup_id, "name": new_name })),
        Out::SetupPostProfileUpdated {
            setup_id,
            new_post_profile,
            changed,
            ..
        } => Ok(json!({
            "setup_id": setup_id,
            "post_profile": new_post_profile,
            "changed": changed,
        })),
        Out::SetupTargetBodiesUpdated {
            setup_id,
            target_bodies,
            changed,
            invalidated_setup_ids,
            invalidated_op_ids,
            ..
        } => Ok(json!({
            "setup_id": setup_id,
            "target_bodies": target_bodies.into_iter().map(|b| b.0).collect::<Vec<_>>(),
            "changed": changed,
            "invalidated_setup_ids": invalidated_setup_ids,
            "invalidated_op_ids": invalidated_op_ids,
        })),
        Out::SetupCarryoverUpdated {
            setup_id,
            carryover_from_setup_id,
            changed,
            invalidated_setup_ids,
            invalidated_op_ids,
            ..
        } => Ok(json!({
            "setup_id": setup_id,
            "carryover_from_setup_id": carryover_from_setup_id,
            "changed": changed,
            "invalidated_setup_ids": invalidated_setup_ids,
            "invalidated_op_ids": invalidated_op_ids,
        })),
        _ => unreachable!("setup command always yields a setup outcome"),
    }
}

pub(crate) fn tool_setup_set_stock(
    session: &mut ProjectSession,
    args: &Value,
) -> Result<Value, String> {
    let idx = find_setup_index(session.doc(), arg_str(args, "setup"))?;
    let current_stock = session.doc().setups[idx].stock.clone();
    let current_transform = session.doc().setups[idx].stock_transform;

    let stock_field_keys = [
        "side_x",
        "side_y",
        "top_z",
        "bottom_z",
        "sheet_thickness_z",
        "round_increment_mm",
        "width_x",
        "depth_y",
        "height_z",
        "diameter_mm",
        "length_mm",
        "axial_top_offset_mm",
        "radial_offset_mm",
        "radial_offset",
        "top_offset_mm",
        "top_offset",
        "bottom_offset_mm",
        "bottom_offset",
        "axis",
    ];
    let has_stock_fields =
        has_non_null_key(args, &stock_field_keys) || args.get("round_increment_mm").is_some();

    let stock_opt = if let Some(mode_raw) = arg_str(args, "mode") {
        let normalized_mode = mode_raw.trim().to_ascii_lowercase().replace('-', "_");
        Some(build_stock_for_mode(
            &normalized_mode,
            &current_stock,
            args,
        )?)
    } else if has_stock_fields {
        let inferred_mode = match current_stock {
            StockConfig::RelativeBox { .. } => "relative_box",
            StockConfig::FixedBox { .. } => "fixed_box",
            StockConfig::RelativeCylinder { .. } => "relative_cylinder",
            StockConfig::FixedCylinder { .. } => "fixed_cylinder",
        };
        Some(build_stock_for_mode(inferred_mode, &current_stock, args)?)
    } else {
        None
    };

    let rot_opt = arg_vec3(args, "stock_rot_xyz_deg")?;
    let tr_opt = arg_vec3(args, "stock_translate_mm")?;
    let transform_opt = if rot_opt.is_some() || tr_opt.is_some() {
        let rot = rot_opt.unwrap_or(current_transform.rotate_deg);
        let tr = tr_opt.unwrap_or(current_transform.translate_mm);
        Some(StockTransform::with_euler_deg(rot, tr))
    } else {
        None
    };

    let out = session
        .execute(ProjectCommand::ConfigureSetupStock {
            setup_idx: idx,
            stock: stock_opt,
            stock_transform: transform_opt,
        })
        .map_err(|e| e.to_string())?;
    let CommandOutcome::SetupStockConfigured {
        setup_id,
        changed,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = out
    else {
        unreachable!("ConfigureSetupStock always yields SetupStockConfigured");
    };
    let setup = &session.doc().setups[idx];
    Ok(json!({
        "setup_id": setup_id,
        "stock": setup.stock,
        "stock_transform": setup.stock_transform,
        "changed": changed,
        "invalidated_setup_ids": invalidated_setup_ids,
        "invalidated_op_ids": invalidated_op_ids,
    }))
}

fn build_stock_for_mode(
    normalized_mode: &str,
    current_stock: &StockConfig,
    args: &Value,
) -> Result<StockConfig, String> {
    match normalized_mode {
        "relative_box" => {
            let mut base = match current_stock {
                StockConfig::RelativeBox { .. } => current_stock.clone(),
                _ => StockConfig::default(),
            };
            let was_relative = matches!(current_stock, StockConfig::RelativeBox { .. });
            if let StockConfig::RelativeBox {
                ref mut side_pos_x,
                ref mut side_neg_x,
                ref mut side_pos_y,
                ref mut side_neg_y,
                ref mut symmetric_xy,
                ref mut top_offset_z,
                ref mut bottom_offset_z,
                ref mut sheet_thickness_z,
                ref mut round_increment_mm,
            } = base
            {
                let sx_arg = opt_f64_arg(args, "side_x")?;
                let sy_arg = opt_f64_arg(args, "side_y")?;
                if let Some(sx) = sx_arg {
                    *side_pos_x = ParamLength::from_mm(sx);
                    *side_neg_x = ParamLength::from_mm(sx);
                    if sy_arg.is_none() && !was_relative {
                        *side_pos_y = ParamLength::from_mm(sx);
                        *side_neg_y = ParamLength::from_mm(sx);
                    }
                }
                if let Some(sy) = sy_arg {
                    *side_pos_y = ParamLength::from_mm(sy);
                    *side_neg_y = ParamLength::from_mm(sy);
                }
                if let Some(tz) = opt_f64_arg(args, "top_z")? {
                    *top_offset_z = ParamLength::from_mm(tz);
                }
                if let Some(bz) = opt_f64_arg(args, "bottom_z")? {
                    *bottom_offset_z = ParamLength::from_mm(bz);
                }
                if let Some(st) = opt_f64_arg(args, "sheet_thickness_z")? {
                    *sheet_thickness_z = ParamLength::from_mm(st);
                }
                if let Some(raw_inc) = args.get("round_increment_mm") {
                    if raw_inc.is_null() {
                        *round_increment_mm = None;
                    } else {
                        let inc = raw_inc
                            .as_f64()
                            .filter(|v| v.is_finite())
                            .ok_or("'round_increment_mm' must be a finite number")?;
                        if inc == 0.0 {
                            *round_increment_mm = None;
                        } else {
                            *round_increment_mm = Some(inc);
                        }
                    }
                }
                *symmetric_xy = (side_pos_x.value_mm - side_neg_x.value_mm).abs() < 1e-9
                    && (side_pos_y.value_mm - side_neg_y.value_mm).abs() < 1e-9
                    && (side_pos_x.value_mm - side_pos_y.value_mm).abs() < 1e-9;
            }
            Ok(base)
        }
        "fixed_box" => {
            let existing = match current_stock {
                StockConfig::FixedBox {
                    width_x,
                    depth_y,
                    height_z,
                    xy_align,
                    z_align,
                } => Some((
                    width_x.clone(),
                    depth_y.clone(),
                    height_z.clone(),
                    xy_align.clone(),
                    z_align.clone(),
                )),
                _ => None,
            };
            let width_x = match opt_f64_arg(args, "width_x")? {
                Some(v) => ParamLength::from_mm(v),
                None => existing
                    .as_ref()
                    .map(|e| e.0.clone())
                    .ok_or("fixed_box requires positive 'width_x'")?,
            };
            let depth_y = match opt_f64_arg(args, "depth_y")? {
                Some(v) => ParamLength::from_mm(v),
                None => existing
                    .as_ref()
                    .map(|e| e.1.clone())
                    .ok_or("fixed_box requires positive 'depth_y'")?,
            };
            let height_z = match opt_f64_arg(args, "height_z")? {
                Some(v) => ParamLength::from_mm(v),
                None => existing
                    .as_ref()
                    .map(|e| e.2.clone())
                    .ok_or("fixed_box requires positive 'height_z'")?,
            };
            let (xy_align, z_align) = existing
                .map(|(_, _, _, xy, z)| (xy, z))
                .unwrap_or((FixedBoxXyAlign::CenterXy, FixedBoxZAlign::CenterZ));
            Ok(StockConfig::FixedBox {
                width_x,
                depth_y,
                height_z,
                xy_align,
                z_align,
            })
        }
        "relative_cylinder" => {
            let (mut axis, mut radial_offset, mut top_offset, mut bottom_offset) =
                match current_stock {
                    StockConfig::RelativeCylinder {
                        axis,
                        radial_offset,
                        top_offset,
                        bottom_offset,
                    } => (
                        *axis,
                        radial_offset.clone(),
                        top_offset.clone(),
                        bottom_offset.clone(),
                    ),
                    StockConfig::FixedCylinder { axis, .. } => (
                        *axis,
                        ParamLength::from_mm(2.0),
                        ParamLength::from_mm(1.0),
                        ParamLength::from_mm(0.0),
                    ),
                    _ => (
                        StockAxis::X,
                        ParamLength::from_mm(2.0),
                        ParamLength::from_mm(1.0),
                        ParamLength::from_mm(0.0),
                    ),
                };
            if let Some(ax_raw) = arg_str(args, "axis") {
                axis = parse_stock_axis(ax_raw)?;
            }
            if let Some(r) =
                opt_f64_arg(args, "radial_offset_mm")?.or(opt_f64_arg(args, "radial_offset")?)
            {
                radial_offset = ParamLength::from_mm(r);
            }
            if let Some(t) = opt_f64_arg(args, "top_offset_mm")?
                .or(opt_f64_arg(args, "top_offset")?)
                .or(opt_f64_arg(args, "top_z")?)
            {
                top_offset = ParamLength::from_mm(t);
            }
            if let Some(b) = opt_f64_arg(args, "bottom_offset_mm")?
                .or(opt_f64_arg(args, "bottom_offset")?)
                .or(opt_f64_arg(args, "bottom_z")?)
            {
                bottom_offset = ParamLength::from_mm(b);
            }
            Ok(StockConfig::RelativeCylinder {
                axis,
                radial_offset,
                top_offset,
                bottom_offset,
            })
        }
        "cylinder" | "fixed_cylinder" => {
            let existing = match current_stock {
                StockConfig::FixedCylinder {
                    axis,
                    diameter,
                    length,
                    axial_top_offset,
                } => Some((
                    *axis,
                    diameter.clone(),
                    length.clone(),
                    axial_top_offset.clone(),
                )),
                _ => None,
            };
            let axis = match arg_str(args, "axis") {
                Some(ax_raw) => parse_stock_axis(ax_raw)?,
                None => existing.as_ref().map(|e| e.0).unwrap_or(StockAxis::X),
            };
            let diameter = match opt_f64_arg(args, "diameter_mm")? {
                Some(v) => ParamLength::from_mm(v),
                None => existing
                    .as_ref()
                    .map(|e| e.1.clone())
                    .ok_or("cylinder requires positive 'diameter_mm'")?,
            };
            let length = match opt_f64_arg(args, "length_mm")? {
                Some(v) => ParamLength::from_mm(v),
                None => existing
                    .as_ref()
                    .map(|e| e.2.clone())
                    .ok_or("cylinder requires positive 'length_mm'")?,
            };
            let axial_top_offset = match opt_f64_arg(args, "axial_top_offset_mm")? {
                Some(v) => ParamLength::from_mm(v),
                None => existing
                    .map(|e| e.3)
                    .unwrap_or_else(|| ParamLength::from_mm(0.0)),
            };
            Ok(StockConfig::FixedCylinder {
                axis,
                diameter,
                length,
                axial_top_offset,
            })
        }
        other => Err(format!(
            "invalid stock mode '{other}'; expected relative_box, fixed_box, relative_cylinder, or fixed_cylinder"
        )),
    }
}

pub(crate) fn tool_setup_set_wcs(
    session: &mut ProjectSession,
    assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let idx = find_setup_index(session.doc(), arg_str(args, "setup"))?;
    let setup = &session.doc().setups[idx];

    let wcs_slot = arg_str(args, "wcs_slot")
        .map(WorkOffsetSlot::parse)
        .transpose()?;

    let mut wcs_draft = setup.wcs.clone();
    let mut wcs_touched = false;

    if let Some(mode) = arg_str(args, "origin_mode") {
        match mode.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "stock_box_point" => {
                let anchor = match arg_str(args, "anchor") {
                    Some(a) => BoxAnchor27::parse(a)?,
                    None => BoxAnchor27::TOP_CENTER,
                };
                wcs_draft.origin = WcsOriginMode::StockBoxPoint { anchor };
                wcs_touched = true;
            }
            "model_box_point" | "model_origin" | "fixed_point" => {
                let anchor = match arg_str(args, "anchor") {
                    Some(a) => BoxAnchor27::parse(a)?,
                    None => BoxAnchor27::TOP_CENTER,
                };
                wcs_draft.origin = WcsOriginMode::ModelBoxPoint { anchor };
                wcs_touched = true;
            }
            "fixture_pin" => {
                let fixture_id_raw = arg_str(args, "fixture_id")
                    .or_else(|| arg_str(args, "fixture"))
                    .ok_or_else(|| "origin_mode='fixture_pin' requires 'fixture_id'".to_string())?;
                let pin_id_raw = arg_str(args, "pin_id")
                    .or_else(|| arg_str(args, "pin"))
                    .ok_or_else(|| "origin_mode='fixture_pin' requires 'pin_id'".to_string())?;
                let z_datum = match arg_str(args, "z_datum") {
                    Some(z) => parse_pin_z_datum(z)?,
                    None => PinWcsZDatum::StockTop,
                };
                // Canonicalize case-insensitively when present; leave validation to ConfigureSetupWcs.
                let (fixture_id, pin_id) = setup
                    .fixtures
                    .iter()
                    .find_map(|f| {
                        if !f.id.eq_ignore_ascii_case(fixture_id_raw) {
                            return None;
                        }
                        if let FixtureKind::FixturePlate { pins, .. } = &f.kind {
                            pins.iter()
                                .find(|p| p.id.eq_ignore_ascii_case(pin_id_raw))
                                .map(|p| (f.id.clone(), p.id.clone()))
                        } else {
                            None
                        }
                    })
                    .unwrap_or_else(|| (fixture_id_raw.to_string(), pin_id_raw.to_string()));
                wcs_draft.origin = WcsOriginMode::FixtureDatumPin {
                    fixture_id,
                    pin_id,
                    z_datum,
                };
                wcs_touched = true;
            }
            other => {
                return Err(format!(
                    "invalid origin_mode '{other}'; expected stock_box_point, model_box_point, model_origin, fixed_point, or fixture_pin"
                ));
            }
        }
    } else if let Some(a) = arg_str(args, "anchor") {
        let anchor = BoxAnchor27::parse(a)?;
        wcs_draft.origin = WcsOriginMode::StockBoxPoint { anchor };
        wcs_touched = true;
    }

    if let Some(off) = arg_vec3(args, "offset_mm")? {
        wcs_draft.additional_offset_wcs = [
            ParamLength::from_mm(off[0]),
            ParamLength::from_mm(off[1]),
            ParamLength::from_mm(off[2]),
        ];
        wcs_touched = true;
    }

    if let Some(flip_z) = arg_bool(args, "flip_z") {
        match &mut wcs_draft.orientation {
            WcsOrientationMode::ModelOrientation { flip_z: fz, .. }
            | WcsOrientationMode::SelectZAndX { flip_z: fz, .. }
            | WcsOrientationMode::SelectXYPlane { flip_z: fz, .. } => *fz = flip_z,
        }
        wcs_touched = true;
    }

    if let Some(clock) = opt_f64_arg(args, "clock_deg")? {
        match &mut wcs_draft.orientation {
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
        wcs_touched = true;
    }

    let mut heights_draft = setup.heights.clone();
    let mut heights_touched = false;
    if let Some(clr) = opt_f64_arg(args, "clearance_z_mm")? {
        heights_draft.clearance.offset = ParamLength::from_mm(clr);
        heights_touched = true;
    }
    if let Some(ret) = opt_f64_arg(args, "retract_z_mm")? {
        heights_draft.retract.offset = ParamLength::from_mm(ret);
        heights_touched = true;
    }

    let emit_probe_datum_macro = arg_bool(args, "emit_probe_datum_macro");

    let out = session
        .execute(ProjectCommand::ConfigureSetupWcs {
            setup_idx: idx,
            wcs_slot,
            wcs: wcs_touched.then(|| Box::new(wcs_draft)),
            heights: heights_touched.then_some(heights_draft),
            emit_probe_datum_macro,
        })
        .map_err(|e| e.to_string())?;
    let CommandOutcome::SetupWcsConfigured {
        setup_id,
        changed,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = out
    else {
        unreachable!("ConfigureSetupWcs always yields SetupWcsConfigured");
    };

    let project = session.doc();
    let composed_doc = assets
        .composed_setup_cad(project, idx)
        .unwrap_or_else(|_| assets.primary_cad().clone());
    let probed_pin_datum = project.setups[idx]
        .resolve_with_sketches(&composed_doc, &project.sketches, project.display_units)
        .ok()
        .and_then(|r| r.probed_pin_datum);
    let setup = &project.setups[idx];

    Ok(json!({
        "setup_id": setup_id,
        "wcs_slot": setup.wcs_slot.label(),
        "wcs": setup.wcs,
        "emit_probe_datum_macro": setup.emit_probe_datum_macro,
        "probed_pin_datum": probed_pin_datum,
        "heights": setup.heights,
        "changed": changed,
        "invalidated_setup_ids": invalidated_setup_ids,
        "invalidated_op_ids": invalidated_op_ids,
    }))
}

pub(crate) fn tool_setup_set_rotary(
    session: &mut ProjectSession,
    args: &Value,
) -> Result<Value, String> {
    let idx = find_setup_index(session.doc(), arg_str(args, "setup"))?;
    let mut rotary = session.doc().setups[idx].rotary.clone();

    let enabled_opt = arg_bool(args, "enabled");
    if let Some(mode_raw) = arg_str(args, "mode") {
        let parsed_mode = match mode_raw
            .trim()
            .to_ascii_lowercase()
            .replace('-', "_")
            .as_str()
        {
            "disabled" | "3_axis" | "off" | "none" => RotaryDriveMode::Disabled3Axis,
            "2_linear" | "two_linear" | "2linear" => RotaryDriveMode::TwoLinearPlusRotary,
            "indexed" | "3+1" | "indexed_3plus1" => RotaryDriveMode::Indexed3Plus1,
            "simultaneous" | "sim" | "4_axis" | "simultaneous_4axis" => {
                RotaryDriveMode::Simultaneous4Axis
            }
            other => {
                return Err(format!(
                    "invalid rotary mode '{other}'; expected disabled, 2_linear, indexed, or simultaneous"
                ));
            }
        };
        if let Some(enabled) = enabled_opt
            && enabled != parsed_mode.is_enabled()
        {
            return Err(format!(
                "conflicting rotary arguments: enabled={enabled} disagrees with mode='{mode_raw}'"
            ));
        }
        rotary.mode = parsed_mode;
    } else if let Some(enabled) = enabled_opt {
        rotary.mode = if enabled {
            RotaryDriveMode::Indexed3Plus1
        } else {
            RotaryDriveMode::Disabled3Axis
        };
    }

    if let Some(ax) = arg_str(args, "axis") {
        rotary.axis = match ax.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "a" | "x" | "x_axis" => RotaryAxisKind::XAxis,
            "b" | "y" | "y_axis" => RotaryAxisKind::YAxis,
            "c" | "z" | "z_axis" => RotaryAxisKind::ZAxis,
            other => {
                return Err(format!(
                    "invalid rotary axis '{other}'; expected a/x, b/y, or c/z"
                ));
            }
        };
    }
    if let Some(d) = opt_f64_arg(args, "chuck_diameter_mm")? {
        rotary.chuck_diameter = ParamLength::from_mm(d);
    }
    if let Some(l) = opt_f64_arg(args, "chuck_length_mm")? {
        rotary.chuck_length = ParamLength::from_mm(l);
    }
    if let Some(cr) = opt_f64_arg(args, "clearance_radius_mm")? {
        rotary.clearance_radial_offset = ParamLength::from_mm(cr);
    }

    let out = session
        .execute(ProjectCommand::ConfigureSetupRotary {
            setup_idx: idx,
            rotary,
        })
        .map_err(|e| e.to_string())?;
    let CommandOutcome::SetupRotaryConfigured {
        setup_id,
        changed,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = out
    else {
        unreachable!("ConfigureSetupRotary always yields SetupRotaryConfigured");
    };
    Ok(json!({
        "setup_id": setup_id,
        "rotary": session.doc().setups[idx].rotary,
        "changed": changed,
        "invalidated_setup_ids": invalidated_setup_ids,
        "invalidated_op_ids": invalidated_op_ids,
    }))
}

pub(crate) fn tool_keepout_manage(
    session: &mut ProjectSession,
    args: &Value,
) -> Result<Value, String> {
    let action = req_str(args, "action")?;
    match action {
        "list" => {
            let list: Vec<Value> = session
                .doc()
                .avoid_regions
                .iter()
                .map(|r| {
                    json!({
                        "id": r.id,
                        "name": r.name,
                        "clearance_mm": r.radial_clearance.as_ref().map(|c| c.value_mm),
                        "axial_clearance_mm": r.axial_clearance.as_ref().map(|c| c.value_mm),
                        "fixture_ids": r.fixture_ids,
                        "suppressed": r.suppressed,
                        "selection_count": r.selections.len(),
                    })
                })
                .collect();
            Ok(json!({ "keepouts": list }))
        }
        "add" => {
            let id = args
                .get("id")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let name = args
                .get("name")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let radial_clearance = match opt_f64_arg(args, "clearance_mm")?
                .or(opt_f64_arg(args, "radial_clearance_mm")?)
            {
                Some(v) => Some(ParamLength::from_mm(v)),
                None => Some(ParamLength::from_mm(2.0)),
            };
            let axial_clearance =
                opt_f64_arg(args, "axial_clearance_mm")?.map(ParamLength::from_mm);
            let fixture_ids = opt_string_array_arg(args, "fixture_ids")?.unwrap_or_default();
            let suppressed = arg_bool(args, "suppressed").unwrap_or(false);
            let sketch_sels = opt_string_array_arg(args, "sketch_entities")?.unwrap_or_default();
            let selections = build_sketch_selections(session.doc(), &sketch_sels)?;
            let link_to_op = match arg_str(args, "op") {
                Some(op_sel) => Some(find_op_indices(
                    session.doc(),
                    op_sel,
                    arg_str(args, "setup"),
                )?),
                None => None,
            };

            let out = session
                .execute(ProjectCommand::AddSharedKeepOut {
                    id,
                    name,
                    selections,
                    fixture_ids,
                    radial_clearance,
                    axial_clearance,
                    suppressed,
                    insert_at: None,
                    link_to_op,
                })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::SharedKeepOutAdded {
                region_idx,
                region_id,
                name,
                linked_op_id,
                invalidated_op_ids,
            } = out
            else {
                unreachable!("AddSharedKeepOut always yields SharedKeepOutAdded");
            };
            Ok(json!({
                "id": region_id,
                "name": name,
                "region_idx": region_idx,
                "linked_op_id": linked_op_id,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "edit" => {
            let idx = find_avoid_index(session.doc(), req_str(args, "id")?)?;
            let region_id = session.doc().avoid_regions[idx].id.clone();
            let name = args
                .get("name")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let radial_clearance = match args
                .get("clearance_mm")
                .or_else(|| args.get("radial_clearance_mm"))
            {
                None => None,
                Some(Value::Null) => Some(None),
                Some(val) => {
                    let v = val
                        .as_f64()
                        .filter(|n| n.is_finite())
                        .ok_or("'clearance_mm' must be a finite number")?;
                    Some(Some(ParamLength::from_mm(v)))
                }
            };
            let axial_clearance = match args.get("axial_clearance_mm") {
                None => None,
                Some(Value::Null) => Some(None),
                Some(val) => {
                    let v = val
                        .as_f64()
                        .filter(|n| n.is_finite())
                        .ok_or("'axial_clearance_mm' must be a finite number")?;
                    Some(Some(ParamLength::from_mm(v)))
                }
            };
            let fixture_ids = opt_string_array_arg(args, "fixture_ids")?;
            let suppressed = arg_bool(args, "suppressed");
            let selections = match opt_string_array_arg(args, "sketch_entities")? {
                Some(sels) => Some(build_sketch_selections(session.doc(), &sels)?),
                None => None,
            };

            let out = session
                .execute(ProjectCommand::UpdateSharedKeepOut {
                    region_id,
                    name,
                    selections,
                    fixture_ids,
                    radial_clearance,
                    axial_clearance,
                    suppressed,
                })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::SharedKeepOutUpdated {
                region_id,
                changed,
                invalidated_op_ids,
            } = out
            else {
                unreachable!("UpdateSharedKeepOut always yields SharedKeepOutUpdated");
            };
            Ok(json!({
                "updated_keepout_id": region_id,
                "changed": changed,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "remove" => {
            let idx = find_avoid_index(session.doc(), req_str(args, "id")?)?;
            let region_id = session.doc().avoid_regions[idx].id.clone();
            let out = session
                .execute(ProjectCommand::RemoveSharedKeepOut { region_id })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::SharedKeepOutRemoved {
                removed_id,
                remaining_regions,
                invalidated_op_ids,
                ..
            } = out
            else {
                unreachable!("RemoveSharedKeepOut always yields SharedKeepOutRemoved");
            };
            Ok(json!({
                "removed_keepout_id": removed_id,
                "remaining_regions": remaining_regions,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "link" | "unlink" => {
            let idx = find_avoid_index(session.doc(), req_str(args, "id")?)?;
            let rid = session.doc().avoid_regions[idx].id.clone();
            let (si, oi) =
                find_op_indices(session.doc(), req_str(args, "op")?, arg_str(args, "setup"))?;
            let want_linked = action == "link";
            let out = session
                .execute(ProjectCommand::SetOperationKeepOutLink {
                    setup_idx: si,
                    op_idx: oi,
                    region_id: rid,
                    linked: want_linked,
                })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::OperationKeepOutLinkUpdated {
                op_id,
                region_id,
                linked,
                changed,
                invalidated_op_ids,
                ..
            } = out
            else {
                unreachable!("SetOperationKeepOutLink always yields OperationKeepOutLinkUpdated");
            };
            Ok(json!({
                "keepout_id": region_id,
                "op_id": op_id,
                "linked": linked,
                "changed": changed,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "apply_to_setup" => {
            let si = find_setup_index(session.doc(), arg_str(args, "setup"))?;
            let region_id = match arg_str(args, "id") {
                Some(raw) => {
                    let idx = find_avoid_index(session.doc(), raw)?;
                    Some(session.doc().avoid_regions[idx].id.clone())
                }
                None => None,
            };
            let linked = arg_bool(args, "linked").unwrap_or(true);
            let avoid_all_fixtures = arg_bool(args, "avoid_all_fixtures");
            let out = session
                .execute(ProjectCommand::SetSetupKeepOutForAllOps {
                    setup_idx: si,
                    region_id,
                    linked,
                    avoid_all_fixtures,
                })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::SetupKeepOutAppliedToAllOps {
                setup_id,
                region_id,
                changed_op_count,
                invalidated_op_ids,
                ..
            } = out
            else {
                unreachable!("SetSetupKeepOutForAllOps always yields SetupKeepOutAppliedToAllOps");
            };
            Ok(json!({
                "keepout_id": region_id,
                "setup_id": setup_id,
                "changed": changed_op_count > 0,
                "changed_op_count": changed_op_count,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "promote_local" => {
            let (si, oi) =
                find_op_indices(session.doc(), req_str(args, "op")?, arg_str(args, "setup"))?;
            let name = args
                .get("name")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let out = session
                .execute(ProjectCommand::PromoteLocalKeepOutToShared {
                    setup_idx: si,
                    op_idx: oi,
                    name,
                })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::LocalKeepOutPromotedToShared {
                op_id,
                region_id,
                name,
                invalidated_op_ids,
                ..
            } = out
            else {
                unreachable!(
                    "PromoteLocalKeepOutToShared always yields LocalKeepOutPromotedToShared"
                );
            };
            Ok(json!({
                "id": region_id,
                "name": name,
                "op_id": op_id,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "detach_to_local" => {
            let idx = find_avoid_index(session.doc(), req_str(args, "id")?)?;
            let rid = session.doc().avoid_regions[idx].id.clone();
            let (si, oi) =
                find_op_indices(session.doc(), req_str(args, "op")?, arg_str(args, "setup"))?;
            let out = session
                .execute(ProjectCommand::DetachSharedKeepOutToLocal {
                    setup_idx: si,
                    op_idx: oi,
                    region_id: rid,
                })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::SharedKeepOutDetachedToLocal {
                op_id,
                region_id,
                invalidated_op_ids,
                ..
            } = out
            else {
                unreachable!(
                    "DetachSharedKeepOutToLocal always yields SharedKeepOutDetachedToLocal"
                );
            };
            Ok(json!({
                "keepout_id": region_id,
                "op_id": op_id,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "reorder" => {
            let from_idx = find_avoid_index(session.doc(), req_str(args, "id")?)?;
            let to = arg_usize(args, "to_index").ok_or("reorder requires integer 'to_index'")?;
            let n = session.doc().avoid_regions.len();
            if to >= n {
                return Err(format!(
                    "to_index {to} out of range (project has {n} keep-out region(s))"
                ));
            }
            let to_slot = if to > from_idx { to + 1 } else { to };
            let out = session
                .execute(ProjectCommand::ReorderSharedKeepOut { from_idx, to_slot })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::SharedKeepOutReordered {
                from_idx,
                to_idx,
                changed,
            } = out
            else {
                unreachable!("ReorderSharedKeepOut always yields SharedKeepOutReordered");
            };
            Ok(json!({
                "from_index": from_idx,
                "to_index": to_idx,
                "changed": changed,
            }))
        }
        other => Err(format!("unsupported keepout_manage action '{other}'")),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::executor::{McpSessionState, op_config_advisor::tool_op_add};
    use chip_cam::{OperationStatus, RotaryAxisKind, StockAxis, StockConfig};

    fn mark_all_ops_clean(state: &mut McpSessionState) {
        let setup_counts: Vec<usize> = state
            .project()
            .setups
            .iter()
            .map(|s| s.operations.len())
            .collect();
        for (si, op_count) in setup_counts.into_iter().enumerate() {
            for oi in 0..op_count {
                state
                    .session
                    .set_operation_runtime_status(si, oi, OperationStatus::Clean);
            }
        }
    }

    fn setup_two_carryover_setups() -> (McpSessionState, String, String) {
        let mut state = McpSessionState::new(None);
        let s0 = state.project().setups[0].id.clone();
        let added = tool_setup_manage(
            &mut state.session,
            &json!({ "action": "add", "name": "Op 2 Carryover" }),
        )
        .unwrap();
        let s1 = added["id"].as_str().unwrap().to_string();
        tool_op_add(
            &mut state.session,
            &state.context,
            &json!({ "setup": s0, "strategy": "facing", "id": "op_s0" }),
        )
        .unwrap();
        tool_op_add(
            &mut state.session,
            &state.context,
            &json!({ "setup": s1, "strategy": "facing", "id": "op_s1" }),
        )
        .unwrap();
        tool_setup_manage(
            &mut state.session,
            &json!({
                "action": "set_carryover",
                "setup": s1,
                "carryover_from_setup_id": s0,
            }),
        )
        .unwrap();
        (state, s0, s1)
    }

    #[test]
    fn mcp_setup_set_stock_preserves_relative_box_supports_relative_cylinder_and_dirties_carryover()
    {
        let (mut state, s0, s1) = setup_two_carryover_setups();

        // Set explicit asymmetric-friendly RelativeBox fields
        tool_setup_set_stock(
            &mut state.session,
            &json!({
                "setup": s0,
                "mode": "relative_box",
                "side_x": 5.0,
                "side_y": 8.0,
                "top_z": 3.0,
                "bottom_z": 2.0,
                "sheet_thickness_z": 18.0,
                "round_increment_mm": 5.0,
            }),
        )
        .unwrap();

        mark_all_ops_clean(&mut state);

        // Partial RelativeBox update must preserve untouched offsets AND dirty downstream carryover
        let resp = tool_setup_set_stock(
            &mut state.session,
            &json!({ "setup": s0, "mode": "relative_box", "top_z": 1.5 }),
        )
        .unwrap();
        assert_eq!(resp["changed"], json!(true));
        assert!(
            resp["invalidated_setup_ids"]
                .as_array()
                .unwrap()
                .contains(&json!(s1))
        );
        assert_eq!(
            state.project().setups[1].operations[0].runtime_status,
            OperationStatus::Dirty
        );
        match &state.project().setups[0].stock {
            StockConfig::RelativeBox {
                side_pos_x,
                side_pos_y,
                top_offset_z,
                bottom_offset_z,
                sheet_thickness_z,
                round_increment_mm,
                ..
            } => {
                assert!((side_pos_x.value_mm - 5.0).abs() < 1e-9);
                assert!((side_pos_y.value_mm - 8.0).abs() < 1e-9);
                assert!((top_offset_z.value_mm - 1.5).abs() < 1e-9);
                assert!((bottom_offset_z.value_mm - 2.0).abs() < 1e-9);
                assert!((sheet_thickness_z.value_mm - 18.0).abs() < 1e-9);
                assert_eq!(*round_increment_mm, Some(5.0));
            }
            other => panic!("expected RelativeBox, got {other:?}"),
        }

        // Negative stock offset is rejected cleanly (no silent clamping)
        assert!(
            tool_setup_set_stock(
                &mut state.session,
                &json!({ "setup": s0, "mode": "relative_box", "side_x": -1.0 }),
            )
            .is_err()
        );

        // RelativeCylinder mode + stock_transform partial preservation + Undo
        mark_all_ops_clean(&mut state);
        tool_setup_set_stock(
            &mut state.session,
            &json!({
                "setup": s0,
                "mode": "relative_cylinder",
                "axis": "y",
                "radial_offset_mm": 3.5,
                "top_offset_mm": 2.0,
                "bottom_offset_mm": 1.0,
                "stock_rot_xyz_deg": [0.0, 15.0, 0.0],
            }),
        )
        .unwrap();
        assert_eq!(
            state.project().setups[0].stock,
            StockConfig::RelativeCylinder {
                axis: StockAxis::Y,
                radial_offset: ParamLength::from_mm(3.5),
                top_offset: ParamLength::from_mm(2.0),
                bottom_offset: ParamLength::from_mm(1.0),
            }
        );
        assert_eq!(
            state.project().setups[0].stock_transform.rotate_deg,
            [0.0, 15.0, 0.0]
        );
        assert_eq!(
            state.project().setups[1].operations[0].runtime_status,
            OperationStatus::Dirty
        );

        // Updating only translate preserves rotate_deg
        tool_setup_set_stock(
            &mut state.session,
            &json!({ "setup": s0, "stock_translate_mm": [1.0, 2.0, 3.0] }),
        )
        .unwrap();
        assert_eq!(
            state.project().setups[0].stock_transform.rotate_deg,
            [0.0, 15.0, 0.0]
        );
        assert_eq!(
            state.project().setups[0].stock_transform.translate_mm,
            [1.0, 2.0, 3.0]
        );

        // Undo restores prior transform
        assert!(state.session.undo().is_some());
        assert_eq!(
            state.project().setups[0].stock_transform.translate_mm,
            [0.0, 0.0, 0.0]
        );
    }

    #[test]
    fn mcp_setup_set_wcs_dirties_carryover_rejects_missing_pin_and_undoes() {
        let (mut state, s0, s1) = setup_two_carryover_setups();
        mark_all_ops_clean(&mut state);

        // Missing fixture datum pin is rejected without dirtying
        assert!(
            tool_setup_set_wcs(
                &mut state.session,
                &state.assets,
                &json!({
                    "setup": s0,
                    "origin_mode": "fixture_pin",
                    "fixture_id": "missing_plate",
                    "pin_id": "pin_1",
                }),
            )
            .is_err()
        );
        assert_eq!(
            state.project().setups[1].operations[0].runtime_status,
            OperationStatus::Clean
        );

        // Valid WCS change invalidates downstream carryover setup and supports Undo
        let res = tool_setup_set_wcs(
            &mut state.session,
            &state.assets,
            &json!({
                "setup": s0,
                "wcs_slot": "g55",
                "anchor": "top_front_left",
                "clock_deg": 90.0,
            }),
        )
        .unwrap();
        assert_eq!(res["wcs_slot"], json!(WorkOffsetSlot::G55.label()));
        assert!(
            res["invalidated_setup_ids"]
                .as_array()
                .unwrap()
                .contains(&json!(s1))
        );
        assert_eq!(
            state.project().setups[1].operations[0].runtime_status,
            OperationStatus::Dirty
        );

        assert!(state.session.undo().is_some());
        assert_eq!(state.project().setups[0].wcs_slot, WorkOffsetSlot::G54);
    }

    #[test]
    fn mcp_setup_set_rotary_supports_simultaneous_rejects_non_positive_and_dirties_carryover() {
        let (mut state, s0, s1) = setup_two_carryover_setups();
        mark_all_ops_clean(&mut state);

        // Non-positive chuck/clearance dimensions are rejected (zero silent clamping)
        assert!(
            tool_setup_set_rotary(
                &mut state.session,
                &json!({ "setup": s0, "mode": "simultaneous", "chuck_diameter_mm": 0.0 }),
            )
            .is_err()
        );
        assert!(
            tool_setup_set_rotary(
                &mut state.session,
                &json!({ "setup": s0, "mode": "simultaneous", "chuck_length_mm": -5.0 }),
            )
            .is_err()
        );
        assert!(
            tool_setup_set_rotary(
                &mut state.session,
                &json!({ "setup": s0, "mode": "simultaneous", "clearance_radius_mm": 0.0 }),
            )
            .is_err()
        );

        // Simultaneous4Axis succeeds and dirties downstream carryover setup
        let res = tool_setup_set_rotary(
            &mut state.session,
            &json!({
                "setup": s0,
                "mode": "simultaneous",
                "axis": "b",
                "chuck_diameter_mm": 80.0,
                "chuck_length_mm": 25.0,
                "clearance_radius_mm": 12.0,
            }),
        )
        .unwrap();
        assert_eq!(
            state.project().setups[0].rotary.mode,
            RotaryDriveMode::Simultaneous4Axis
        );
        assert_eq!(state.project().setups[0].rotary.axis, RotaryAxisKind::YAxis);
        assert!(
            res["invalidated_setup_ids"]
                .as_array()
                .unwrap()
                .contains(&json!(s1))
        );
        assert_eq!(
            state.project().setups[1].operations[0].runtime_status,
            OperationStatus::Dirty
        );

        assert!(state.session.undo().is_some());
        assert_eq!(
            state.project().setups[0].rotary.mode,
            RotaryDriveMode::Disabled3Axis
        );
    }

    #[test]
    fn mcp_setup_manage_d1_post_target_bodies_and_carryover_validation_and_undo() {
        let (mut state, s0, s1) = setup_two_carryover_setups();
        mark_all_ops_clean(&mut state);

        // Blank post profile rejected; valid post preserves Clean status
        assert!(
            tool_setup_manage(
                &mut state.session,
                &json!({ "action": "set_post", "setup": s0, "post": "   " }),
            )
            .is_err()
        );
        let post_res = tool_setup_manage(
            &mut state.session,
            &json!({ "action": "set_post", "setup": s0, "post": "grbl-mm" }),
        )
        .unwrap();
        assert_eq!(post_res["post_profile"], json!("grbl-mm"));
        assert_eq!(
            state.project().setups[0].operations[0].runtime_status,
            OperationStatus::Clean
        );
        assert_eq!(
            state.project().setups[1].operations[0].runtime_status,
            OperationStatus::Clean
        );

        // Target bodies canonicalized + dirties carryover setup
        let tb_res = tool_setup_manage(
            &mut state.session,
            &json!({ "action": "set_target_bodies", "setup": s0, "target_bodies": [2, 0, 2] }),
        )
        .unwrap();
        assert_eq!(tb_res["target_bodies"], json!([0, 2]));
        assert_eq!(
            state.project().setups[1].operations[0].runtime_status,
            OperationStatus::Dirty
        );

        // Carryover cycle rejected (s0 -> s1 when s1 -> s0) and self-carryover rejected
        assert!(
            tool_setup_manage(
                &mut state.session,
                &json!({
                    "action": "set_carryover",
                    "setup": s0,
                    "carryover_from_setup_id": s1,
                }),
            )
            .is_err()
        );
        assert!(
            tool_setup_manage(
                &mut state.session,
                &json!({
                    "action": "set_carryover",
                    "setup": s0,
                    "carryover_from_setup_id": s0,
                }),
            )
            .is_err()
        );

        // Clearing carryover supports Undo
        tool_setup_manage(
            &mut state.session,
            &json!({ "action": "set_carryover", "setup": s1, "carryover_from_setup_id": "" }),
        )
        .unwrap();
        assert_eq!(state.project().setups[1].carryover_from_setup_id, None);
        assert!(state.session.undo().is_some());
        assert_eq!(
            state.project().setups[1].carryover_from_setup_id.as_deref(),
            Some(s0.as_str())
        );
    }

    #[test]
    fn mcp_keepout_manage_d3_validation_scoped_rest_invalidation_promote_detach_and_undo() {
        let mut state = McpSessionState::new(None);
        let s0 = state.project().setups[0].id.clone();
        let s1 = tool_setup_manage(
            &mut state.session,
            &json!({ "action": "add", "name": "Unrelated Setup" }),
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();

        tool_op_add(
            &mut state.session,
            &state.context,
            &json!({ "setup": s0, "strategy": "pocket_2d", "id": "op_rough" }),
        )
        .unwrap();
        tool_op_add(
            &mut state.session,
            &state.context,
            &json!({
                "setup": s0,
                "strategy": "pocket_2d",
                "id": "op_rest",
                "rest_mode": "preceding",
            }),
        )
        .unwrap();
        tool_op_add(
            &mut state.session,
            &state.context,
            &json!({ "setup": s1, "strategy": "facing", "id": "op_unrelated" }),
        )
        .unwrap();

        // Add with fixture_ids, axial_clearance_mm, and suppressed
        let added = tool_keepout_manage(
            &mut state.session,
            &json!({
                "action": "add",
                "id": "ko_clamp",
                "name": "Front Clamp",
                "clearance_mm": 3.0,
                "axial_clearance_mm": 1.5,
                "fixture_ids": ["fix_1"],
                "suppressed": false,
            }),
        )
        .unwrap();
        assert_eq!(added["id"], json!("ko_clamp"));

        // Duplicate ID and negative clearance are rejected
        assert!(
            tool_keepout_manage(
                &mut state.session,
                &json!({ "action": "add", "id": "ko_clamp", "name": "Dup" }),
            )
            .is_err()
        );
        assert!(
            tool_keepout_manage(
                &mut state.session,
                &json!({ "action": "add", "id": "ko_neg", "clearance_mm": -1.0 }),
            )
            .is_err()
        );
        assert!(
            tool_keepout_manage(
                &mut state.session,
                &json!({ "action": "edit", "id": "ko_clamp", "axial_clearance_mm": -0.5 }),
            )
            .is_err()
        );

        // Link to op_rough; edit dirties op_rough + downstream op_rest while leaving op_unrelated Clean
        tool_keepout_manage(
            &mut state.session,
            &json!({ "action": "link", "id": "ko_clamp", "setup": s0, "op": "op_rough" }),
        )
        .unwrap();
        mark_all_ops_clean(&mut state);

        let edited = tool_keepout_manage(
            &mut state.session,
            &json!({ "action": "edit", "id": "ko_clamp", "suppressed": true }),
        )
        .unwrap();
        let inv = edited["invalidated_op_ids"].as_array().unwrap();
        assert!(inv.contains(&json!("op_rough")));
        assert!(inv.contains(&json!("op_rest")));
        assert!(!inv.contains(&json!("op_unrelated")));
        assert_eq!(
            state.project().setups[0].operations[0].runtime_status,
            OperationStatus::Dirty
        );
        assert_eq!(
            state.project().setups[0].operations[1].runtime_status,
            OperationStatus::Dirty
        );
        assert_eq!(
            state.project().setups[1].operations[0].runtime_status,
            OperationStatus::Clean
        );

        // Detach to local then promote back to shared
        tool_keepout_manage(
            &mut state.session,
            &json!({ "action": "detach_to_local", "id": "ko_clamp", "setup": s0, "op": "op_rough" }),
        )
        .unwrap();
        assert!(
            !state.project().setups[0].operations[0]
                .avoid
                .shared_region_ids
                .contains(&"ko_clamp".to_string())
        );
        assert_eq!(
            state.project().setups[0].operations[0].avoid.fixture_ids,
            vec!["fix_1".to_string()]
        );

        let promoted = tool_keepout_manage(
            &mut state.session,
            &json!({
                "action": "promote_local",
                "setup": s0,
                "op": "op_rough",
                "name": "Promoted Clamp",
            }),
        )
        .unwrap();
        let promoted_id = promoted["id"].as_str().unwrap().to_string();
        assert!(
            state.project().setups[0].operations[0]
                .avoid
                .shared_region_ids
                .contains(&promoted_id)
        );

        // Remove dirties ONLY referencing ops + downstream Rest ops, leaving unrelated setups Clean
        mark_all_ops_clean(&mut state);
        let rem = tool_keepout_manage(
            &mut state.session,
            &json!({ "action": "remove", "id": promoted_id }),
        )
        .unwrap();
        let rem_inv = rem["invalidated_op_ids"].as_array().unwrap();
        assert!(rem_inv.contains(&json!("op_rough")));
        assert!(rem_inv.contains(&json!("op_rest")));
        assert_eq!(
            state.project().setups[1].operations[0].runtime_status,
            OperationStatus::Clean
        );

        // Undo restores the removed region and link
        assert!(state.session.undo().is_some());
        assert!(state.project().avoid_region(&promoted_id).is_some());
    }
}
