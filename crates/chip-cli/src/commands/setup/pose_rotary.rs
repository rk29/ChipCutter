//! Setup rotary kinematics, post profile, model pose, and target body authoring.

use chip_cad::BodyId;
use chip_cam::{
    RotaryAxisKind, RotaryDirection, RotaryDriveMode, RotaryUnwindMode, SetupModelTransform,
};
use chip_math::{DVec3, EvalContext};
use chip_project::ProjectDocument;
use serde::Serialize;

use super::{
    args::{SetupSetModelPoseArgs, SetupSetPostArgs, SetupSetRotaryArgs, SetupSetTargetBodiesArgs},
    inspect::{SetupInspectJson, build_setup_inspect_json},
    mark_setup_and_carryover_dirty, parse_vec3_csv,
};
use crate::{
    commands::{
        author_util::{
            find_setup_index, parse_param_length_deferred, parse_param_vec2, parse_u32_csv,
            print_json, save_project_to_dest,
        },
        load_primary_cad_for_project,
    },
    io::CliExitCode,
};

#[inline(never)]
pub fn run_setup_set_rotary(
    args: SetupSetRotaryArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;
    let ctx = EvalContext::new(proj.display_units);
    let rot = &mut proj.setups[idx].rotary;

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
                Some('A' | 'B' | 'C') => rot.axis_letter_override = ch,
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

    mark_setup_and_carryover_dirty(&mut proj, idx);
    let cad_doc = load_primary_cad_for_project(&proj, args.project.parent())?;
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
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;
    if args.post.trim().is_empty() {
        return Err("--post must not be empty".into());
    }
    proj.setups[idx].post_profile = args.post.trim().to_string();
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
    let cad_doc = load_primary_cad_for_project(&proj, args.project.parent())?;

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
pub fn run_setup_set_target_bodies(
    args: SetupSetTargetBodiesArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut proj = ProjectDocument::load_from_path(&args.project)?;
    let idx = find_setup_index(&proj, args.setup.as_deref())?;
    let trimmed = args.bodies.trim();
    if trimmed.eq_ignore_ascii_case("all")
        || trimmed.eq_ignore_ascii_case("clear")
        || trimmed.is_empty()
    {
        proj.setups[idx].target_bodies.clear();
    } else {
        let ids = parse_u32_csv(trimmed, "body")?;
        proj.setups[idx].target_bodies = ids.into_iter().map(BodyId).collect();
    }
    mark_setup_and_carryover_dirty(&mut proj, idx);
    let dest = save_project_to_dest(&proj, &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            setup_id: String,
            target_bodies: Vec<u32>,
            output_path: String,
        }
        print_json(&Resp {
            setup_id: proj.setups[idx].id.clone(),
            target_bodies: proj.setups[idx].target_bodies.iter().map(|b| b.0).collect(),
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
