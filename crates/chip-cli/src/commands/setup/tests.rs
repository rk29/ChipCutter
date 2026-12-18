#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_cam::{Setup, WorkOffsetSlot};
use chip_fixtures::sample_multi_feature_bracket_step;
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};

use std::path::PathBuf;

use chip_cam::{FixedBoxXyAlign, FixedBoxZAlign, StockConfig};
use chip_math::ParamLength;

use super::{
    SetupAlignPartsArgs, SetupArrangePartsArgs, SetupSetModelPoseArgs, SetupSetStockArgs,
    inspect::build_setup_inspect_json, run_setup_align_parts, run_setup_arrange_parts,
    run_setup_set_model_pose, run_setup_set_stock,
};
use crate::commands::transform_model::{TransformModelArgs, run_transform_model};
use crate::{commands::load_setup_cad_doc, io::CliExitCode};

fn make_two_setup_temp_project(tag: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "chipcutter_m129_cli_{}_{}",
        tag,
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let step_text = sample_multi_feature_bracket_step(false).unwrap();
    let step_path = dir.join("bracket.step");
    std::fs::write(&step_path, step_text.as_bytes()).unwrap();

    let mut proj = ProjectDocument::new("M129 CLI Pose Test");
    proj.models.push(ModelEntry {
        id: "part_1".to_string(),
        path: "bracket.step".to_string(),
        sha256: compute_sha256_hex(step_text.as_bytes()),
        role: chip_project::ModelRole::Part,
        unit_override: None,
        transform: chip_cad::ModelTransform::IDENTITY,
    });
    proj.setups = vec![
        Setup::new("setup_1", "Op 1", WorkOffsetSlot::G54),
        Setup::new("setup_2", "Op 2", WorkOffsetSlot::G55),
    ];
    let proj_path = dir.join("job.chip.toml");
    proj.save_to_path(&proj_path).unwrap();
    (dir, proj_path)
}

#[test]
fn cli_setup_set_model_pose_and_transform_model_with_setup_work_independently() {
    let (dir, proj_path) = make_two_setup_temp_project("set_pose");

    // 1. Set arbitrary axis-angle + drop-z0 + center-xy on Setup 2 ONLY
    let code = run_setup_set_model_pose(SetupSetModelPoseArgs {
        project: proj_path.clone(),
        setup: Some("setup_2".to_string()),
        rot_x: None,
        rot_y: None,
        rot_z: None,
        rot_axis: Some("1,0,0".to_string()),
        rot_angle: Some(180.0),
        move_x: None,
        move_y: None,
        move_z: None,
        y_up_to_z_up: false,
        center_xy: true,
        drop_z0: true,
        align_top_z0: false,
        reset: false,
        output: None,
        json: false,
    })
    .unwrap();
    assert_eq!(code, CliExitCode::SUCCESS);

    let loaded = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert!(loaded.setups[0].model_transform.is_identity());
    assert!(!loaded.setups[1].model_transform.is_identity());
    assert!(loaded.models[0].transform.is_identity());

    // Inspect JSON emits `model_transform`
    let cad_doc = load_setup_cad_doc(&loaded, 1, Some(&dir)).unwrap();
    let rs2 = loaded.setups[1]
        .resolve_with_sketches(&cad_doc, &loaded.sketches, loaded.display_units)
        .unwrap();
    let inspect_json = serde_json::to_value(build_setup_inspect_json(&loaded, 1, &rs2)).unwrap();
    assert!(inspect_json.get("model_transform").is_some());
    let posed_aabb = loaded.setups[1]
        .model_transform
        .posed_aabb_for_doc(&cad_doc, &[]);
    assert!(posed_aabb.min.z.abs() < 1e-5);
    assert!(posed_aabb.center().x.abs() < 1e-5);
    assert!(posed_aabb.center().y.abs() < 1e-5);

    // 2. `transform-model --setup setup_1` updates Setup 1 without mutating ModelEntry.transform
    let code2 = run_transform_model(TransformModelArgs {
        project: proj_path.clone(),
        model: None,
        setup: Some("setup_1".to_string()),
        output: None,
        rot_x: Some(0.0),
        rot_y: Some(0.0),
        rot_z: Some(90.0),
        scale: None,
        scale_x: None,
        scale_y: None,
        scale_z: None,
        fit_size_x: None,
        fit_size_y: None,
        fit_size_z: None,
        move_x: Some(12.5),
        move_y: Some(-4.0),
        move_z: Some(0.0),
        y_up_to_z_up: false,
        mirror_x: false,
        center_xy: false,
        drop_z0: false,
        align_top_z0: false,
        reset: false,
    })
    .unwrap();
    assert_eq!(code2, CliExitCode::SUCCESS);
    let loaded2 = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert!((loaded2.setups[0].model_transform.rotate_deg[2] - 90.0).abs() < 1e-9);
    assert!((loaded2.setups[0].model_transform.translate_mm[0] - 12.5).abs() < 1e-9);
    assert!(loaded2.models[0].transform.is_identity());

    // 3. Combining non-rigid `--scale` with `--setup` returns a clear validation error
    let err = run_transform_model(TransformModelArgs {
        project: proj_path.clone(),
        model: None,
        setup: Some("setup_1".to_string()),
        output: None,
        rot_x: None,
        rot_y: None,
        rot_z: None,
        scale: Some(2.0),
        scale_x: None,
        scale_y: None,
        scale_z: None,
        fit_size_x: None,
        fit_size_y: None,
        fit_size_z: None,
        move_x: None,
        move_y: None,
        move_z: None,
        y_up_to_z_up: false,
        mirror_x: false,
        center_xy: false,
        drop_z0: false,
        align_top_z0: false,
        reset: false,
    })
    .unwrap_err();
    assert!(err.to_string().contains("non-rigid"));

    // 4. `--reset` restores identity
    let code3 = run_setup_set_model_pose(SetupSetModelPoseArgs {
        project: proj_path.clone(),
        setup: Some("setup_2".to_string()),
        rot_x: None,
        rot_y: None,
        rot_z: None,
        rot_axis: None,
        rot_angle: None,
        move_x: None,
        move_y: None,
        move_z: None,
        y_up_to_z_up: false,
        center_xy: false,
        drop_z0: false,
        align_top_z0: false,
        reset: true,
        output: None,
        json: false,
    })
    .unwrap();
    assert_eq!(code3, CliExitCode::SUCCESS);
    let loaded3 = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert!(loaded3.setups[1].model_transform.is_identity());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn m130_setup_set_stock_orientation_placement_axis_angle_and_reset_roundtrip() {
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "chipcutter_m130_cli_{}_{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let proj_path = dir.join("job.chip.toml");

    let mut proj = ProjectDocument::new("M130 CLI Stock Transform Test");
    proj.setups[0].stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(80.0),
        depth_y: ParamLength::from_mm(40.0),
        height_z: ParamLength::from_mm(20.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    proj.save_to_path(&proj_path).unwrap();

    let make_args = |proj_path: PathBuf| SetupSetStockArgs {
        project: proj_path,
        setup: None,
        mode: None,
        side_x: None,
        side_neg_x: None,
        side_y: None,
        side_neg_y: None,
        top_offset: None,
        bottom_offset: None,
        sheet_thickness: None,
        round_increment: None,
        x: None,
        y: None,
        z: None,
        xy_align: None,
        xy_dx: None,
        xy_dy: None,
        z_align: None,
        z_allowance: None,
        axis: None,
        radial_offset: None,
        diameter: None,
        length: None,
        axial_top_offset: None,
        carryover_from: None,
        rot_x: None,
        rot_y: None,
        rot_z: None,
        rot_axis: None,
        rot_angle: None,
        move_x: None,
        move_y: None,
        move_z: None,
        reset_transform: false,
        output: None,
        json: false,
    };

    // 1. Direct Euler Z rotation + XY placement via CLI `setup set-stock`
    let mut args1 = make_args(proj_path.clone());
    args1.rot_z = Some(30.0);
    args1.move_x = Some(5.0);
    args1.move_y = Some(-3.0);
    assert_eq!(run_setup_set_stock(args1).unwrap(), CliExitCode::SUCCESS);

    let loaded1 = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert!((loaded1.setups[0].stock_transform.rotate_deg[2] - 30.0).abs() < 1e-9);
    assert!((loaded1.setups[0].stock_transform.translate_mm[0] - 5.0).abs() < 1e-9);
    assert!((loaded1.setups[0].stock_transform.translate_mm[1] - (-3.0)).abs() < 1e-9);
    assert!(!loaded1.setups[0].stock_transform.has_xy_tilt());

    // Inspect JSON reports stock_transform and non-axis-aligned stock_frame_wcs
    let cad_doc = chip_cad::CadDocument::empty();
    let resolved1 = loaded1.setups[0]
        .resolve_with_sketches(&cad_doc, &loaded1.sketches, loaded1.display_units)
        .unwrap();
    let inspect1 = build_setup_inspect_json(&loaded1, 0, &resolved1);
    assert!(!inspect1.stock_transform.is_identity);
    assert!(!inspect1.stock_transform.has_xy_tilt);
    assert!(
        inspect1
            .stock_frame_wcs
            .as_ref()
            .is_some_and(|f| !f.is_axis_aligned)
    );

    // 2. Arbitrary 3D axis-angle rotation `--reset-transform --rot-axis 1,1,0 --rot-angle 15`
    let mut args2 = make_args(proj_path.clone());
    args2.reset_transform = true;
    args2.rot_axis = Some("1,1,0".to_string());
    args2.rot_angle = Some(15.0);
    assert_eq!(run_setup_set_stock(args2).unwrap(), CliExitCode::SUCCESS);

    let loaded2 = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert!(loaded2.setups[0].stock_transform.has_xy_tilt());
    assert_eq!(loaded2.setups[0].stock_transform.translate_mm, [0.0; 3]);

    // 3. Unpaired `--rot-axis` without `--rot-angle` returns a clear validation error
    let mut args_bad = make_args(proj_path.clone());
    args_bad.rot_axis = Some("0,0,1".to_string());
    let err = run_setup_set_stock(args_bad).unwrap_err();
    assert!(err.to_string().contains("--rot-axis and --rot-angle"));

    // 4. `--reset-transform` restores identity and omits `stock_transform` from `.chip.toml`
    let mut args3 = make_args(proj_path.clone());
    args3.reset_transform = true;
    assert_eq!(run_setup_set_stock(args3).unwrap(), CliExitCode::SUCCESS);
    let raw_toml = std::fs::read_to_string(&proj_path).unwrap();
    assert!(!raw_toml.contains("stock_transform"));
    let loaded3 = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert!(loaded3.setups[0].stock_transform.is_identity());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_setup_arrange_and_align_parts_and_json_and_errors() {
    let (dir, proj_path) = make_two_setup_temp_project("arrange_align");
    // Add a second part model to the project so we have 2 independent parts.
    let step_text = sample_multi_feature_bracket_step(false).unwrap();
    let step2_path = dir.join("bracket2.step");
    std::fs::write(&step2_path, step_text.as_bytes()).unwrap();
    let mut proj = ProjectDocument::load_from_path(&proj_path).unwrap();
    proj.models.push(ModelEntry {
        id: "part_2".to_string(),
        path: "bracket2.step".to_string(),
        sha256: compute_sha256_hex(step_text.as_bytes()),
        role: chip_project::ModelRole::Part,
        unit_override: None,
        transform: chip_cad::ModelTransform::IDENTITY,
    });
    proj.save_to_path(&proj_path).unwrap();

    // 1. Arrange parts in grid-xy with --json
    let code = run_setup_arrange_parts(SetupArrangePartsArgs {
        project: proj_path.clone(),
        setup: Some("setup_1".to_string()),
        mode: "grid-xy".to_string(),
        gap: 10.0,
        max_row_width: Some(50.0),
        ground_z: "zero".to_string(),
        parts: Vec::new(),
        output: None,
        json: true,
    })
    .unwrap();
    assert_eq!(code, CliExitCode::SUCCESS);

    let arranged = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(arranged.setups[0].part_placements.len(), 2);

    // 1b. Arrange parts in linear-y with --json
    let code_y = run_setup_arrange_parts(SetupArrangePartsArgs {
        project: proj_path.clone(),
        setup: Some("setup_1".to_string()),
        mode: "linear-y".to_string(),
        gap: 10.0,
        max_row_width: None,
        ground_z: "zero".to_string(),
        parts: Vec::new(),
        output: None,
        json: true,
    })
    .unwrap();
    assert_eq!(code_y, CliExitCode::SUCCESS);

    // 2. Align parts tops with --json
    let code_align = run_setup_align_parts(SetupAlignPartsArgs {
        project: proj_path.clone(),
        setup: Some("setup_1".to_string()),
        align: "tops".to_string(),
        reference: Some("part_1".to_string()),
        parts: vec!["part_1".to_string(), "part_2".to_string()],
        output: None,
        json: true,
    })
    .unwrap();
    assert_eq!(code_align, CliExitCode::SUCCESS);

    // 3. Invalid negative gap rejects cleanly
    let err_gap = run_setup_arrange_parts(SetupArrangePartsArgs {
        project: proj_path.clone(),
        setup: None,
        mode: "linear-x".to_string(),
        gap: -5.0,
        max_row_width: None,
        ground_z: "zero".to_string(),
        parts: Vec::new(),
        output: None,
        json: false,
    })
    .unwrap_err();
    assert!(err_gap.to_string().contains("gap_mm"));

    // 4. Unknown part selector in align-parts rejects cleanly
    let err_part = run_setup_align_parts(SetupAlignPartsArgs {
        project: proj_path.clone(),
        setup: None,
        align: "bottoms".to_string(),
        reference: None,
        parts: vec!["missing_part".to_string()],
        output: None,
        json: false,
    })
    .unwrap_err();
    assert!(err_part.to_string().contains("unknown part"));

    let _ = std::fs::remove_dir_all(&dir);
}
