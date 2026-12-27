use std::path::PathBuf;

use crate::{
    commands::{author_util::find_setup_index, load_setup_cad_doc},
    io::CliExitCode,
};

use chip_project::{CommandOutcome, ModelPosePatch, ProjectCommand, ProjectSession, QueryContext};
use clap::Args;

#[derive(Debug, Args)]
pub struct TransformModelArgs {
    /// Path to `.chip.toml` project file.
    pub project: PathBuf,
    /// Optional target model ID to transform (defaults to the project's primary part model when omitted).
    #[arg(long)]
    pub model: Option<String>,
    /// Optional target Setup (0-based index, ID, or name). When set, updates that Setup's rigid
    /// `Setup.model_transform` instead of the project-wide `ModelEntry.transform`.
    #[arg(long)]
    pub setup: Option<String>,
    /// Optional output `.chip.toml` path (overwrites `project` in place if omitted).
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Set X rotation angle (degrees).
    #[arg(long, allow_hyphen_values = true)]
    pub rot_x: Option<f64>,
    /// Set Y rotation angle (degrees).
    #[arg(long, allow_hyphen_values = true)]
    pub rot_y: Option<f64>,
    /// Set Z rotation angle (degrees).
    #[arg(long, allow_hyphen_values = true)]
    pub rot_z: Option<f64>,
    /// Set uniform scale factor across X, Y, and Z.
    #[arg(long)]
    pub scale: Option<f64>,
    /// Set X scale factor.
    #[arg(long)]
    pub scale_x: Option<f64>,
    /// Set Y scale factor.
    #[arg(long)]
    pub scale_y: Option<f64>,
    /// Set Z scale factor.
    #[arg(long)]
    pub scale_z: Option<f64>,
    /// Uniformly scale so transformed X span equals `<mm>`.
    #[arg(long)]
    pub fit_size_x: Option<f64>,
    /// Uniformly scale so transformed Y span equals `<mm>`.
    #[arg(long)]
    pub fit_size_y: Option<f64>,
    /// Uniformly scale so transformed Z span equals `<mm>`.
    #[arg(long)]
    pub fit_size_z: Option<f64>,
    /// Set X translation (`mm`).
    #[arg(long, allow_hyphen_values = true)]
    pub move_x: Option<f64>,
    /// Set Y translation (`mm`).
    #[arg(long, allow_hyphen_values = true)]
    pub move_y: Option<f64>,
    /// Set Z translation (`mm`).
    #[arg(long, allow_hyphen_values = true)]
    pub move_z: Option<f64>,
    /// Apply `+90° X` (`Y-Up -> Z-Up`) world rotation around model center.
    #[arg(long)]
    pub y_up_to_z_up: bool,
    /// Mirror model geometry across the YZ plane (`x -> -x`) while preserving outward surface normals.
    #[arg(long)]
    pub mirror_x: bool,
    /// Center transformed XY bounds on `(0, 0)`.
    #[arg(long)]
    pub center_xy: bool,
    /// Drop bottom (`min Z`) to `Z = 0`.
    #[arg(long)]
    pub drop_z0: bool,
    /// Align top (`max Z`) to `Z = 0`.
    #[arg(long)]
    pub align_top_z0: bool,
    /// Reset transform to identity before applying any other flags.
    #[arg(long)]
    pub reset: bool,
}

#[inline(never)]
pub fn run_transform_model(
    args: TransformModelArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let mut session = ProjectSession::open_from_path(&args.project)?;
    if let Some(setup_sel) = args.setup.clone() {
        return run_transform_setup_model(session, &setup_sel, args);
    }
    let part_idx = if let Some(ref mid) = args.model {
        session
            .doc()
            .models
            .iter()
            .position(|m| m.id == *mid)
            .ok_or_else(|| format!("model '{mid}' not found in project"))?
    } else {
        session
            .doc()
            .primary_part_model_index()
            .ok_or("project contains no target part [[models]] entry to transform")?
    };
    let first = session.doc().models[part_idx].clone();
    let raw_doc =
        chip_project::load_raw_model_entry_cad_doc_from_project(args.project.parent(), &first)?;

    let before_doc = raw_doc.transformed(&first.transform);
    let before_sz = before_doc.aabb_mm.size();

    let mut xf = if args.reset {
        chip_cad::ModelTransform::IDENTITY
    } else {
        first.transform
    };

    if args.y_up_to_z_up {
        let cur_center = raw_doc.transformed(&xf).aabb_mm.center();
        xf = xf.rotated_world_axis_deg(chip_math::DVec3::X, 90.0, cur_center);
    }
    if args.mirror_x {
        xf.mirror_x = true;
    }
    if let Some(rx) = args.rot_x {
        xf.rotate_deg[0] = rx;
    }
    if let Some(ry) = args.rot_y {
        xf.rotate_deg[1] = ry;
    }
    if let Some(rz) = args.rot_z {
        xf.rotate_deg[2] = rz;
    }
    if let Some(s) = args.scale {
        xf.scale = [s, s, s];
    }
    if let Some(sx) = args.scale_x {
        xf.scale[0] = sx;
    }
    if let Some(sy) = args.scale_y {
        xf.scale[1] = sy;
    }
    if let Some(sz) = args.scale_z {
        xf.scale[2] = sz;
    }
    if let Some(tx) = args.move_x {
        xf.translate_mm[0] = tx;
    }
    if let Some(ty) = args.move_y {
        xf.translate_mm[1] = ty;
    }
    if let Some(tz) = args.move_z {
        xf.translate_mm[2] = tz;
    }
    xf.validate()?;

    let mut cur_doc = raw_doc.transformed(&xf);
    if let Some(target_x) = args.fit_size_x {
        xf = xf.scaled_uniformly_to_fit_axis(cur_doc.aabb_mm, 0, target_x);
        cur_doc = raw_doc.transformed(&xf);
    } else if let Some(target_y) = args.fit_size_y {
        xf = xf.scaled_uniformly_to_fit_axis(cur_doc.aabb_mm, 1, target_y);
        cur_doc = raw_doc.transformed(&xf);
    } else if let Some(target_z) = args.fit_size_z {
        xf = xf.scaled_uniformly_to_fit_axis(cur_doc.aabb_mm, 2, target_z);
        cur_doc = raw_doc.transformed(&xf);
    }
    if args.center_xy {
        xf = xf.centered_xy_for_aabb(cur_doc.aabb_mm);
        cur_doc = raw_doc.transformed(&xf);
    }
    if args.drop_z0 {
        xf = xf.dropped_bottom_to_z0_for_aabb(cur_doc.aabb_mm);
        cur_doc = raw_doc.transformed(&xf);
    } else if args.align_top_z0 {
        xf = xf.aligned_top_to_z0_for_aabb(cur_doc.aabb_mm);
        cur_doc = raw_doc.transformed(&xf);
    }

    let CommandOutcome::ModelTransformed { .. } =
        session.execute(ProjectCommand::TransformModel {
            model_idx: part_idx,
            transform: xf,
            undo_label: Some("CLI Transform Model".to_string()),
        })?
    else {
        return Err("unexpected command outcome for TransformModel".into());
    };

    let dest = args.output.unwrap_or_else(|| args.project.clone());
    session.save_to_path(&dest, args.project.parent())?;

    let after_sz = cur_doc.aabb_mm.size();
    crate::cli_println!("Transformed model '{}' in {}", first.id, dest.display());
    crate::cli_println!(
        "  Before: {:.2} × {:.2} × {:.2} mm (Z [{:.2} .. {:.2}])",
        before_sz.x,
        before_sz.y,
        before_sz.z,
        before_doc.aabb_mm.min.z,
        before_doc.aabb_mm.max.z
    );
    crate::cli_println!(
        "  After:  {:.2} × {:.2} × {:.2} mm (Z [{:.2} .. {:.2}])",
        after_sz.x,
        after_sz.y,
        after_sz.z,
        cur_doc.aabb_mm.min.z,
        cur_doc.aabb_mm.max.z
    );
    crate::cli_println!(
        "  Transform: rot=({:.2}°, {:.2}°, {:.2}°)  scale=({:.4}, {:.4}, {:.4})  move=({:.3}, {:.3}, {:.3}) mm",
        xf.rotate_deg[0],
        xf.rotate_deg[1],
        xf.rotate_deg[2],
        xf.scale[0],
        xf.scale[1],
        xf.scale[2],
        xf.translate_mm[0],
        xf.translate_mm[1],
        xf.translate_mm[2],
    );
    Ok(CliExitCode::SUCCESS)
}

fn run_transform_setup_model(
    mut session: ProjectSession,
    setup_sel: &str,
    args: TransformModelArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    if args.scale.is_some()
        || args.scale_x.is_some()
        || args.scale_y.is_some()
        || args.scale_z.is_some()
        || args.fit_size_x.is_some()
        || args.fit_size_y.is_some()
        || args.fit_size_z.is_some()
        || args.mirror_x
    {
        return Err(
            "non-rigid scaling flags (--scale / --scale-* / --fit-size-*) cannot be combined with --setup; per-Setup model transforms are rigid SE(3) poses (omit --setup to scale project-wide ModelEntry.transform)"
                .into(),
        );
    }

    let idx = find_setup_index(session.doc(), Some(setup_sel))?;
    let cad_doc = load_setup_cad_doc(session.doc(), idx, args.project.parent())?;
    let target_bodies = session.doc().setups[idx].target_bodies.clone();

    let before_pose = session.doc().setups[idx].model_transform;
    let before_aabb = before_pose.posed_aabb_for_doc(&cad_doc, &target_bodies);
    let before_sz = before_aabb.size();

    let patch = ModelPosePatch {
        reset: args.reset,
        y_up_to_z_up: args.y_up_to_z_up,
        rot_axis: None,
        rot_angle_deg: None,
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
    let CommandOutcome::SetupModelPoseUpdated {
        transform: pose, ..
    } = session.execute_with_context(
        ProjectCommand::SetSetupModelPose {
            setup_idx: idx,
            transform: None,
            patch: Some(patch),
            undo_label: Some("CLI Transform Setup Model Pose".to_string()),
        },
        &qctx,
    )?
    else {
        return Err("unexpected command outcome for SetSetupModelPose".into());
    };

    let after_aabb = pose.posed_aabb_for_doc(&cad_doc, &target_bodies);
    let after_sz = after_aabb.size();

    let _ = session.doc().setups[idx].resolve_with_sketches(
        &cad_doc,
        &session.doc().sketches,
        session.doc().display_units,
    )?;

    let dest = args.output.unwrap_or_else(|| args.project.clone());
    session.save_to_path(&dest, args.project.parent())?;
    let proj = session.doc();

    crate::cli_println!(
        "Transformed model pose for setup '{}' in {}",
        proj.setups[idx].id,
        dest.display()
    );
    if before_aabb.is_valid() {
        crate::cli_println!(
            "  Before: {:.2} × {:.2} × {:.2} mm (Z [{:.2} .. {:.2}])",
            before_sz.x,
            before_sz.y,
            before_sz.z,
            before_aabb.min.z,
            before_aabb.max.z
        );
    }
    if after_aabb.is_valid() {
        crate::cli_println!(
            "  After:  {:.2} × {:.2} × {:.2} mm (Z [{:.2} .. {:.2}])",
            after_sz.x,
            after_sz.y,
            after_sz.z,
            after_aabb.min.z,
            after_aabb.max.z
        );
    }
    crate::cli_println!(
        "  Pose: rot=({:.2}°, {:.2}°, {:.2}°)  move=({:.3}, {:.3}, {:.3}) mm",
        pose.rotate_deg[0],
        pose.rotate_deg[1],
        pose.rotate_deg[2],
        pose.translate_mm[0],
        pose.translate_mm[1],
        pose.translate_mm[2],
    );
    Ok(CliExitCode::SUCCESS)
}
