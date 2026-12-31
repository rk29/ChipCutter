//! Setup rotary kinematics, post profile, model pose, and target body authoring.

use chip_cad::BodyId;
use chip_cam::{
    RotaryAxisKind, RotaryDirection, RotaryDriveMode, RotaryUnwindMode, SetupPartPlacement,
};
use chip_math::EvalContext;
use chip_project::{
    AlignPartsReport, ArrangePartsOptions, ArrangePartsReport, CommandOutcome, LayFlatTarget,
    ModelPosePatch, PartAlignMode, PartPosePatch, ProjectCommand, ProjectDocument, ProjectSession,
    QueryContext, SetupArrangeMode, ZGroundMode, compose_setup_cad_document,
    load_project_part_cads, parse_part_key_selector,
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
    let (post_profile, post_profile_file) = match (args.post, args.post_file) {
        (Some(id), Some(file)) => {
            return Err(Box::new(
                chip_project::ProfileRefError::AmbiguousPostReference {
                    context: "setup set-post".to_string(),
                    preset_id: id,
                    file_path: file,
                },
            ));
        }
        (Some(id), None) => (id, None),
        (None, Some(file)) => (String::new(), Some(file)),
        (None, None) => {
            return Err("either --post <ID> or --post-file <PATH> is required".into());
        }
    };
    let mut session = ProjectSession::new(proj);
    session.execute(ProjectCommand::SetSetupPostProfile {
        setup_idx: idx,
        post_profile,
        post_profile_file,
    })?;
    let proj = session.into_document();
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;
    let effective_label = proj.setups[idx]
        .post_profile_file
        .clone()
        .unwrap_or_else(|| proj.setups[idx].post_profile.clone());

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_id: String,
            post_profile: String,
            #[serde(skip_serializing_if = "Option::is_none")]
            post_profile_file: Option<String>,
            output_path: String,
        }
        print_json(&Resp {
            setup_id: proj.setups[idx].id.clone(),
            post_profile: proj.setups[idx].post_profile.clone(),
            post_profile_file: proj.setups[idx].post_profile_file.clone(),
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Set post profile for setup '{}' to '{}' -> {}",
            proj.setups[idx].id,
            effective_label,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_setup_set_model_pose(
    args: SetupSetModelPoseArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;
    let cad_doc = load_setup_cad_doc(&proj, idx, args.project.parent())?;

    if args.rot_axis.is_some() != args.rot_angle.is_some() {
        return Err("--rot-axis and --rot-angle must be specified together".into());
    }
    let rot_axis = args
        .rot_axis
        .as_deref()
        .map(|raw| parse_vec3_csv(raw, "--rot-axis").map(|v| [v.x, v.y, v.z]))
        .transpose()?;

    let patch = ModelPosePatch {
        reset: args.reset,
        y_up_to_z_up: args.y_up_to_z_up,
        rot_axis,
        rot_angle_deg: args.rot_angle,
        rot_x_deg: args.rot_x,
        rot_y_deg: args.rot_y,
        rot_z_deg: args.rot_z,
        translate_x_mm: args.move_x,
        translate_y_mm: args.move_y,
        translate_z_mm: args.move_z,
        center_xy: args.center_xy,
        drop_z0: args.drop_z0,
        align_top_z0: args.align_top_z0,
    };

    let qctx = QueryContext::empty().with_primary_cad(&cad_doc);
    let mut session = ProjectSession::new(proj);
    let CommandOutcome::SetupModelPoseUpdated {
        transform: pose,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = session.execute_with_context(
        ProjectCommand::SetSetupModelPose {
            setup_idx: idx,
            transform: None,
            patch: Some(patch),
            undo_label: Some("CLI Set Setup Model Pose".to_string()),
        },
        &qctx,
    )?
    else {
        return Err("unexpected command outcome for SetSetupModelPose".into());
    };
    let proj = session.into_document();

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
    let proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;
    if args.rot_axis.is_some() != args.rot_angle.is_some() {
        return Err("--rot-axis and --rot-angle must be specified together".into());
    }

    let sel = parse_part_key_selector(&args.part)?;
    let rot_axis = args
        .rot_axis
        .as_deref()
        .map(|raw| parse_vec3_csv(raw, "--rot-axis").map(|v| [v.x, v.y, v.z]))
        .transpose()?;
    let rot_csv = args
        .rotate
        .as_deref()
        .map(|raw| parse_vec3_csv(raw, "--rotate"))
        .transpose()?;
    let tr_csv = args
        .translate
        .as_deref()
        .map(|raw| parse_vec3_csv(raw, "--translate"))
        .transpose()?;

    let included = if args.include {
        Some(true)
    } else if args.exclude {
        Some(false)
    } else {
        None
    };

    let patch = PartPosePatch {
        reset: args.reset,
        lay_flat_face: args
            .lay_flat_face
            .map(|face_id| LayFlatTarget::FaceId { face_id }),
        y_up_to_z_up: args.y_up_to_z_up,
        rot_axis,
        rot_angle_deg: args.rot_angle,
        rot_x_deg: args.rot_x.or_else(|| rot_csv.map(|v| v.x)),
        rot_y_deg: args.rot_y.or_else(|| rot_csv.map(|v| v.y)),
        rot_z_deg: args.rot_z.or_else(|| rot_csv.map(|v| v.z)),
        translate_x_mm: args.move_x.or_else(|| tr_csv.map(|v| v.x)),
        translate_y_mm: args.move_y.or_else(|| tr_csv.map(|v| v.y)),
        translate_z_mm: args.move_z.or_else(|| tr_csv.map(|v| v.z)),
        center_xy: args.center_xy,
        drop_z0: args.drop_z0,
        align_top_z0: args.align_top_z0,
    };

    let part_cads = load_project_part_cads(&proj, args.project.parent())?;
    let qctx = QueryContext::empty().with_cad_docs(&part_cads);
    let mut session = ProjectSession::new(proj);
    let CommandOutcome::SetupPartPlacementUpdated {
        placement: updated_placement,
        mirror_x,
        mirror_y,
        included,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = session.execute_with_context(
        ProjectCommand::SetSetupPartPlacement {
            setup_idx: idx,
            model_id: sel.model_id,
            body_index: sel.body_index,
            instance_id: sel.instance_id,
            transform: None,
            patch: Some(patch),
            mirror_x: args.mirror_x,
            mirror_y: args.mirror_y,
            included,
            z_ground: None,
            undo_label: Some("CLI Set Setup Part Placement".to_string()),
        },
        &qctx,
    )?
    else {
        return Err("unexpected command outcome for SetSetupPartPlacement".into());
    };
    let proj = session.into_document();
    let pose = updated_placement.transform;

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
            invalidated_setup_ids: Vec<String>,
            invalidated_op_ids: Vec<String>,
            part: SetupPartPlacement,
            setup: SetupInspectJson,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            invalidated_setup_ids,
            invalidated_op_ids,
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
    let proj = ProjectDocument::load_from_path(&args.project)?;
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
    let qctx = QueryContext::empty().with_cad_docs(&part_cads);
    let mut session = ProjectSession::new(proj);
    let CommandOutcome::SetupPartsArranged {
        report,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = session.execute_with_context(
        ProjectCommand::ArrangeSetupParts {
            setup_idx: idx,
            options,
        },
        &qctx,
    )?
    else {
        return Err("unexpected command outcome for ArrangeSetupParts".into());
    };
    let proj = session.into_document();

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
            invalidated_setup_ids: Vec<String>,
            invalidated_op_ids: Vec<String>,
            report: ArrangePartsReport,
            setup: SetupInspectJson,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            invalidated_setup_ids,
            invalidated_op_ids,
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
    let proj = ProjectDocument::load_from_path(&args.project)?;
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
    let qctx = QueryContext::empty().with_cad_docs(&part_cads);
    let mut session = ProjectSession::new(proj);
    let CommandOutcome::SetupPartsAligned {
        report,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = session.execute_with_context(
        ProjectCommand::AlignSetupParts {
            setup_idx: idx,
            mode,
            part_keys: args.parts,
            reference_part: args.reference,
        },
        &qctx,
    )?
    else {
        return Err("unexpected command outcome for AlignSetupParts".into());
    };
    let proj = session.into_document();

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
            invalidated_setup_ids: Vec<String>,
            invalidated_op_ids: Vec<String>,
            report: AlignPartsReport,
            setup: SetupInspectJson,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            invalidated_setup_ids,
            invalidated_op_ids,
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
