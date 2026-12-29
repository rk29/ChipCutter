//! Setups inspection, per-Setup model/part pose, arrangement, alignment, and workholding
//! hardware/wizards — routed exclusively through [`ProjectSession::execute`] /
//! [`ProjectSession::execute_with_context`] and [`ProjectSession::query`].

use chip_cad::BodyId;
use chip_cam::{
    FixtureKind, FixturePlateClamp, FixturePlatePin, FixturePlatePreset, GridCoord,
    ResolvedStockGeometry, resolve_setup_fixtures, validate_fixture_plate_slots,
};
use chip_math::ParamLength;
use chip_project::{
    ArrangePartsOptions, CommandOutcome, FixturePlateWorkflowConfig, FlipAxis, FlipJigConfig,
    FlipJigPinCount, LayFlatTarget, ModelPosePatch, PartAlignMode, PartPosePatch, ProjectCommand,
    ProjectDocument, ProjectQuery, ProjectSession, QueryContext, QueryError, QueryOutcome,
    SetupArrangeMode, SoftJawConfig, SoftJawOutputMode, ZGroundMode,
};
use serde_json::{Value, json};

use super::{
    LoadedCadAssets, McpSessionContext, arg_bool, arg_str, arg_u32, arg_usize, arg_vec3,
    find_setup_index, req_str,
    workholding_helpers::{
        apply_fixture_body_updates, apply_plate_clamp_overrides, build_fixture_body_for_add,
        explicit_string_arg, find_fixture_plate_index, fixture_telemetry_json, opt_f64_strict,
        parse_bolt_pattern, parse_clamp_axis, parse_pin_z_datum, parse_plate_grid_arg,
        parse_plate_preset, require_non_negative_mm, require_positive_mm,
        resolve_fixture_index_for_command, resolve_fixture_index_for_update,
    },
};

fn cad_query_context(assets: &LoadedCadAssets) -> QueryContext<'_> {
    QueryContext::empty()
        .with_primary_cad(assets.primary_cad())
        .with_cad_docs(&assets.part_cads)
}

fn parse_z_ground_mode(val: &Value) -> Result<ZGroundMode, String> {
    if val.is_null() {
        return Ok(ZGroundMode::Zero);
    }
    if val.is_number() {
        let z = val
            .as_f64()
            .filter(|v| v.is_finite())
            .ok_or_else(|| "ground_z must be a finite number".to_string())?;
        return Ok(ZGroundMode::CustomZ(z));
    }
    if let Some(raw) = val.as_str() {
        let s = raw.trim().to_ascii_lowercase().replace('-', "_");
        return match s.as_str() {
            "zero" | "z0" => Ok(ZGroundMode::Zero),
            "stock_bottom" | "stock" => Ok(ZGroundMode::StockBottom),
            other => {
                let z: f64 = other.parse().map_err(|_| {
                    format!(
                        "invalid ground_z '{other}'; expected 'zero', 'stock_bottom', or numeric Z"
                    )
                })?;
                if !z.is_finite() {
                    return Err("ground_z must be finite".to_string());
                }
                Ok(ZGroundMode::CustomZ(z))
            }
        };
    }
    Err("ground_z must be 'zero', 'stock_bottom', or a number".to_string())
}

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

    let mut qctx = cad_query_context(assets);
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
                let aabb = pl.posed_aabb_for_doc(doc, &bodies);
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
                "mirror_x": pl.mirror_x,
                "mirror_y": pl.mirror_y,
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

pub(crate) fn tool_setup_set_model_pose(
    session: &mut ProjectSession,
    assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let idx = find_setup_index(session.doc(), arg_str(args, "setup"))?;
    let rot_axis = arg_vec3(args, "rot_axis")?;
    let rot_angle_deg = opt_f64_strict(args, "rot_angle_deg")?;
    let rot_xyz = arg_vec3(args, "rot_xyz_deg")?;
    let tr_xyz = arg_vec3(args, "translate_mm")?;

    let patch = ModelPosePatch {
        reset: arg_bool(args, "reset").unwrap_or(false),
        y_up_to_z_up: arg_bool(args, "y_up_to_z_up").unwrap_or(false),
        rot_axis,
        rot_angle_deg,
        rot_x_deg: rot_xyz.map(|v| v[0]),
        rot_y_deg: rot_xyz.map(|v| v[1]),
        rot_z_deg: rot_xyz.map(|v| v[2]),
        translate_x_mm: tr_xyz.map(|v| v[0]),
        translate_y_mm: tr_xyz.map(|v| v[1]),
        translate_z_mm: tr_xyz.map(|v| v[2]),
        center_xy: arg_bool(args, "center_xy").unwrap_or(false),
        drop_z0: arg_bool(args, "drop_z0").unwrap_or(false),
        align_top_z0: arg_bool(args, "align_top_z0").unwrap_or(false),
    };

    let qctx = cad_query_context(assets);
    let outcome = session
        .execute_with_context(
            ProjectCommand::SetSetupModelPose {
                setup_idx: idx,
                transform: None,
                patch: Some(patch),
                undo_label: None,
            },
            &qctx,
        )
        .map_err(|e| e.to_string())?;

    let CommandOutcome::SetupModelPoseUpdated {
        setup_id,
        transform,
        changed,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = outcome
    else {
        return Err("unexpected command outcome for SetSetupModelPose".to_string());
    };

    Ok(json!({
        "setup_id": setup_id,
        "model_transform": transform,
        "changed": changed,
        "invalidated_setup_ids": invalidated_setup_ids,
        "invalidated_op_ids": invalidated_op_ids,
    }))
}

fn parse_mcp_rot_axis_array(args: &Value) -> Result<Option<[f64; 3]>, String> {
    let Some(val) = args.get("rot_axis") else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    if let Some(s) = val.as_str() {
        return match s.trim().to_ascii_lowercase().as_str() {
            "x" => Ok(Some([1.0, 0.0, 0.0])),
            "y" => Ok(Some([0.0, 1.0, 0.0])),
            "z" => Ok(Some([0.0, 0.0, 1.0])),
            other => Err(format!(
                "invalid rot_axis '{other}'; expected 'x', 'y', 'z', or [ax, ay, az]"
            )),
        };
    }
    arg_vec3(args, "rot_axis")
}

fn parse_mcp_lay_flat_target(val: &Value) -> Result<LayFlatTarget, String> {
    if let Some(face_id) = val.as_u64() {
        let fid = u32::try_from(face_id)
            .map_err(|_| format!("lay_flat_face {face_id} exceeds u32 range"))?;
        return Ok(LayFlatTarget::FaceId { face_id: fid });
    }
    if let Some(dir) = val.as_str() {
        return match dir.trim().to_ascii_lowercase().as_str() {
            "+x" => Ok(LayFlatTarget::Direction {
                normal: [1.0, 0.0, 0.0],
            }),
            "-x" => Ok(LayFlatTarget::Direction {
                normal: [-1.0, 0.0, 0.0],
            }),
            "+y" => Ok(LayFlatTarget::Direction {
                normal: [0.0, 1.0, 0.0],
            }),
            "-y" => Ok(LayFlatTarget::Direction {
                normal: [0.0, -1.0, 0.0],
            }),
            "+z" => Ok(LayFlatTarget::Direction {
                normal: [0.0, 0.0, 1.0],
            }),
            "-z" => Ok(LayFlatTarget::Direction {
                normal: [0.0, 0.0, -1.0],
            }),
            other => Err(format!(
                "invalid lay_flat_face '{other}'; expected planar face ID or '+x'|'-x'|'+y'|'-y'|'+z'|'-z'"
            )),
        };
    }
    Err("lay_flat_face must be a planar face ID integer or cardinal direction string".to_string())
}

pub(crate) fn tool_setup_set_part_pose(
    session: &mut ProjectSession,
    assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let idx = find_setup_index(session.doc(), arg_str(args, "setup"))?;
    let sel = super::nesting_patterns::parse_mcp_part_selector(args)
        .map_err(|e| format!("setup_set_part_pose {e}"))?;

    let lay_flat_face = args
        .get("lay_flat_face")
        .filter(|v| !v.is_null())
        .map(parse_mcp_lay_flat_target)
        .transpose()?;
    let rot_axis = parse_mcp_rot_axis_array(args)?;
    let rot_angle_deg = opt_f64_strict(args, "rot_angle_deg")?;
    let rot_xyz = arg_vec3(args, "rotate_deg")?.or(arg_vec3(args, "rot_xyz_deg")?);
    let tr_xyz = arg_vec3(args, "translate_mm")?;
    let z_ground = args
        .get("z_ground")
        .filter(|v| !v.is_null())
        .map(parse_z_ground_mode)
        .transpose()?;

    let patch = PartPosePatch {
        reset: arg_bool(args, "reset").unwrap_or(false),
        lay_flat_face,
        y_up_to_z_up: arg_bool(args, "y_up_to_z_up").unwrap_or(false),
        rot_axis,
        rot_angle_deg,
        rot_x_deg: rot_xyz.map(|v| v[0]),
        rot_y_deg: rot_xyz.map(|v| v[1]),
        rot_z_deg: rot_xyz.map(|v| v[2]),
        translate_x_mm: tr_xyz.map(|v| v[0]),
        translate_y_mm: tr_xyz.map(|v| v[1]),
        translate_z_mm: tr_xyz.map(|v| v[2]),
        center_xy: arg_bool(args, "center_xy").unwrap_or(false),
        drop_z0: arg_bool(args, "drop_z0").unwrap_or(false),
        align_top_z0: arg_bool(args, "align_top_z0").unwrap_or(false),
    };

    let qctx = cad_query_context(assets);
    let outcome = session
        .execute_with_context(
            ProjectCommand::SetSetupPartPlacement {
                setup_idx: idx,
                model_id: sel.model_id,
                body_index: sel.body_index,
                instance_id: sel.instance_id,
                transform: None,
                patch: Some(patch),
                mirror_x: arg_bool(args, "mirror_x"),
                mirror_y: arg_bool(args, "mirror_y"),
                included: arg_bool(args, "included"),
                z_ground,
                undo_label: None,
            },
            &qctx,
        )
        .map_err(|e| e.to_string())?;

    let CommandOutcome::SetupPartPlacementUpdated {
        setup_id,
        placement,
        changed,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = outcome
    else {
        return Err("unexpected command outcome for SetSetupPartPlacement".to_string());
    };

    let body_filter: Vec<BodyId> = placement.body_index.map(BodyId).into_iter().collect();
    let posed_aabb = assets
        .part_cads
        .get(&placement.model_id)
        .map(|part_doc| placement.posed_aabb_for_doc(part_doc, &body_filter));
    let min_json = posed_aabb
        .filter(|b| b.is_valid())
        .map(|b| json!([b.min.x, b.min.y, b.min.z]));
    let max_json = posed_aabb
        .filter(|b| b.is_valid())
        .map(|b| json!([b.max.x, b.max.y, b.max.z]));

    Ok(json!({
        "setup_id": setup_id,
        "placement": placement,
        "posed_aabb_min_mm": min_json,
        "posed_aabb_max_mm": max_json,
        "part_placements_count": session.doc().setups[idx].part_placements.len(),
        "changed": changed,
        "invalidated_setup_ids": invalidated_setup_ids,
        "invalidated_op_ids": invalidated_op_ids,
    }))
}

pub(crate) fn tool_setup_arrange_parts(
    session: &mut ProjectSession,
    assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let setup_sel = arg_str(args, "setup").or_else(|| arg_str(args, "setup_id"));
    let idx = find_setup_index(session.doc(), setup_sel)?;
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
            let max_w = opt_f64_strict(args, "max_row_width_mm")?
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
    let gap_mm = opt_f64_strict(args, "gap_mm")?.unwrap_or(5.0);
    let ground_z = match args.get("ground_z") {
        None => ZGroundMode::Zero,
        Some(v) => parse_z_ground_mode(v)?,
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
    let qctx = cad_query_context(assets);
    let outcome = session
        .execute_with_context(
            ProjectCommand::ArrangeSetupParts {
                setup_idx: idx,
                options,
            },
            &qctx,
        )
        .map_err(|e| e.to_string())?;
    let CommandOutcome::SetupPartsArranged { report, .. } = outcome else {
        return Err("unexpected command outcome for ArrangeSetupParts".to_string());
    };
    serde_json::to_value(report).map_err(|e| e.to_string())
}

pub(crate) fn tool_setup_align_parts(
    session: &mut ProjectSession,
    assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let setup_sel = arg_str(args, "setup").or_else(|| arg_str(args, "setup_id"));
    let idx = find_setup_index(session.doc(), setup_sel)?;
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
    let reference_part = arg_str(args, "reference_part")
        .or_else(|| arg_str(args, "reference"))
        .map(str::to_string);

    let qctx = cad_query_context(assets);
    let outcome = session
        .execute_with_context(
            ProjectCommand::AlignSetupParts {
                setup_idx: idx,
                mode,
                part_keys: part_selectors,
                reference_part,
            },
            &qctx,
        )
        .map_err(|e| e.to_string())?;
    let CommandOutcome::SetupPartsAligned { report, .. } = outcome else {
        return Err("unexpected command outcome for AlignSetupParts".to_string());
    };
    serde_json::to_value(report).map_err(|e| e.to_string())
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

fn handle_workholding_action(
    session: &mut ProjectSession,
    assets: &LoadedCadAssets,
    setup_idx: usize,
    action: &str,
    args: &Value,
) -> Result<Value, String> {
    match action {
        "update" => {
            let fixture_idx =
                resolve_fixture_index_for_update(&session.doc().setups[setup_idx], args)?;
            let mut fixture = session.doc().setups[setup_idx]
                .fixtures
                .get(fixture_idx)
                .cloned()
                .ok_or_else(|| format!("fixture index {fixture_idx} out of range in setup"))?;
            apply_fixture_body_updates(&mut fixture, session.doc(), args)?;
            let qctx = cad_query_context(assets);
            let outcome = session
                .execute_with_context(
                    ProjectCommand::UpdateFixture {
                        setup_idx,
                        fixture_idx,
                        fixture: Box::new(fixture),
                        undo_label: None,
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;
            let CommandOutcome::FixtureUpdated {
                setup_id,
                fixture_idx,
                fixture_id,
                changed,
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } = outcome
            else {
                return Err("unexpected command outcome for UpdateFixture".to_string());
            };
            let project = session.doc();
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
            let solid = resolved_solids.get(fixture_idx);
            let f = &project.setups[setup_idx].fixtures[fixture_idx];
            let mut resp = json!({
                "setup_id": setup_id,
                "action": "update",
                "fixture_idx": fixture_idx,
                "fixture_id": fixture_id,
                "fixture_name": f.name,
                "kind": f.kind.short_badge(),
                "enabled": f.enabled,
                "collision_margin_mm": f.clearance_margin.value_mm,
                "changed": changed,
                "triangle_count": solid.map(|s| s.mesh_wcs.triangles.len()).unwrap_or(0),
                "aabb_min_wcs": solid.map(|s| [s.aabb_wcs.min.x, s.aabb_wcs.min.y, s.aabb_wcs.min.z]),
                "aabb_max_wcs": solid.map(|s| [s.aabb_wcs.max.x, s.aabb_wcs.max.y, s.aabb_wcs.max.z]),
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
            });
            if let Some(telemetry) =
                fixture_telemetry_json(f, resolved_setup.as_ref().map(|r| &r.stock))
                && let Some(obj) = resp.as_object_mut()
            {
                obj.insert("telemetry".to_string(), telemetry);
            }
            Ok(resp)
        }
        "duplicate" => {
            let fixture_idx = resolve_fixture_index_for_command(
                &session.doc().setups[setup_idx],
                args,
                "fixture",
            )?;
            let outcome = session
                .execute(ProjectCommand::DuplicateFixture {
                    setup_idx,
                    fixture_idx,
                })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::FixtureDuplicated {
                setup_id,
                source_idx,
                new_idx,
                new_fixture_id,
                new_name,
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } = outcome
            else {
                return Err("unexpected command outcome for DuplicateFixture".to_string());
            };
            Ok(json!({
                "setup_id": setup_id,
                "action": "duplicate",
                "source_idx": source_idx,
                "fixture_idx": new_idx,
                "fixture_id": new_fixture_id,
                "fixture_name": new_name,
                "fixture_count": session.doc().setups[setup_idx].fixtures.len(),
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "reorder" => {
            let fixture_count = session.doc().setups[setup_idx].fixtures.len();
            let from_idx = resolve_fixture_index_for_command(
                &session.doc().setups[setup_idx],
                args,
                "fixture",
            )?;
            let to_slot = if let Some(slot) = arg_usize(args, "to_slot") {
                slot
            } else if let Some(to_idx) = arg_usize(args, "to_index") {
                if to_idx >= fixture_count || to_idx > from_idx {
                    to_idx + 1
                } else {
                    to_idx
                }
            } else {
                return Err("reorder requires integer 'to_slot' or 'to_index'".to_string());
            };
            let outcome = session
                .execute(ProjectCommand::ReorderFixture {
                    setup_idx,
                    from_idx,
                    to_slot,
                })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::FixtureReordered {
                setup_id,
                from_idx,
                to_idx,
                changed,
                ..
            } = outcome
            else {
                return Err("unexpected command outcome for ReorderFixture".to_string());
            };
            Ok(json!({
                "setup_id": setup_id,
                "action": "reorder",
                "from_idx": from_idx,
                "to_idx": to_idx,
                "changed": changed,
                "fixture_count": session.doc().setups[setup_idx].fixtures.len(),
            }))
        }
        "set_auto_avoid" => {
            let enabled = arg_bool(args, "enabled")
                .ok_or_else(|| "set_auto_avoid requires boolean 'enabled'".to_string())?;
            let outcome = session
                .execute(ProjectCommand::SetSetupAutoAvoidFixtures { setup_idx, enabled })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::SetupAutoAvoidFixturesUpdated {
                setup_id,
                enabled,
                changed,
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } = outcome
            else {
                return Err("unexpected command outcome for SetSetupAutoAvoidFixtures".to_string());
            };
            Ok(json!({
                "setup_id": setup_id,
                "action": "set_auto_avoid",
                "enabled": enabled,
                "changed": changed,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "update_pin" => {
            let plate_idx = find_fixture_plate_index(session.doc(), setup_idx, args)?;
            let FixtureKind::FixturePlate { pins, .. } =
                &session.doc().setups[setup_idx].fixtures[plate_idx].kind
            else {
                return Err("target fixture is not a fixture plate".to_string());
            };
            let pin_sel = arg_str(args, "pin_id")
                .or_else(|| arg_str(args, "hardware_id"))
                .or_else(|| arg_str(args, "id"));
            let pin_idx = if let Some(idx) = arg_usize(args, "pin_idx") {
                idx
            } else if let Some(pid) = pin_sel {
                pins.iter()
                    .position(|p| {
                        p.id.eq_ignore_ascii_case(pid) || p.name.eq_ignore_ascii_case(pid)
                    })
                    .ok_or_else(|| format!("plate dowel pin '{pid}' not found on fixture plate"))?
            } else if pins.len() == 1 {
                0
            } else {
                return Err("update_pin requires 'pin_id', 'hardware_id', or 'pin_idx'".to_string());
            };
            let mut pin = pins
                .get(pin_idx)
                .cloned()
                .ok_or_else(|| format!("pin index {pin_idx} out of range on fixture plate"))?;
            let (gx, gy, has_explicit_grid) = parse_plate_grid_arg(args)?;
            if has_explicit_grid {
                pin.grid = GridCoord { col: gx, row: gy };
            }
            if let Some(d) = opt_f64_strict(args, "diameter_mm")? {
                pin.diameter = ParamLength::from_mm(d);
            }
            if let Some(p) = opt_f64_strict(args, "protrusion_mm")? {
                pin.protrusion = ParamLength::from_mm(p);
            }
            if let Some(is_ref) =
                arg_bool(args, "is_reference_datum").or_else(|| arg_bool(args, "reference_datum"))
            {
                pin.is_reference_datum = is_ref;
            }
            if let Some(name) = explicit_string_arg(args, "name")? {
                pin.name = name;
            }
            if let Some(new_id) = explicit_string_arg(args, "new_id")? {
                pin.id = new_id;
            }
            let snap = arg_bool(args, "snap_to_nearest_valid")
                .or_else(|| arg_bool(args, "snap"))
                .unwrap_or(false);
            let outcome = session
                .execute(ProjectCommand::UpdatePlateDowelPin {
                    setup_idx,
                    fixture_idx: plate_idx,
                    pin_idx,
                    pin,
                    snap_to_nearest_valid: snap,
                })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::PlateDowelPinUpdated {
                setup_id,
                fixture_id,
                pin_idx,
                pin_id,
                col,
                row,
                changed,
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } = outcome
            else {
                return Err("unexpected command outcome for UpdatePlateDowelPin".to_string());
            };
            Ok(json!({
                "setup_id": setup_id,
                "action": "update_pin",
                "fixture_id": fixture_id,
                "pin_idx": pin_idx,
                "pin_id": pin_id,
                "grid": [col, row],
                "changed": changed,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "update_clamp" => {
            let plate_idx = find_fixture_plate_index(session.doc(), setup_idx, args)?;
            let FixtureKind::FixturePlate { clamps, .. } =
                &session.doc().setups[setup_idx].fixtures[plate_idx].kind
            else {
                return Err("target fixture is not a fixture plate".to_string());
            };
            let clamp_sel = arg_str(args, "clamp_id")
                .or_else(|| arg_str(args, "hardware_id"))
                .or_else(|| arg_str(args, "id"));
            let clamp_idx = if let Some(idx) = arg_usize(args, "clamp_idx") {
                idx
            } else if let Some(cid) = clamp_sel {
                clamps
                    .iter()
                    .position(|c| {
                        c.id.eq_ignore_ascii_case(cid) || c.name.eq_ignore_ascii_case(cid)
                    })
                    .ok_or_else(|| format!("plate clamp '{cid}' not found on fixture plate"))?
            } else if clamps.len() == 1 {
                0
            } else {
                return Err(
                    "update_clamp requires 'clamp_id', 'hardware_id', or 'clamp_idx'".to_string(),
                );
            };
            let mut clamp = clamps
                .get(clamp_idx)
                .cloned()
                .ok_or_else(|| format!("clamp index {clamp_idx} out of range on fixture plate"))?;
            let (gx, gy, has_explicit_grid) = parse_plate_grid_arg(args)?;
            if has_explicit_grid {
                clamp.bolt_grid = GridCoord { col: gx, row: gy };
            }
            if let Some(yaw) = opt_f64_strict(args, "yaw_deg")? {
                clamp.yaw_deg = yaw;
            }
            if let Some(bd) = opt_f64_strict(args, "bolt_diameter_mm")? {
                clamp.bolt_diameter =
                    ParamLength::from_mm(require_positive_mm("bolt_diameter_mm", bd)?);
            }
            apply_plate_clamp_overrides(&mut clamp, args)?;
            if let Some(name) = explicit_string_arg(args, "name")? {
                clamp.name = name;
            }
            if let Some(new_id) = explicit_string_arg(args, "new_id")? {
                clamp.id = new_id;
            }
            let snap = arg_bool(args, "snap_to_nearest_valid")
                .or_else(|| arg_bool(args, "snap"))
                .unwrap_or(false);
            let bolt_dia_out = clamp.bolt_diameter.value_mm;
            let strap_h_out = clamp.strap_height.value_mm;
            let outcome = session
                .execute(ProjectCommand::UpdatePlateClamp {
                    setup_idx,
                    fixture_idx: plate_idx,
                    clamp_idx,
                    clamp,
                    snap_to_nearest_valid: snap,
                })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::PlateClampUpdated {
                setup_id,
                fixture_id,
                clamp_idx,
                clamp_id,
                col,
                row,
                changed,
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } = outcome
            else {
                return Err("unexpected command outcome for UpdatePlateClamp".to_string());
            };
            Ok(json!({
                "setup_id": setup_id,
                "action": "update_clamp",
                "fixture_id": fixture_id,
                "clamp_idx": clamp_idx,
                "clamp_id": clamp_id,
                "bolt_grid": [col, row],
                "bolt_diameter_mm": bolt_dia_out,
                "strap_height_mm": strap_h_out,
                "changed": changed,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        other => Err(format!(
            "unsupported workholding_add action '{other}'; expected add, update, duplicate, reorder, set_auto_avoid, update_pin, or update_clamp"
        )),
    }
}

pub(crate) fn tool_workholding_add(
    session: &mut ProjectSession,
    assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let setup_idx = find_setup_index(session.doc(), arg_str(args, "setup"))?;
    let action = arg_str(args, "action")
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "add".to_string());
    if action != "add" {
        return handle_workholding_action(session, assets, setup_idx, &action, args);
    }

    let kind = req_str(args, "kind")?;
    let margin_override = match opt_f64_strict(args, "margin_mm")? {
        Some(margin) => Some(require_non_negative_mm("margin_mm", margin)?),
        None => None,
    };

    let (added_idx, added_pin_id, added_clamp_id, invalidated_setup_ids, invalidated_op_ids) =
        match kind {
            "pin" => {
                let plate_idx = find_fixture_plate_index(session.doc(), setup_idx, args)?;
                let (gx, gy, has_explicit_grid) = parse_plate_grid_arg(args)?;
                let default_dia = match &session.doc().setups[setup_idx].fixtures[plate_idx].kind {
                    FixtureKind::FixturePlate { dowel_hole_dia, .. } => dowel_hole_dia.value_mm,
                    _ => 6.0,
                };
                let diameter = opt_f64_strict(args, "diameter_mm")?.unwrap_or(default_dia);
                let protrusion = opt_f64_strict(args, "protrusion_mm")?.unwrap_or(6.0);
                let is_ref = arg_bool(args, "is_reference_datum")
                    .or_else(|| arg_bool(args, "reference_datum"))
                    .unwrap_or(false);
                let snap = arg_bool(args, "snap_to_nearest_valid")
                    .or_else(|| arg_bool(args, "snap"))
                    .unwrap_or(!has_explicit_grid);
                let pin_id = explicit_string_arg(args, "pin_id")?
                    .or(explicit_string_arg(args, "hardware_id")?)
                    .or(explicit_string_arg(args, "id")?)
                    .unwrap_or_default();
                let pin_name =
                    explicit_string_arg(args, "name")?.unwrap_or_else(|| "Dowel Pin".to_string());
                let pin = FixturePlatePin::new(
                    pin_id,
                    pin_name,
                    GridCoord { col: gx, row: gy },
                    diameter,
                    protrusion,
                    is_ref,
                );
                let outcome = session
                    .execute(ProjectCommand::AddPlateDowelPin {
                        setup_idx,
                        fixture_idx: plate_idx,
                        pin,
                        snap_to_nearest_valid: snap,
                    })
                    .map_err(|e| e.to_string())?;
                let CommandOutcome::PlateDowelPinAdded {
                    pin_id,
                    invalidated_setup_ids,
                    invalidated_op_ids,
                    ..
                } = outcome
                else {
                    return Err("unexpected command outcome for AddPlateDowelPin".to_string());
                };
                (
                    plate_idx,
                    Some(pin_id),
                    None,
                    invalidated_setup_ids,
                    invalidated_op_ids,
                )
            }
            "plate_clamp" => {
                let plate_idx = find_fixture_plate_index(session.doc(), setup_idx, args)?;
                let (gx, gy, has_explicit_grid) = parse_plate_grid_arg(args)?;
                let yaw_deg = opt_f64_strict(args, "yaw_deg")?.unwrap_or(0.0);
                let snap = arg_bool(args, "snap_to_nearest_valid")
                    .or_else(|| arg_bool(args, "snap"))
                    .unwrap_or(!has_explicit_grid);
                let (default_threaded_dia, plate_pitch) =
                    match &session.doc().setups[setup_idx].fixtures[plate_idx].kind {
                        FixtureKind::FixturePlate {
                            threaded_hole_dia,
                            grid_pitch,
                            ..
                        } => (threaded_hole_dia.value_mm, grid_pitch.value_mm),
                        _ => (6.0, 20.0),
                    };
                let explicit_bolt_dia = match opt_f64_strict(args, "bolt_diameter_mm")? {
                    Some(d) => Some(require_positive_mm("bolt_diameter_mm", d)?),
                    None => None,
                };
                let clamp_id = explicit_string_arg(args, "clamp_id")?
                    .or(explicit_string_arg(args, "hardware_id")?)
                    .or(explicit_string_arg(args, "id")?)
                    .unwrap_or_default();
                let clamp_name =
                    explicit_string_arg(args, "name")?.unwrap_or_else(|| "Plate Clamp".to_string());
                let mut clamp = FixturePlateClamp::default_for_pitch(
                    clamp_id,
                    clamp_name,
                    GridCoord { col: gx, row: gy },
                    yaw_deg,
                    default_threaded_dia,
                    plate_pitch,
                );
                if let Some(bd) = explicit_bolt_dia {
                    clamp.bolt_diameter = ParamLength::from_mm(bd);
                }
                apply_plate_clamp_overrides(&mut clamp, args)?;
                let outcome = session
                    .execute(ProjectCommand::AddPlateClamp {
                        setup_idx,
                        fixture_idx: plate_idx,
                        clamp,
                        snap_to_nearest_valid: snap,
                    })
                    .map_err(|e| e.to_string())?;
                let CommandOutcome::PlateClampAdded {
                    clamp_id,
                    invalidated_setup_ids,
                    invalidated_op_ids,
                    ..
                } = outcome
                else {
                    return Err("unexpected command outcome for AddPlateClamp".to_string());
                };
                (
                    plate_idx,
                    None,
                    Some(clamp_id),
                    invalidated_setup_ids,
                    invalidated_op_ids,
                )
            }
            _ => {
                let body = build_fixture_body_for_add(
                    session.doc(),
                    setup_idx,
                    kind,
                    args,
                    margin_override,
                )?;
                let outcome = session
                    .execute(ProjectCommand::AddFixture {
                        setup_idx,
                        fixture: Box::new(body),
                        register_fixture_model: None,
                        undo_label: None,
                    })
                    .map_err(|e| e.to_string())?;
                let CommandOutcome::FixtureAdded {
                    fixture_idx,
                    invalidated_setup_ids,
                    invalidated_op_ids,
                    ..
                } = outcome
                else {
                    return Err("unexpected command outcome for AddFixture".to_string());
                };
                (
                    fixture_idx,
                    None,
                    None,
                    invalidated_setup_ids,
                    invalidated_op_ids,
                )
            }
        };

    let project = session.doc();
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
        "invalidated_setup_ids": invalidated_setup_ids,
        "invalidated_op_ids": invalidated_op_ids,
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
        if let Some(pid) = added_pin_id
            && let Some(last_pin) = pins.iter().find(|p| p.id == pid)
        {
            obj.insert("pin_id".to_string(), json!(last_pin.id));
            obj.insert(
                "grid".to_string(),
                json!([last_pin.grid.col, last_pin.grid.row]),
            );
        }
        if let Some(cid) = added_clamp_id
            && let Some(last_clamp) = clamps.iter().find(|c| c.id == cid)
        {
            obj.insert("clamp_id".to_string(), json!(last_clamp.id));
            obj.insert(
                "bolt_grid".to_string(),
                json!([last_clamp.bolt_grid.col, last_clamp.bolt_grid.row]),
            );
            obj.insert(
                "bolt_diameter_mm".to_string(),
                json!(last_clamp.bolt_diameter.value_mm),
            );
            obj.insert(
                "strap_height_mm".to_string(),
                json!(last_clamp.strap_height.value_mm),
            );
        }
    }
    Ok(resp)
}

pub(crate) fn tool_workholding_remove(
    session: &mut ProjectSession,
    args: &Value,
) -> Result<Value, String> {
    let setup_idx = find_setup_index(session.doc(), arg_str(args, "setup"))?;

    let hardware_id_opt = explicit_string_arg(args, "hardware_id")?
        .or(explicit_string_arg(args, "pin_id")?)
        .or(explicit_string_arg(args, "clamp_id")?);
    if let Some(hardware_id) = hardware_id_opt {
        let plate_idx = find_fixture_plate_index(session.doc(), setup_idx, args)?;
        let outcome = session
            .execute(ProjectCommand::RemovePlateHardware {
                setup_idx,
                fixture_idx: plate_idx,
                hardware_id,
            })
            .map_err(|e| e.to_string())?;
        let CommandOutcome::PlateHardwareRemoved {
            setup_id,
            fixture_id,
            hardware_id,
            cleared_wcs_pin_datum,
            invalidated_setup_ids,
            invalidated_op_ids,
            ..
        } = outcome
        else {
            return Err("unexpected command outcome for RemovePlateHardware".to_string());
        };
        return Ok(json!({
            "setup_id": setup_id,
            "fixture_id": fixture_id,
            "removed_hardware_id": hardware_id,
            "cleared_wcs_pin_datum": cleared_wcs_pin_datum,
            "invalidated_setup_ids": invalidated_setup_ids,
            "invalidated_op_ids": invalidated_op_ids,
        }));
    }

    let fixture_idx =
        resolve_fixture_index_for_command(&session.doc().setups[setup_idx], args, "fixture")?;
    let outcome = session
        .execute(ProjectCommand::RemoveFixture {
            setup_idx,
            fixture_idx,
        })
        .map_err(|e| e.to_string())?;
    let CommandOutcome::FixtureRemoved {
        setup_id,
        removed_fixture_id,
        removed_name,
        remaining_fixtures,
        cleared_wcs_pin_datum,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = outcome
    else {
        return Err("unexpected command outcome for RemoveFixture".to_string());
    };
    Ok(json!({
        "setup_id": setup_id,
        "removed_fixture_id": removed_fixture_id,
        "removed_name": removed_name,
        "remaining_fixtures": remaining_fixtures,
        "cleared_wcs_pin_datum": cleared_wcs_pin_datum,
        "invalidated_setup_ids": invalidated_setup_ids,
        "invalidated_op_ids": invalidated_op_ids,
    }))
}

pub(crate) fn tool_workholding_wizard(
    session: &mut ProjectSession,
    assets: &LoadedCadAssets,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let wizard = req_str(args, "wizard")?;
    let setup_idx = find_setup_index(session.doc(), arg_str(args, "setup"))?;
    let flip_axis = match arg_str(args, "flip_axis").unwrap_or("x") {
        "y" | "Y" => FlipAxis::YAxis,
        _ => FlipAxis::XAxis,
    };
    let qctx = cad_query_context(assets);

    match wizard {
        "flip_jig" => {
            let mut cfg = FlipJigConfig {
                flip_axis,
                ..FlipJigConfig::default()
            };
            if let Some(d) = opt_f64_strict(args, "pin_diameter_mm")? {
                cfg.pin_diameter_mm = d.max(1.0);
            }
            if let Some(pc) = arg_u32(args, "pin_count") {
                cfg.pin_count = match pc {
                    4 => FlipJigPinCount::FourSymmetric,
                    _ => FlipJigPinCount::TwoOnAxis,
                };
            }
            if let Some(c) = opt_f64_strict(args, "pin_fit_clearance_mm")? {
                cfg.pin_fit_clearance_mm = c;
            }
            if let Some(py) = opt_f64_strict(args, "poka_yoke_offset_mm")? {
                cfg.poka_yoke_offset_mm = py;
            }
            if let Some(em) = opt_f64_strict(args, "edge_margin_mm")? {
                cfg.edge_margin_mm = em;
            }
            if let Some(pd) = opt_f64_strict(args, "pin_depth_mm")? {
                cfg.stock_pin_depth_mm = pd;
            }
            if let Some(sb) = arg_bool(args, "include_spoilboard_setup") {
                cfg.include_spoilboard_setup = sb;
            }
            let outcome = session
                .execute_with_context(
                    ProjectCommand::ApplyFlipJigWizard {
                        setup_idx,
                        config: Box::new(cfg),
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;
            let CommandOutcome::FlipJigWizardApplied {
                flip_setup_id,
                pin_sketch_id,
                pin_sketch_entity_count,
                flip_axis,
                flip_centerline_mm,
                hole_diameter_mm,
                pin_centers_setup1_wcs,
                pin_centers_setup2_wcs,
                max_symmetry_error_mm,
                min_part_clearance_mm,
                created_op_ids,
                invalidated_setup_ids,
                ..
            } = outcome
            else {
                return Err("unexpected command outcome for ApplyFlipJigWizard".to_string());
            };
            Ok(json!({
                "wizard": "flip_jig",
                "flip_axis": match flip_axis { FlipAxis::XAxis => "x", FlipAxis::YAxis => "y" },
                "flip_centerline_mm": flip_centerline_mm,
                "hole_diameter_mm": hole_diameter_mm,
                "pin_count": pin_centers_setup1_wcs.len(),
                "pin_centers_setup1_wcs": pin_centers_setup1_wcs,
                "pin_centers_setup2_wcs": pin_centers_setup2_wcs,
                "max_symmetry_error_mm": max_symmetry_error_mm,
                "min_part_clearance_mm": min_part_clearance_mm,
                "pin_sketch_id": pin_sketch_id,
                "pin_sketch_entity_count": pin_sketch_entity_count,
                "created_setup_id": flip_setup_id,
                "created_op_ids": created_op_ids,
                "invalidated_setup_ids": invalidated_setup_ids,
                "setup_count": session.doc().setups.len(),
                "warnings": Vec::<String>::new(),
            }))
        }
        "plate_flip_wizard" | "fixture_plate" | "fixture_plate_workflow" => {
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
            if let Some(d) = opt_f64_strict(args, "pin_diameter_mm")? {
                cfg.pin_diameter_mm = d.max(1.0);
            }
            if let Some(p) = opt_f64_strict(args, "pin_protrusion_mm")? {
                cfg.pin_protrusion_mm = p;
            }
            if let Some(bd) = opt_f64_strict(args, "pin_bore_depth_mm")? {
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
            let plate_preset = cfg.plate_preset;
            let probed_pin_wcs = cfg.anchor_wcs_to_reference_pin;
            let emit_probe_macro = cfg.emit_probe_datum_macro;
            let outcome = session
                .execute_with_context(
                    ProjectCommand::ApplyFixturePlateWizard {
                        setup_idx,
                        config: Box::new(cfg),
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;
            let CommandOutcome::FixturePlateWizardApplied {
                report,
                flip_setup_id,
                grid_pitch_mm,
                pin_spacing_mm,
                max_flip_alignment_error_mm,
                pin_grid_coords,
                setup2_pin_grid_coords,
                clamp_grid_coords,
                invalidated_setup_ids,
                ..
            } = outcome
            else {
                return Err("unexpected command outcome for ApplyFixturePlateWizard".to_string());
            };
            Ok(json!({
                "wizard": "plate_flip_wizard",
                "preset": plate_preset,
                "grid_pitch_mm": grid_pitch_mm,
                "pin_spacing_mm": pin_spacing_mm,
                "max_flip_alignment_error_mm": max_flip_alignment_error_mm,
                "pin_grid_coords": pin_grid_coords,
                "setup2_pin_grid_coords": setup2_pin_grid_coords,
                "clamp_grid_coords": clamp_grid_coords,
                "vise_prep_setup_idx": report.vise_prep_setup_idx,
                "setup1_idx": report.setup1_idx,
                "setup2_idx": report.setup2_idx,
                "probed_pin_wcs": probed_pin_wcs,
                "emit_probe_macro": emit_probe_macro,
                "pin_sketch_id": report.pin_sketch_id,
                "setup1_plate_fixture_id": report.setup1_plate_fixture_id,
                "created_setup_id": flip_setup_id,
                "invalidated_setup_ids": invalidated_setup_ids,
                "warnings": report.warnings,
                "setup_count": session.doc().setups.len(),
            }))
        }
        "soft_jaws" => {
            let mut cfg = SoftJawConfig::default();
            if let Some(ax) = arg_str(args, "clamp_axis").or_else(|| arg_str(args, "axis")) {
                cfg.clamp_axis = parse_clamp_axis(ax)?;
            }
            if let Some(v) = opt_f64_strict(args, "jaw_width_mm")? {
                cfg.jaw_width_mm = v;
            }
            if let Some(v) = opt_f64_strict(args, "jaw_depth_mm")? {
                cfg.jaw_depth_mm = v;
            }
            if let Some(v) = opt_f64_strict(args, "jaw_height_mm")? {
                cfg.jaw_height_mm = v;
            }
            if let Some(v) = opt_f64_strict(args, "jaw_gap_mm")? {
                cfg.jaw_gap_mm = v;
            }
            if let Some(v) = opt_f64_strict(args, "grip_depth_mm")? {
                cfg.grip_depth_mm = v;
            }
            if let Some(v) = opt_f64_strict(args, "part_clearance_mm")? {
                cfg.part_clearance_mm = v;
            }
            if let Some(v) = opt_f64_strict(args, "corner_relief_radius_mm")? {
                cfg.corner_relief_radius_mm = v;
            }
            if let Some(create_setup) =
                arg_bool(args, "create_machining_setup").or_else(|| arg_bool(args, "add_setup"))
            {
                cfg.output_mode = if create_setup {
                    SoftJawOutputMode::Both
                } else {
                    SoftJawOutputMode::PrintableStl
                };
            }
            if let Some(bp) = arg_str(args, "bolt_pattern") {
                cfg.mounting_bolt_pattern = parse_bolt_pattern(bp)?;
            }

            let stl_dir_opt = match arg_str(args, "export_stl_dir") {
                Some(dir_raw) => Some(super::backplot::resolve_workspace_scoped_output_path(
                    ctx,
                    dir_raw,
                    "export_stl_dir",
                )?),
                None => None,
            };

            let outcome = session
                .execute_with_context(
                    ProjectCommand::ApplySoftJawWizard {
                        setup_idx,
                        config: Box::new(cfg),
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;

            let CommandOutcome::SoftJawWizardApplied {
                jaw_setup_id,
                sketch_id,
                jaw_width_mm,
                jaw_depth_mm,
                jaw_height_mm,
                grip_depth_mm,
                part_clearance_mm,
                corner_relief_count,
                has_both_pockets,
                fixed_jaw_triangle_count,
                movable_jaw_triangle_count,
                fixed_jaw_stl,
                movable_jaw_stl,
                created_op_ids,
                invalidated_setup_ids,
                ..
            } = outcome
            else {
                return Err("unexpected command outcome for ApplySoftJawWizard".to_string());
            };

            let mut exported_fixed: Option<String> = None;
            let mut exported_movable: Option<String> = None;
            if let Some(stl_dir) = stl_dir_opt {
                std::fs::create_dir_all(&stl_dir).map_err(|e| {
                    format!(
                        "failed to create export_stl_dir '{}': {e}",
                        stl_dir.display()
                    )
                })?;
                if let Some(ref bytes) = fixed_jaw_stl {
                    let p = stl_dir.join("fixed_jaw.stl");
                    std::fs::write(&p, bytes)
                        .map_err(|e| format!("failed to write '{}': {e}", p.display()))?;
                    exported_fixed = Some(p.display().to_string());
                }
                if let Some(ref bytes) = movable_jaw_stl {
                    let p = stl_dir.join("movable_jaw.stl");
                    std::fs::write(&p, bytes)
                        .map_err(|e| format!("failed to write '{}': {e}", p.display()))?;
                    exported_movable = Some(p.display().to_string());
                }
            }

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
                "sketch_id": sketch_id,
                "created_setup_id": jaw_setup_id,
                "created_op_ids": created_op_ids,
                "invalidated_setup_ids": invalidated_setup_ids,
                "warnings": Vec::<String>::new(),
                "setup_count": session.doc().setups.len(),
            }))
        }
        other => Err(format!(
            "unsupported wizard '{other}'; expected flip_jig, plate_flip_wizard, fixture_plate, or soft_jaws"
        )),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
#[path = "setups_workholding_tests.rs"]
mod tests;
