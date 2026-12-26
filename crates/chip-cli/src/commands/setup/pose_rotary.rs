//! Setup rotary kinematics, post profile, model pose, and target body authoring.

use chip_cad::{BodyId, FaceId, SurfaceKind};
use chip_cam::{
    RotaryAxisKind, RotaryDirection, RotaryDriveMode, RotaryUnwindMode, SetupModelTransform,
    SetupPartPlacement,
};
use chip_math::{DVec3, EvalContext};
use chip_project::{
    AlignPartsReport, ArrangePartsOptions, ArrangePartsReport, CommandOutcome, PartAlignMode,
    ProjectCommand, ProjectDocument, ProjectSession, SetupArrangeMode, ZGroundMode,
    align_setup_parts, arrange_setup_parts, compose_setup_cad_document, load_project_part_cads,
    parse_part_key_selector,
};
use serde::Serialize;

use super::{
    args::{
        SetupAlignPartsArgs, SetupArrangePartsArgs, SetupSetModelPoseArgs, SetupSetPartPoseArgs,
        SetupSetPostArgs, SetupSetRotaryArgs, SetupSetTargetBodiesArgs,
    },
    inspect::{SetupInspectJson, build_setup_inspect_json},
    parse_vec3_csv,
};
use crate::{
    commands::{
        author_util::{
            find_setup_index, parse_param_length_deferred, parse_param_vec2, parse_u32_csv,
            print_json, save_project_to_dest,
        },
        load_setup_cad_doc,
    },
    io::CliExitCode,
};

#[inline(never)]
pub fn run_setup_set_rotary(
    args: SetupSetRotaryArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;
    let ctx = EvalContext::new(proj.display_units);
    let mut rot = proj.setups[idx].rotary.clone();

    if let Some(ref m) = args.mode {
        rot.mode = match m.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "disabled" | "3-axis" | "off" | "none" => RotaryDriveMode::Disabled3Axis,
            "2-linear" | "two-linear" | "2linear" => RotaryDriveMode::TwoLinearPlusRotary,
            "indexed" | "3+1" | "indexed-3plus1" => RotaryDriveMode::Indexed3Plus1,
            "simultaneous" | "sim" | "4-axis" | "simultaneous-4axis" => {
                RotaryDriveMode::Simultaneous4Axis
            }
            other => {
                return Err(format!(
                    "invalid --mode '{other}'; expected disabled, 2-linear, indexed, or simultaneous"
                )
                .into());
            }
        };
    }

    if let Some(ref a) = args.axis {
        rot.axis = match a.trim().to_ascii_lowercase().as_str() {
            "a" | "x" | "x-axis" | "x_axis" => RotaryAxisKind::XAxis,
            "b" | "y" | "y-axis" | "y_axis" => RotaryAxisKind::YAxis,
            "c" | "z" | "z-axis" | "z_axis" => RotaryAxisKind::ZAxis,
            other => {
                return Err(format!("invalid --axis '{other}'; expected a/x, b/y, or c/z").into());
            }
        };
    }

    if let Some(ref d) = args.direction {
        rot.direction = match d.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "ccw" | "right-hand" | "right-hand-ccw" => RotaryDirection::RightHandCcw,
            "cw" | "left-hand" | "left-hand-cw" | "inverted" => RotaryDirection::LeftHandCw,
            other => {
                return Err(format!("invalid --direction '{other}'; expected ccw or cw").into());
            }
        };
    }

    if let Some(ref letter) = args.axis_letter {
        let trimmed = letter.trim();
        if trimmed.eq_ignore_ascii_case("auto") || trimmed.is_empty() {
            rot.axis_letter_override = None;
        } else if trimmed.len() == 1 {
            let ch = trimmed.chars().next().map(|c| c.to_ascii_uppercase());
            match ch {
                Some('A'..='C') => rot.axis_letter_override = ch,
                _ => {
                    return Err(format!(
                        "invalid --axis-letter '{trimmed}'; expected A, B, C, or auto"
                    )
                    .into());
                }
            }
        } else {
            return Err(
                format!("invalid --axis-letter '{trimmed}'; expected A, B, C, or auto").into(),
            );
        }
    }

    if let Some(ref co) = args.center_offset {
        rot.center_offset_wcs = parse_param_vec2(co, &ctx)?;
    }
    if let Some(ref cd) = args.chuck_diameter {
        rot.chuck_diameter = parse_param_length_deferred(cd, &ctx)?;
    }
    if let Some(ref cl) = args.chuck_length {
        rot.chuck_length = parse_param_length_deferred(cl, &ctx)?;
    }
    if let Some(ref side) = args.chuck_side {
        rot.chuck_end_positive = match side.trim().to_ascii_lowercase().as_str() {
            "positive" | "pos" | "+" | "+u" => true,
            "negative" | "neg" | "-" | "-u" => false,
            other => {
                return Err(format!(
                    "invalid --chuck-side '{other}'; expected negative or positive"
                )
                .into());
            }
        };
    }
    if let Some(ref clr) = args.clearance_radius {
        rot.clearance_radial_offset = parse_param_length_deferred(clr, &ctx)?;
    }
    if let Some(ref uw) = args.unwind {
        rot.unwind_mode = match uw.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "continuous" | "continuous-multi-turn" => RotaryUnwindMode::ContinuousMultiTurn,
            "shortest" | "shortest-path" => RotaryUnwindMode::WrapShortestPath,
            "positive" | "modulo-360" => RotaryUnwindMode::Modulo0To360,
            other => {
                return Err(format!(
                    "invalid --unwind '{other}'; expected continuous, shortest, or positive"
                )
                .into());
            }
        };
    }

    let mut session = ProjectSession::new(proj);
    let (invalidated_setup_ids, invalidated_op_ids) =
        match session.execute(ProjectCommand::ConfigureSetupRotary {
            setup_idx: idx,
            rotary: rot,
        })? {
            CommandOutcome::SetupRotaryConfigured {
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } => (invalidated_setup_ids, invalidated_op_ids),
            _ => (Vec::new(), Vec::new()),
        };
    let proj = session.into_document();
    let cad_doc = load_setup_cad_doc(&proj, idx, args.project.parent())?;
    let resolved =
        proj.setups[idx].resolve_with_sketches(&cad_doc, &proj.sketches, proj.display_units)?;
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let info = build_setup_inspect_json(&proj, idx, &resolved);

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            output_path: String,
            invalidated_setup_ids: Vec<String>,
            invalidated_op_ids: Vec<String>,
            setup: SetupInspectJson,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            invalidated_setup_ids,
            invalidated_op_ids,
            setup: info,
        })?;
    } else {
        crate::cli_println!(
            "Updated rotary kinematics for setup '{}' (mode={:?}, axis={}) -> {}",
            info.id,
            proj.setups[idx].rotary.mode,
            proj.setups[idx].rotary.effective_axis_letter(),
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_setup_set_post(
    args: SetupSetPostArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;
    let mut session = ProjectSession::new(proj);
    session.execute(ProjectCommand::SetSetupPostProfile {
        setup_idx: idx,
        post_profile: args.post,
    })?;
    let proj = session.into_document();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_id: String,
            post_profile: String,
            output_path: String,
        }
        print_json(&Resp {
            setup_id: proj.setups[idx].id.clone(),
            post_profile: proj.setups[idx].post_profile.clone(),
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Set post profile for setup '{}' to '{}' -> {}",
            proj.setups[idx].id,
            proj.setups[idx].post_profile,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_setup_set_model_pose(
    args: SetupSetModelPoseArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;
    let cad_doc = load_setup_cad_doc(&proj, idx, args.project.parent())?;

    if args.rot_axis.is_some() != args.rot_angle.is_some() {
        return Err("--rot-axis and --rot-angle must be specified together".into());
    }

    let target_bodies = proj.setups[idx].target_bodies.clone();
    let mut pose = if args.reset {
        SetupModelTransform::IDENTITY
    } else {
        proj.setups[idx].model_transform
    };

    if args.y_up_to_z_up {
        let cur_aabb = pose.posed_aabb_for_doc(&cad_doc, &target_bodies);
        let pivot = if cur_aabb.is_valid() {
            cur_aabb.center()
        } else {
            DVec3::ZERO
        };
        pose = pose.rotated_axis_angle_deg(DVec3::X, 90.0, pivot)?;
    }

    if let (Some(axis_raw), Some(angle_deg)) = (&args.rot_axis, args.rot_angle) {
        let axis = parse_vec3_csv(axis_raw, "--rot-axis")?;
        let cur_aabb = pose.posed_aabb_for_doc(&cad_doc, &target_bodies);
        let pivot = if cur_aabb.is_valid() {
            cur_aabb.center()
        } else {
            DVec3::ZERO
        };
        pose = pose.rotated_axis_angle_deg(axis, angle_deg, pivot)?;
    }

    if let Some(rx) = args.rot_x {
        pose.rotate_deg[0] = rx;
    }
    if let Some(ry) = args.rot_y {
        pose.rotate_deg[1] = ry;
    }
    if let Some(rz) = args.rot_z {
        pose.rotate_deg[2] = rz;
    }
    if let Some(tx) = args.move_x {
        pose.translate_mm[0] = tx;
    }
    if let Some(ty) = args.move_y {
        pose.translate_mm[1] = ty;
    }
    if let Some(tz) = args.move_z {
        pose.translate_mm[2] = tz;
    }
    pose.validate()?;

    if args.center_xy {
        let aabb = pose.posed_aabb_for_doc(&cad_doc, &target_bodies);
        pose = pose.centered_xy_for_aabb(aabb);
    }
    if args.drop_z0 {
        let aabb = pose.posed_aabb_for_doc(&cad_doc, &target_bodies);
        pose = pose.dropped_bottom_to_z0_for_aabb(aabb);
    } else if args.align_top_z0 {
        let aabb = pose.posed_aabb_for_doc(&cad_doc, &target_bodies);
        pose = pose.aligned_top_to_z0_for_aabb(aabb);
    }
    pose.validate()?;

    proj.apply_setup_model_transform(idx, pose);
    let resolved =
        proj.setups[idx].resolve_with_sketches(&cad_doc, &proj.sketches, proj.display_units)?;
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let info = build_setup_inspect_json(&proj, idx, &resolved);

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            output_path: String,
            setup: SetupInspectJson,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            setup: info,
        })?;
    } else {
        crate::cli_println!(
            "Updated model pose for setup '{}' -> {}",
            info.id,
            dest.display()
        );
        crate::cli_println!(
            "  Pose: rot=({:.2}°, {:.2}°, {:.2}°)  move=({:.3}, {:.3}, {:.3}) mm",
            pose.rotate_deg[0],
            pose.rotate_deg[1],
            pose.rotate_deg[2],
            pose.translate_mm[0],
            pose.translate_mm[1],
            pose.translate_mm[2],
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_setup_set_part_pose(
    args: SetupSetPartPoseArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;
    if args.rot_axis.is_some() != args.rot_angle.is_some() {
        return Err("--rot-axis and --rot-angle must be specified together".into());
    }

    let sel = parse_part_key_selector(&args.part)?;
    let model_id = sel.model_id;
    let body_index = sel.body_index;
    let instance_id = sel.instance_id;
    let part_model = proj
        .models
        .iter()
        .find(|m| m.role.is_part() && m.id == model_id)
        .ok_or_else(|| format!("part model '{model_id}' not found in project"))?
        .clone();

    let part_cads = load_project_part_cads(&proj, args.project.parent())?;
    let part_doc = part_cads
        .get(&part_model.id)
        .ok_or_else(|| format!("loaded CAD document missing for part model '{model_id}'"))?;

    if let Some(bi) = body_index
        && part_doc.body_display_name(BodyId(bi)).is_none()
    {
        return Err(format!(
            "body index {bi} not found in model '{}' (has {} solid body/bodies)",
            model_id,
            part_doc.bodies.len()
        )
        .into());
    }

    // Seed explicit part_placements cleanly so sibling parts/bodies are preserved.
    let expand_mid = body_index.map(|_| model_id.as_str());
    proj.seed_setup_part_placements(idx, &part_cads, expand_mid);

    let existing = if let Some(found) = proj.setups[idx]
        .part_placements
        .iter()
        .find(|p| p.matches_full_key(&model_id, body_index, instance_id.as_deref()))
        .cloned()
    {
        found
    } else if let Some(ref inst) = instance_id {
        return Err(format!(
            "part instance '{model_id}#{inst}' not found in setup '{}'",
            proj.setups[idx].id
        )
        .into());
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

    let mut included = existing.included;
    if args.include {
        included = true;
    } else if args.exclude {
        included = false;
    }

    let mirror_x = args
        .mirror_x
        .unwrap_or(if args.reset { false } else { existing.mirror_x });
    let mirror_y = args
        .mirror_y
        .unwrap_or(if args.reset { false } else { existing.mirror_y });

    let body_filter: Vec<BodyId> = body_index.map(BodyId).into_iter().collect();
    let mut pose = if args.reset {
        SetupModelTransform::IDENTITY
    } else {
        existing.transform
    };

    if let Some(face_id) = args.lay_flat_face {
        let face = part_doc
            .face(FaceId(face_id))
            .ok_or_else(|| format!("face ID {face_id} not found in model '{model_id}'"))?;
        let SurfaceKind::Plane { normal, .. } = face.surface else {
            return Err(format!("face ID {face_id} in model '{model_id}' is not planar").into());
        };
        let posed_normal = pose.transform_dir(normal);
        let cur_aabb = pose.posed_aabb_for_doc_mirrored(part_doc, &body_filter, mirror_x, mirror_y);
        let pivot = if cur_aabb.is_valid() {
            cur_aabb.center()
        } else {
            DVec3::ZERO
        };
        pose = pose.laid_flat_normal_to_neg_z(posed_normal, pivot);
    }

    if args.y_up_to_z_up {
        let cur_aabb = pose.posed_aabb_for_doc_mirrored(part_doc, &body_filter, mirror_x, mirror_y);
        let pivot = if cur_aabb.is_valid() {
            cur_aabb.center()
        } else {
            DVec3::ZERO
        };
        pose = pose.rotated_axis_angle_deg(DVec3::X, 90.0, pivot)?;
    }

    if let (Some(axis_raw), Some(angle_deg)) = (&args.rot_axis, args.rot_angle) {
        let axis = parse_vec3_csv(axis_raw, "--rot-axis")?;
        let cur_aabb = pose.posed_aabb_for_doc_mirrored(part_doc, &body_filter, mirror_x, mirror_y);
        let pivot = if cur_aabb.is_valid() {
            cur_aabb.center()
        } else {
            DVec3::ZERO
        };
        pose = pose.rotated_axis_angle_deg(axis, angle_deg, pivot)?;
    }

    if let Some(ref rot_csv) = args.rotate {
        let r = parse_vec3_csv(rot_csv, "--rotate")?;
        pose.rotate_deg = [r.x, r.y, r.z];
    }
    if let Some(rx) = args.rot_x {
        pose.rotate_deg[0] = rx;
    }
    if let Some(ry) = args.rot_y {
        pose.rotate_deg[1] = ry;
    }
    if let Some(rz) = args.rot_z {
        pose.rotate_deg[2] = rz;
    }

    if let Some(ref tr_csv) = args.translate {
        let t = parse_vec3_csv(tr_csv, "--translate")?;
        pose.translate_mm = [t.x, t.y, t.z];
    }
    if let Some(tx) = args.move_x {
        pose.translate_mm[0] = tx;
    }
    if let Some(ty) = args.move_y {
        pose.translate_mm[1] = ty;
    }
    if let Some(tz) = args.move_z {
        pose.translate_mm[2] = tz;
    }
    pose.validate()?;

    if args.center_xy {
        let aabb = pose.posed_aabb_for_doc_mirrored(part_doc, &body_filter, mirror_x, mirror_y);
        pose = pose.centered_xy_for_aabb(aabb);
    }
    if args.drop_z0 {
        let aabb = pose.posed_aabb_for_doc_mirrored(part_doc, &body_filter, mirror_x, mirror_y);
        pose = pose.dropped_bottom_to_z0_for_aabb(aabb);
    } else if args.align_top_z0 {
        let aabb = pose.posed_aabb_for_doc_mirrored(part_doc, &body_filter, mirror_x, mirror_y);
        pose = pose.aligned_top_to_z0_for_aabb(aabb);
    }
    pose.validate()?;

    let updated_placement = SetupPartPlacement {
        model_id: model_id.clone(),
        body_index,
        body_name_hint: existing.body_name_hint,
        instance_id,
        pattern_id: existing.pattern_id,
        included,
        transform: pose,
        mirror_x,
        mirror_y,
    };
    proj.apply_setup_part_placement(idx, updated_placement.clone());

    let composed = compose_setup_cad_document(&proj, idx, &part_cads)?;
    let resolved = proj.setups[idx].resolve_with_sketches(
        &composed.doc,
        &proj.sketches,
        proj.display_units,
    )?;
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let info = build_setup_inspect_json(&proj, idx, &resolved);

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            output_path: String,
            part: SetupPartPlacement,
            setup: SetupInspectJson,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            part: updated_placement,
            setup: info,
        })?;
    } else {
        let label = updated_placement.part_key().selector_string();
        crate::cli_println!(
            "Updated part placement '{}' (included={}, mirror_x={}, mirror_y={}) in setup '{}' -> {}",
            label,
            included,
            mirror_x,
            mirror_y,
            info.id,
            dest.display()
        );
        crate::cli_println!(
            "  Pose: rot=({:.2}°, {:.2}°, {:.2}°)  move=({:.3}, {:.3}, {:.3}) mm",
            pose.rotate_deg[0],
            pose.rotate_deg[1],
            pose.rotate_deg[2],
            pose.translate_mm[0],
            pose.translate_mm[1],
            pose.translate_mm[2],
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_setup_set_target_bodies(
    args: SetupSetTargetBodiesArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;
    let trimmed = args.bodies.trim();
    let target_bodies = if trimmed.eq_ignore_ascii_case("all")
        || trimmed.eq_ignore_ascii_case("clear")
        || trimmed.is_empty()
    {
        Vec::new()
    } else {
        parse_u32_csv(trimmed, "body")?
            .into_iter()
            .map(BodyId)
            .collect()
    };
    let mut session = ProjectSession::new(proj);
    let (invalidated_setup_ids, invalidated_op_ids) =
        match session.execute(ProjectCommand::SetSetupTargetBodies {
            setup_idx: idx,
            target_bodies,
        })? {
            CommandOutcome::SetupTargetBodiesUpdated {
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } => (invalidated_setup_ids, invalidated_op_ids),
            _ => (Vec::new(), Vec::new()),
        };
    let proj = session.into_document();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_id: String,
            target_bodies: Vec<u32>,
            invalidated_setup_ids: Vec<String>,
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            setup_id: proj.setups[idx].id.clone(),
            target_bodies: proj.setups[idx].target_bodies.iter().map(|b| b.0).collect(),
            invalidated_setup_ids,
            invalidated_op_ids,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Updated target bodies for setup '{}' ({:?}) -> {}",
            proj.setups[idx].id,
            proj.setups[idx]
                .target_bodies
                .iter()
                .map(|b| b.0)
                .collect::<Vec<_>>(),
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_setup_arrange_parts(
    args: SetupArrangePartsArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;

    let mode = match args
        .mode
        .trim()
        .to_ascii_lowercase()
        .replace('_', "-")
        .as_str()
    {
        "linear-x" | "linear" => SetupArrangeMode::LinearX,
        "linear-y" => SetupArrangeMode::LinearY,
        "grid-xy" | "grid" => {
            let max_w = args
                .max_row_width
                .ok_or("--max-row-width is required when --mode grid-xy is selected")?;
            SetupArrangeMode::GridXY {
                max_row_width_mm: max_w,
            }
        }
        other => {
            return Err(format!(
                "invalid --mode '{other}'; expected linear-x, linear-y, or grid-xy"
            )
            .into());
        }
    };

    let ground_z = match args
        .ground_z
        .trim()
        .to_ascii_lowercase()
        .replace('_', "-")
        .as_str()
    {
        "zero" | "z0" => ZGroundMode::Zero,
        "stock-bottom" | "stock" => ZGroundMode::StockBottom,
        raw => {
            let z: f64 = raw.parse().map_err(|_| {
                format!(
                    "invalid --ground-z '{raw}'; expected zero, stock-bottom, or finite numeric Z"
                )
            })?;
            ZGroundMode::CustomZ(z)
        }
    };

    let part_cads = load_project_part_cads(&proj, args.project.parent())?;
    let options = ArrangePartsOptions {
        mode,
        gap_mm: args.gap,
        ground_z,
        part_selectors: args.parts,
    };
    let report = arrange_setup_parts(&mut proj, idx, &part_cads, &options)?;

    let composed = compose_setup_cad_document(&proj, idx, &part_cads)?;
    let resolved = proj.setups[idx].resolve_with_sketches(
        &composed.doc,
        &proj.sketches,
        proj.display_units,
    )?;
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let info = build_setup_inspect_json(&proj, idx, &resolved);

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            output_path: String,
            report: ArrangePartsReport,
            setup: SetupInspectJson,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            report,
            setup: info,
        })?;
    } else {
        crate::cli_println!(
            "Arranged {} part(s) across {} row(s) in setup '{}' -> {}",
            report.arranged_parts.len(),
            report.row_count,
            report.setup_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_setup_align_parts(
    args: SetupAlignPartsArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;

    let mode = match args
        .align
        .trim()
        .to_ascii_lowercase()
        .replace('_', "-")
        .as_str()
    {
        "bottoms" | "bottom" => PartAlignMode::Bottoms,
        "tops" | "top" => PartAlignMode::Tops,
        "center-x" | "centerx" => PartAlignMode::CenterX,
        "center-y" | "centery" => PartAlignMode::CenterY,
        other => {
            return Err(format!(
                "invalid --align '{other}'; expected bottoms, tops, center-x, or center-y"
            )
            .into());
        }
    };

    let part_cads = load_project_part_cads(&proj, args.project.parent())?;
    let report = align_setup_parts(
        &mut proj,
        idx,
        &part_cads,
        mode,
        &args.parts,
        args.reference.as_deref(),
    )?;

    let composed = compose_setup_cad_document(&proj, idx, &part_cads)?;
    let resolved = proj.setups[idx].resolve_with_sketches(
        &composed.doc,
        &proj.sketches,
        proj.display_units,
    )?;
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let info = build_setup_inspect_json(&proj, idx, &resolved);

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            output_path: String,
            report: AlignPartsReport,
            setup: SetupInspectJson,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            report,
            setup: info,
        })?;
    } else {
        crate::cli_println!(
            "Aligned {} part(s) ({:?}) to '{}' ({:.3} mm) in setup '{}' -> {}",
            report.aligned_parts.len(),
            report.align_mode,
            report.reference_part_key,
            report.target_coord_mm,
            report.setup_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}
