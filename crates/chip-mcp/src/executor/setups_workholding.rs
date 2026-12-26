//! Setups, WCS, oriented stock, per-Setup model pose, 4th-axis rotary, workholding hardware/wizards,
//! and shared Avoid / Keep-Out regions.

use chip_cad::{BodyId, FaceId, SurfaceKind};
use chip_cam::{
    BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, FixtureBody, FixtureKind, FixturePlateClamp,
    FixturePlatePin, FixturePlatePreset, GridCoord, ParallelsSpec, PinWcsZDatum,
    ResolvedStockGeometry, RotaryAxisKind, RotaryDriveMode, SetupBlock123Spec, SetupModelTransform,
    SetupPartPlacement, SharedAvoidRegion, StockAxis, StockConfig, StockTransform, VBlockSpec,
    WcsOrientationMode, WcsOriginMode, WorkOffsetSlot, resolve_setup_fixtures,
    validate_fixture_plate_slots,
};
use chip_math::{DVec3, ParamLength};
use chip_project::{
    ArrangePartsOptions, CommandOutcome, FixturePlateWorkflowConfig, FlipAxis, FlipJigConfig,
    FlipJigPinCount, PartAlignMode, ProjectCommand, ProjectDocument, ProjectQuery, ProjectSession,
    QueryContext, QueryError, QueryOutcome, QuickFixturePreset, SetupArrangeMode, SoftJawConfig,
    UndoHistory, ZGroundMode, add_block123_fixture_in_setup, add_fixture_plate_in_setup,
    add_fixture_preset_in_setup, add_parallels_fixture_in_setup, add_plate_clamp,
    add_plate_dowel_pin, add_rotary_module_fixture_in_setup, add_vblock_fixture_in_setup,
    add_vise_preset_in_setup, align_setup_parts, apply_fixture_plate_workflow_plan,
    apply_flip_jig_plan, apply_soft_jaw_plan, arrange_setup_parts, build_fixture_plate_workflow,
    build_soft_jaw_plan, build_two_sided_flip_jig, mark_shared_avoid_dependents_dirty,
    next_shared_avoid_id_and_name, set_shared_avoid_for_all_setup_ops, toggle_shared_avoid_link,
};
use serde_json::{Value, json};

use super::{
    LoadedCadAssets, McpSessionContext, arg_bool, arg_f64, arg_str, arg_u32, arg_usize, arg_vec3,
    build_sketch_selections, find_avoid_index, find_op_indices, find_setup_index, req_str,
    workholding_helpers::{
        find_fixture_plate_index, fixture_telemetry_json, parse_block123_layout,
        parse_block123_orientation, parse_block123_standard, parse_bolt_pattern, parse_chuck_kind,
        parse_clamp_axis, parse_fixture_z_ref, parse_inception_jaw_mode, parse_jaw_orientation,
        parse_parallels_preset, parse_pin_z_datum, parse_plate_grid_arg, parse_plate_preset,
        parse_rotary_preset, parse_vblock_axis, parse_vblock_seat_mode, parse_vblock_stock_profile,
        parse_vise_preset, require_finite, require_non_negative_mm, require_positive_mm,
    },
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
    session: &ProjectSession,
    assets: &LoadedCadAssets,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let project = session.doc();
    let idx = super::inspect_measure::resolve_setup_idx_for_query(
        project,
        super::inspect_measure::arg_selector(args, "setup").as_deref(),
    )?;

    let mut qctx = QueryContext::empty()
        .with_primary_cad(assets.primary_cad())
        .with_cad_docs(&assets.part_cads);
    if let Some(dir) = ctx.project_dir.as_deref() {
        qctx = qctx.with_project_dir(dir);
    }

    let inspection_opt = match session.query(ProjectQuery::InspectSetup { setup_idx: idx }, &qctx) {
        Ok(QueryOutcome::SetupInspection(rep)) => Some(rep),
        Err(QueryError::SetupResolutionFailed { .. }) => None,
        Err(e) => return Err(super::inspect_measure::format_query_error(&e)),
        Ok(_) => return Err("unexpected query outcome for InspectSetup".to_string()),
    };

    let setup = project.setups.get(idx).ok_or_else(|| {
        format!(
            "[out-of-range-setup-index] setup index {idx} out of range (project has {} setup(s))",
            project.setups.len()
        )
    })?;
    let composed_doc = assets
        .composed_setup_cad(project, idx)
        .unwrap_or_else(|_| assets.primary_cad().clone());
    let resolved_opt = setup
        .resolve_with_sketches(&composed_doc, &project.sketches, project.display_units)
        .ok();

    let wcs_frame_json = inspection_opt
        .as_ref()
        .map(|rep| {
            json!({
                "origin_mm": rep.wcs_origin_world_mm,
                "origin_world_mm": rep.wcs_origin_world_mm,
                "x_axis": rep.wcs_x_axis,
                "y_axis": rep.wcs_y_axis,
                "z_axis": rep.wcs_z_axis,
            })
        })
        .or_else(|| {
            resolved_opt.as_ref().map(|r| {
                let f = r.frame;
                json!({
                    "origin_mm": [f.origin_mm.x, f.origin_mm.y, f.origin_mm.z],
                    "origin_world_mm": [f.origin_mm.x, f.origin_mm.y, f.origin_mm.z],
                    "x_axis": [f.x_axis.x, f.x_axis.y, f.x_axis.z],
                    "y_axis": [f.y_axis.x, f.y_axis.y, f.y_axis.z],
                    "z_axis": [f.z_axis.x, f.z_axis.y, f.z_axis.z],
                })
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
    let probed_pin_datum_json = inspection_opt
        .as_ref()
        .and_then(|rep| rep.probed_pin_datum.as_ref())
        .map(|d| json!(d));
    let resolved_json = inspection_opt.as_ref().map(|rep| {
        json!({
            "wcs_frame": wcs_frame_json,
            "stock_kind": rep.stock_kind,
            "stock_aabb_min_wcs": rep.stock_aabb_min_wcs,
            "stock_aabb_max_wcs": rep.stock_aabb_max_wcs,
            "stock_size_mm": rep.stock_size_mm,
            "stock_cylinder": stock_cylinder_json,
            "model_aabb_min_wcs": rep.model_aabb_min_wcs,
            "model_aabb_max_wcs": rep.model_aabb_max_wcs,
            "model_size_mm": rep.model_size_mm,
            "clearance_z_wcs": rep.clearance_z_wcs,
            "retract_z_wcs": rep.retract_z_wcs,
            "rotary_envelope": rotary_envelope_json,
            "probed_pin_datum": probed_pin_datum_json,
            "fixtures": rep.fixtures,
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
        "setup_inspection": inspection_opt,
    }))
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
        Cmd::AddSetup {
            name,
            work_offset,
            explicit_id: None,
            post_profile: None,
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
            "set_post" | "set_target_bodies" | "set_carryover" => {
                let setup = &mut session.legacy_doc_mut().setups[setup_idx];
                return match action {
                    "set_post" => {
                        setup.post_profile = req_str(args, "post")?.to_string();
                        Ok(json!({ "setup_id": setup.id, "post_profile": setup.post_profile }))
                    }
                    "set_target_bodies" => {
                        let arr = args
                            .get("target_bodies")
                            .and_then(Value::as_array)
                            .ok_or("set_target_bodies requires integer array 'target_bodies'")?;
                        let ids: Vec<u32> = arr
                            .iter()
                            .filter_map(|v| v.as_u64().and_then(|n| u32::try_from(n).ok()))
                            .collect();
                        setup.target_bodies = ids.iter().copied().map(BodyId).collect();
                        setup.operations.iter_mut().for_each(|op| op.mark_dirty());
                        Ok(json!({ "setup_id": setup.id, "target_bodies": ids }))
                    }
                    _ => {
                        let upstream =
                            arg_str(args, "carryover_from_setup_id").map(ToOwned::to_owned);
                        setup.carryover_from_setup_id = upstream.clone();
                        setup.operations.iter_mut().for_each(|op| op.mark_dirty());
                        Ok(json!({ "setup_id": setup.id, "carryover_from_setup_id": upstream }))
                    }
                };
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
        _ => unreachable!("setup command always yields a setup outcome"),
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

pub(crate) fn tool_setup_set_wcs(
    project: &mut ProjectDocument,
    assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let idx = find_setup_index(project, arg_str(args, "setup"))?;
    let setup = &mut project.setups[idx];

    if let Some(slot_raw) = arg_str(args, "wcs_slot") {
        setup.wcs_slot = WorkOffsetSlot::parse(slot_raw)?;
    }

    if let Some(mode) = arg_str(args, "origin_mode") {
        match mode.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "stock_box_point" => {
                let anchor = match arg_str(args, "anchor") {
                    Some(a) => BoxAnchor27::parse(a)?,
                    None => BoxAnchor27::TOP_CENTER,
                };
                setup.wcs.origin = WcsOriginMode::StockBoxPoint { anchor };
            }
            "model_box_point" | "model_origin" | "fixed_point" => {
                let anchor = match arg_str(args, "anchor") {
                    Some(a) => BoxAnchor27::parse(a)?,
                    None => BoxAnchor27::TOP_CENTER,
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
        let anchor = BoxAnchor27::parse(a)?;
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
    let sel = super::nesting_patterns::parse_mcp_part_selector(args)
        .map_err(|e| format!("setup_set_part_pose {e}"))?;
    let (model_id, body_index, instance_id) = (sel.model_id, sel.body_index, sel.instance_id);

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

    let existing = if let Some(found) = project.setups[idx]
        .part_placements
        .iter()
        .find(|p| p.matches_full_key(&model_id, body_index, instance_id.as_deref()))
        .cloned()
    {
        found
    } else if let Some(ref inst) = instance_id {
        return Err(format!(
            "part instance '{model_id}#{inst}' not found in setup"
        ));
    } else {
        match body_index {
            Some(bi) => SetupPartPlacement::for_body(
                model_id.clone(),
                bi,
                part_doc
                    .body_display_name(BodyId(bi))
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
            ),
            None => SetupPartPlacement::new(model_id.clone()),
        }
    };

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

    let reset = arg_bool(args, "reset").unwrap_or(false);
    let mirror_x =
        arg_bool(args, "mirror_x").unwrap_or(if reset { false } else { existing.mirror_x });
    let mirror_y =
        arg_bool(args, "mirror_y").unwrap_or(if reset { false } else { existing.mirror_y });
    let included = arg_bool(args, "included").unwrap_or(existing.included);
    let body_filter: Vec<BodyId> = body_index.map(BodyId).into_iter().collect();
    let mut pose = if reset {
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
        instance_id,
        included,
        transform: pose,
        mirror_x,
        mirror_y,
        ..existing
    };
    project.apply_setup_part_placement(idx, updated.clone());

    let posed_aabb = updated.posed_aabb_for_doc(part_doc, &body_filter);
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
            let preset = parse_vise_preset(arg_str(args, "vise_preset").unwrap_or("generic"))?;
            let jaw_mode =
                parse_inception_jaw_mode(arg_str(args, "jaw_mode").unwrap_or("serrated"))?;
            let clamp_axis_override =
                match arg_str(args, "clamp_axis").or_else(|| arg_str(args, "axis")) {
                    Some(ax) => Some(parse_clamp_axis(ax)?),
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
                spec.axis = parse_vblock_axis(ax)?;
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
                spec.stock_profile = parse_vblock_stock_profile(sp)?;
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
            let preset = parse_parallels_preset(preset_raw)?;
            let mut spec = ParallelsSpec::from_preset(preset);
            if let Some(ax) = arg_str(args, "clamp_axis").or_else(|| arg_str(args, "axis")) {
                spec.clamp_axis = parse_clamp_axis(ax)?;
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
                spec.standard = parse_block123_standard(std_raw)?;
            }
            if let Some(ori_raw) = arg_str(args, "orientation") {
                spec.orientation = parse_block123_orientation(ori_raw)?;
            }
            if let Some(lay_raw) = arg_str(args, "layout") {
                spec.layout = parse_block123_layout(lay_raw)?;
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
            let preset =
                parse_rotary_preset(arg_str(args, "rotary_preset").unwrap_or("carvera_air"))?;
            let fi = add_rotary_module_fixture_in_setup(project, setup_idx, preset)
                .ok_or_else(|| "failed to add rotary module fixture".to_string())?;
            if let FixtureKind::RotaryModule(ref mut spec) =
                project.setups[setup_idx].fixtures[fi].kind
            {
                if let Some(chuck_raw) =
                    arg_str(args, "chuck_kind").or_else(|| arg_str(args, "chuck"))
                {
                    spec.chuck_kind = parse_chuck_kind(chuck_raw)?;
                }
                if let Some(jaw_raw) =
                    arg_str(args, "jaw_orientation").or_else(|| arg_str(args, "jaws"))
                {
                    spec.jaw_orientation = parse_jaw_orientation(jaw_raw)?;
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
                cfg.clamp_axis = parse_clamp_axis(ax)?;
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
                cfg.mounting_bolt_pattern = parse_bolt_pattern(bp)?;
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
