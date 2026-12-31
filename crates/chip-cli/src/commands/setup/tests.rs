#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_cam::{Setup, WorkOffsetSlot};
use chip_fixtures::sample_multi_feature_bracket_step;
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};

use std::path::PathBuf;

use chip_cam::{FixedBoxXyAlign, FixedBoxZAlign, Operation, OperationKind, StockConfig};
use chip_math::ParamLength;
use chip_project::compute_operation_input_hash;

use super::{
    SetupAddArgs, SetupAlignPartsArgs, SetupArrangePartsArgs, SetupDuplicateArgs,
    SetupNestSheetArgs, SetupPatternPartsArgs, SetupRemoveArgs, SetupRenameArgs,
    SetupSetModelPoseArgs, SetupSetPartPoseArgs, SetupSetPostArgs, SetupSetRotaryArgs,
    SetupSetStockArgs, SetupSetTargetBodiesArgs, SetupSetWcsArgs,
    inspect::build_setup_inspect_json, run_setup_add, run_setup_align_parts,
    run_setup_arrange_parts, run_setup_duplicate, run_setup_nest_sheet, run_setup_pattern_parts,
    run_setup_remove, run_setup_rename, run_setup_set_model_pose, run_setup_set_part_pose,
    run_setup_set_post, run_setup_set_rotary, run_setup_set_stock, run_setup_set_target_bodies,
    run_setup_set_wcs,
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

    let mut proj = ProjectDocument::new("CLI Part Pose Test");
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
fn setup_set_stock_orientation_placement_axis_angle_and_reset_roundtrip() {
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "chipcutter_m130_cli_{}_{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let proj_path = dir.join("job.chip.toml");

    let mut proj = ProjectDocument::new("CLI Stock Transform Test");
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

#[test]
fn cli_setup_pattern_parts_and_mirror_set_part_pose_roundtrip() {
    let (dir, proj_path) = make_two_setup_temp_project("pattern_parts");

    // 1. Rectangular 2x2 array via `setup pattern-parts`
    let code_rect = run_setup_pattern_parts(SetupPatternPartsArgs {
        project: proj_path.clone(),
        setup: Some("setup_1".to_string()),
        mode: Some("rect".to_string()),
        source_part: Some("part_1".to_string()),
        pattern_id: Some("arr_1".to_string()),
        count_x: Some(2),
        count_y: Some(2),
        spacing_x: Some(120.0),
        spacing_y: Some(90.0),
        alternating_mirror_x: false,
        count: None,
        center: None,
        radius: None,
        start_angle: None,
        sweep_deg: None,
        step_angle: None,
        rotate_instances: None,
        mirror_plane: None,
        offset: None,
        keep_original: None,
        clear: false,
        output: None,
        json: true,
    })
    .unwrap();
    assert_eq!(code_rect, CliExitCode::SUCCESS);

    let p1 = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(p1.setups[0].part_placements.len(), 4);
    assert_eq!(p1.setups[0].part_patterns.len(), 1);
    assert!(
        p1.setups[0]
            .part_placements
            .iter()
            .any(|pl| pl.instance_id.as_deref() == Some("arr_1_r1_c1"))
    );

    // 2. Toggle --mirror-x on derived instance via `#<instance_id>` selector!
    let code_mir = run_setup_set_part_pose(SetupSetPartPoseArgs {
        project: proj_path.clone(),
        part: "part_1#arr_1_r0_c1".to_string(),
        setup: Some("setup_1".to_string()),
        include: false,
        exclude: false,
        translate: None,
        rotate: None,
        rot_x: None,
        rot_y: None,
        rot_z: None,
        rot_axis: None,
        rot_angle: None,
        move_x: None,
        move_y: None,
        move_z: None,
        y_up_to_z_up: false,
        lay_flat_face: None,
        center_xy: false,
        drop_z0: false,
        align_top_z0: false,
        mirror_x: Some(true),
        mirror_y: None,
        reset: false,
        output: None,
        json: true,
    })
    .unwrap();
    assert_eq!(code_mir, CliExitCode::SUCCESS);
    let p2 = ProjectDocument::load_from_path(&proj_path).unwrap();
    let inst = p2.setups[0]
        .part_placements
        .iter()
        .find(|pl| pl.instance_id.as_deref() == Some("arr_1_r0_c1"))
        .unwrap();
    assert!(inst.mirror_x);
    assert!(!inst.mirror_y);

    // 3. Clear pattern back to source part
    let code_clear = run_setup_pattern_parts(SetupPatternPartsArgs {
        project: proj_path.clone(),
        setup: Some("setup_1".to_string()),
        mode: Some("clear".to_string()),
        source_part: None,
        pattern_id: Some("arr_1".to_string()),
        count_x: None,
        count_y: None,
        spacing_x: None,
        spacing_y: None,
        alternating_mirror_x: false,
        count: None,
        center: None,
        radius: None,
        start_angle: None,
        sweep_deg: None,
        step_angle: None,
        rotate_instances: None,
        mirror_plane: None,
        offset: None,
        keep_original: None,
        clear: true,
        output: None,
        json: true,
    })
    .unwrap();
    assert_eq!(code_clear, CliExitCode::SUCCESS);
    let p3 = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(p3.setups[0].part_placements.len(), 1);
    assert!(p3.setups[0].part_patterns.is_empty());

    // 4. Mirror pattern across YZ plane
    let code_mpat = run_setup_pattern_parts(SetupPatternPartsArgs {
        project: proj_path.clone(),
        setup: Some("setup_1".to_string()),
        mode: Some("mirror".to_string()),
        source_part: Some("part_1".to_string()),
        pattern_id: Some("mir_1".to_string()),
        count_x: None,
        count_y: None,
        spacing_x: None,
        spacing_y: None,
        alternating_mirror_x: false,
        count: None,
        center: None,
        radius: None,
        start_angle: None,
        sweep_deg: None,
        step_angle: None,
        rotate_instances: None,
        mirror_plane: Some("yz".to_string()),
        offset: Some(120.0),
        keep_original: Some(true),
        clear: false,
        output: None,
        json: true,
    })
    .unwrap();
    assert_eq!(code_mpat, CliExitCode::SUCCESS);
    let p4 = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(p4.setups[0].part_placements.len(), 2);
    assert!(p4.setups[0].part_placements[1].mirror_x);

    // 5. Reject invalid negative spacing without mutating project
    let err = run_setup_pattern_parts(SetupPatternPartsArgs {
        project: proj_path.clone(),
        setup: Some("setup_1".to_string()),
        mode: Some("rect".to_string()),
        source_part: Some("part_1".to_string()),
        pattern_id: Some("bad_rect".to_string()),
        count_x: Some(2),
        count_y: Some(2),
        spacing_x: Some(-10.0),
        spacing_y: Some(50.0),
        alternating_mirror_x: false,
        count: None,
        center: None,
        radius: None,
        start_angle: None,
        sweep_deg: None,
        step_angle: None,
        rotate_instances: None,
        mirror_plane: None,
        offset: None,
        keep_original: None,
        clear: false,
        output: None,
        json: false,
    })
    .unwrap_err();
    assert!(err.to_string().contains("spacing_x_mm"));
    let p5 = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(p5.setups[0].part_placements, p4.setups[0].part_placements);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_setup_nest_sheet_grain_overflow_and_validation() {
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "chipcutter_p47_m4_nest_cli_{}_{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let step_path = dir.join("plate.step");
    let step_bytes = chip_fixtures::sample_machined_plate_step().unwrap();
    std::fs::write(&step_path, step_bytes.as_bytes()).unwrap();

    let proj_path = dir.join("nest.chip.toml");
    let mut proj = ProjectDocument::new("P47-M4 CLI Nest Test");
    proj.models.push(chip_project::ModelEntry::new(
        "plate_1",
        step_path.display().to_string(),
        chip_project::compute_sha256_hex(step_bytes.as_bytes()),
    ));
    proj.save_to_path(&proj_path).unwrap();

    // 1. Nest 2 plates onto a 300x160 sheet with tool-diameter clearance & stock sync
    let code = run_setup_nest_sheet(SetupNestSheetArgs {
        project: proj_path.clone(),
        setup: Some("setup_1".to_string()),
        sheet_width: 300.0,
        sheet_height: 160.0,
        margin: 10.0,
        part_spacing: Some(7.0),
        tool_diameter: Some(6.0),
        grain: "orthogonal".to_string(),
        angle_step: None,
        allow_mirror: false,
        qty: vec!["plate_1=2".to_string()],
        sync_stock: true,
        output: None,
        json: true,
    })
    .unwrap();
    assert_eq!(code, CliExitCode::SUCCESS);

    let loaded = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(loaded.setups[0].part_placements.len(), 2);
    assert!(loaded.setups[0].sheet_nest.is_some());
    assert!(matches!(
        loaded.setups[0].stock,
        StockConfig::FixedBox { .. }
    ));

    // 2. Reject invalid non-positive sheet width cleanly without mutating saved project
    let err = run_setup_nest_sheet(SetupNestSheetArgs {
        project: proj_path.clone(),
        setup: Some("setup_1".to_string()),
        sheet_width: 0.0,
        sheet_height: 160.0,
        margin: 10.0,
        part_spacing: Some(7.0),
        tool_diameter: Some(6.0),
        grain: "locked".to_string(),
        angle_step: None,
        allow_mirror: false,
        qty: vec!["plate_1=2".to_string()],
        sync_stock: false,
        output: None,
        json: false,
    })
    .unwrap_err();
    assert!(err.to_string().contains("sheet_width_mm"));
    let loaded_after = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(
        loaded_after.setups[0].part_placements,
        loaded.setups[0].part_placements
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn setup_rename_duplicate_wcs_and_remove_carryover_unit() {
    let (dir, proj_path) = make_two_setup_temp_project("p53_m3_lifecycle");

    // Populate clean-baseline ops & carryover on setup_2 referencing setup_1
    let mut proj = ProjectDocument::load_from_path(&proj_path).unwrap();
    proj.setups[0].operations.push(Operation::new(
        "op_face_1",
        "Face Op 1",
        OperationKind::Facing,
    ));
    proj.setups[1].carryover_from_setup_id = Some("setup_1".to_string());
    proj.setups[1].operations.push(Operation::new(
        "op_face_2",
        "Face Op 2",
        OperationKind::Facing,
    ));
    proj.save_to_path(&proj_path).unwrap();

    let hash_before_rename =
        compute_operation_input_hash(&proj, 0, 0, 0).expect("op hash before rename");

    // 1. Valid `setup rename` trims name and preserves op cache hash (Clean status unchanged)
    let code = run_setup_rename(SetupRenameArgs {
        project: proj_path.clone(),
        setup: "setup_1".to_string(),
        name: "  Op 1 — Vise Datum  ".to_string(),
        output: None,
        json: true,
    })
    .unwrap();
    assert_eq!(code, CliExitCode::SUCCESS);
    let after_rename = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(after_rename.setups[0].name, "Op 1 — Vise Datum");
    let hash_after_rename =
        compute_operation_input_hash(&after_rename, 0, 0, 0).expect("op hash after rename");
    assert_eq!(
        hash_before_rename, hash_after_rename,
        "renaming a setup must not invalidate clean operation cache hashes"
    );

    // 2. Blank/whitespace `setup rename` fails cleanly without modifying the saved file
    let blank_err = run_setup_rename(SetupRenameArgs {
        project: proj_path.clone(),
        setup: "setup_1".to_string(),
        name: "   \t  ".to_string(),
        output: None,
        json: false,
    })
    .unwrap_err();
    assert!(
        blank_err.to_string().contains("empty"),
        "expected empty-name error, got: {blank_err}"
    );
    let unchanged = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(unchanged.setups[0].name, "Op 1 — Vise Datum");

    // 3. `setup duplicate` allocates the next unused WCS slot (G56, since G54 & G55 are taken)
    let dup_code = run_setup_duplicate(SetupDuplicateArgs {
        project: proj_path.clone(),
        setup: Some("setup_1".to_string()),
        name: Some("Op 1 Clone".to_string()),
        output: None,
        json: true,
    })
    .unwrap();
    assert_eq!(dup_code, CliExitCode::SUCCESS);
    let after_dup = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(after_dup.setups.len(), 3);
    assert_eq!(after_dup.setups[0].wcs_slot, WorkOffsetSlot::G54);
    assert_eq!(after_dup.setups[1].wcs_slot, WorkOffsetSlot::G56);
    assert_eq!(after_dup.setups[2].wcs_slot, WorkOffsetSlot::G55);

    // 4. `setup add` allocates G57 without colliding with existing slots
    let add_code = run_setup_add(SetupAddArgs {
        project: proj_path.clone(),
        name: Some("Op 4".to_string()),
        id: None,
        wcs_slot: None,
        post: None,
        post_file: None,
        output: None,
        json: true,
    })
    .unwrap();
    assert_eq!(add_code, CliExitCode::SUCCESS);
    let after_add = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(after_add.setups.len(), 4);
    assert_eq!(after_add.setups[3].wcs_slot, WorkOffsetSlot::G57);

    // 5. Removing upstream `setup_1` clears downstream carryover on `setup_2` and changes its hash
    let hash_s2_before_rm = compute_operation_input_hash(&after_add, 2, 0, 0)
        .expect("setup_2 op hash before upstream removal");
    let rm_code = run_setup_remove(SetupRemoveArgs {
        project: proj_path.clone(),
        setup: "setup_1".to_string(),
        output: None,
        json: true,
    })
    .unwrap();
    assert_eq!(rm_code, CliExitCode::SUCCESS);
    let after_rm = ProjectDocument::load_from_path(&proj_path).unwrap();
    let s2_idx = after_rm
        .setups
        .iter()
        .position(|s| s.id == "setup_2")
        .expect("setup_2 remains");
    assert_eq!(after_rm.setups[s2_idx].carryover_from_setup_id, None);
    let hash_s2_after_rm = compute_operation_input_hash(&after_rm, s2_idx, 0, 0)
        .expect("setup_2 op hash after upstream removal");
    assert_ne!(
        hash_s2_before_rm, hash_s2_after_rm,
        "clearing upstream carryover must invalidate downstream operation cache hashes"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn setup_config_validation_carryover_cycles_and_post_clean_preservation() {
    let (dir, proj_path) = make_two_setup_temp_project("p55_m3_d1");

    // Seed clean-baseline operations on both setups & link setup_2 carryover -> setup_1
    let mut proj = ProjectDocument::load_from_path(&proj_path).unwrap();
    proj.setups[0].operations.push(Operation::new(
        "op_s1_face",
        "Setup 1 Face",
        OperationKind::Facing,
    ));
    proj.setups[1].operations.push(Operation::new(
        "op_s2_face",
        "Setup 2 Face",
        OperationKind::Facing,
    ));
    proj.save_to_path(&proj_path).unwrap();

    // 1. `setup add --id ... --post ...` routes natively through ProjectCommand::AddSetup
    let add_ok = run_setup_add(SetupAddArgs {
        project: proj_path.clone(),
        name: Some("  Op 3 Custom  ".to_string()),
        id: Some("setup_custom".to_string()),
        wcs_slot: Some("g56".to_string()),
        post: Some("  linuxcnc  ".to_string()),
        post_file: None,
        output: None,
        json: true,
    })
    .unwrap();
    assert_eq!(add_ok, CliExitCode::SUCCESS);
    let after_add = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(after_add.setups.len(), 3);
    assert_eq!(after_add.setups[2].id, "setup_custom");
    assert_eq!(after_add.setups[2].name, "Op 3 Custom");
    assert_eq!(after_add.setups[2].post_profile, "linuxcnc");

    // Duplicate ID, blank ID, and blank post profile are rejected cleanly without mutating file
    for (id, post) in [
        (Some("setup_custom".to_string()), None),
        (Some("   ".to_string()), None),
        (Some("setup_unique".to_string()), Some("   ".to_string())),
    ] {
        let err = run_setup_add(SetupAddArgs {
            project: proj_path.clone(),
            name: Some("Bad Setup".to_string()),
            id,
            wcs_slot: None,
            post,
            post_file: None,
            output: None,
            json: false,
        });
        assert!(err.is_err(), "expected invalid setup add args to fail");
    }
    assert_eq!(
        ProjectDocument::load_from_path(&proj_path)
            .unwrap()
            .setups
            .len(),
        3
    );

    let blank_stock_args = |setup: &str| SetupSetStockArgs {
        project: proj_path.clone(),
        setup: Some(setup.to_string()),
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
        json: true,
    };

    // 2. Link setup_2 carryover -> setup_1, then reject self-carryover & transitive cycle!
    let mut link_s2 = blank_stock_args("setup_2");
    link_s2.carryover_from = Some("setup_1".to_string());
    assert_eq!(run_setup_set_stock(link_s2).unwrap(), CliExitCode::SUCCESS);

    let mut self_carry = blank_stock_args("setup_1");
    self_carry.carryover_from = Some("setup_1".to_string());
    assert!(
        run_setup_set_stock(self_carry).is_err(),
        "self-carryover must be rejected"
    );

    let mut cycle_carry = blank_stock_args("setup_1");
    cycle_carry.carryover_from = Some("setup_2".to_string());
    let cycle_err = run_setup_set_stock(cycle_carry).unwrap_err();
    assert!(
        cycle_err.to_string().contains("cycle"),
        "expected carryover cycle error, got: {cycle_err}"
    );

    // Negative stock offset is rejected cleanly
    let mut neg_stock = blank_stock_args("setup_1");
    neg_stock.side_x = Some("-2.0".to_string());
    assert!(
        run_setup_set_stock(neg_stock).is_err(),
        "negative stock side allowance must be rejected"
    );

    // 3. Stock / WCS / Rotary / TargetBodies edits on setup_1 invalidate carryover setup_2!
    let doc0 = ProjectDocument::load_from_path(&proj_path).unwrap();
    let s2_hash_0 = compute_operation_input_hash(&doc0, 1, 0, 0).unwrap();

    let mut grow_stock = blank_stock_args("setup_1");
    grow_stock.side_x = Some("6.0".to_string());
    assert_eq!(
        run_setup_set_stock(grow_stock).unwrap(),
        CliExitCode::SUCCESS
    );
    let doc1 = ProjectDocument::load_from_path(&proj_path).unwrap();
    let s2_hash_1 = compute_operation_input_hash(&doc1, 1, 0, 0).unwrap();
    assert_ne!(
        s2_hash_0, s2_hash_1,
        "upstream stock change must invalidate carryover setup_2"
    );

    // WCS edit on setup_1 invalidates carryover setup_2
    let wcs_ok = run_setup_set_wcs(SetupSetWcsArgs {
        project: proj_path.clone(),
        setup: Some("setup_1".to_string()),
        origin: Some("stock-box-point".to_string()),
        anchor: Some("top-center".to_string()),
        feature: None,
        fixture: None,
        pin: None,
        z_datum: None,
        emit_probe_macro: None,
        align: None,
        z_face: None,
        z_edge: None,
        x_face: None,
        x_edge: None,
        offset: Some("1.5,0,0".to_string()),
        flip_z: None,
        flip_x: None,
        clock_90: None,
        clock_deg: None,
        slot: None,
        output: None,
        json: true,
    })
    .unwrap();
    assert_eq!(wcs_ok, CliExitCode::SUCCESS);
    let doc2 = ProjectDocument::load_from_path(&proj_path).unwrap();
    let s2_hash_2 = compute_operation_input_hash(&doc2, 1, 0, 0).unwrap();
    assert_ne!(
        s2_hash_1, s2_hash_2,
        "upstream WCS change must invalidate carryover setup_2"
    );

    // Rotary edit rejects non-positive chuck diameter, succeeds on valid config, and invalidates setup_2
    let bad_rot = run_setup_set_rotary(SetupSetRotaryArgs {
        project: proj_path.clone(),
        setup: Some("setup_1".to_string()),
        mode: Some("indexed".to_string()),
        axis: Some("a".to_string()),
        direction: None,
        axis_letter: None,
        center_offset: None,
        chuck_diameter: Some("0".to_string()),
        chuck_length: None,
        chuck_side: None,
        clearance_radius: None,
        unwind: None,
        output: None,
        json: false,
    });
    assert!(
        bad_rot.is_err(),
        "zero rotary chuck diameter must be rejected"
    );

    let rot_ok = run_setup_set_rotary(SetupSetRotaryArgs {
        project: proj_path.clone(),
        setup: Some("setup_1".to_string()),
        mode: Some("indexed".to_string()),
        axis: Some("a".to_string()),
        direction: None,
        axis_letter: None,
        center_offset: None,
        chuck_diameter: Some("80".to_string()),
        chuck_length: Some("30".to_string()),
        chuck_side: Some("negative".to_string()),
        clearance_radius: Some("10".to_string()),
        unwind: None,
        output: None,
        json: true,
    })
    .unwrap();
    assert_eq!(rot_ok, CliExitCode::SUCCESS);
    let doc3 = ProjectDocument::load_from_path(&proj_path).unwrap();
    let s2_hash_3 = compute_operation_input_hash(&doc3, 1, 0, 0).unwrap();
    assert_ne!(
        s2_hash_2, s2_hash_3,
        "upstream rotary change must invalidate carryover setup_2"
    );

    // Target bodies canonicalizes (sorts & dedups) and invalidates carryover setup_2
    let tb_ok = run_setup_set_target_bodies(SetupSetTargetBodiesArgs {
        project: proj_path.clone(),
        setup: Some("setup_1".to_string()),
        bodies: "2,0,2".to_string(),
        output: None,
        json: true,
    })
    .unwrap();
    assert_eq!(tb_ok, CliExitCode::SUCCESS);
    let doc4 = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(
        doc4.setups[0].target_bodies,
        vec![chip_cad::BodyId(0), chip_cad::BodyId(2)]
    );
    let s2_hash_4 = compute_operation_input_hash(&doc4, 1, 0, 0).unwrap();
    assert_ne!(
        s2_hash_3, s2_hash_4,
        "upstream target-bodies change must invalidate carryover setup_2"
    );

    // 4. `setup set-post` rejects blank post profile and preserves Clean op cache hash on valid edit
    let bad_post = run_setup_set_post(SetupSetPostArgs {
        project: proj_path.clone(),
        setup: Some("setup_1".to_string()),
        post: Some("   ".to_string()),
        post_file: None,
        output: None,
        json: false,
    });
    assert!(bad_post.is_err(), "blank post profile must be rejected");

    let s1_hash_before_post = compute_operation_input_hash(&doc4, 0, 0, 0).unwrap();
    let post_ok = run_setup_set_post(SetupSetPostArgs {
        project: proj_path.clone(),
        setup: Some("setup_1".to_string()),
        post: Some("  haas_ngc  ".to_string()),
        post_file: None,
        output: None,
        json: true,
    })
    .unwrap();
    assert_eq!(post_ok, CliExitCode::SUCCESS);
    let doc5 = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(doc5.setups[0].post_profile, "haas_ngc");
    let s1_hash_after_post = compute_operation_input_hash(&doc5, 0, 0, 0).unwrap();
    assert_eq!(
        s1_hash_before_post, s1_hash_after_post,
        "changing post profile must preserve Clean operation cache hashes"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mirrored_part_pose_atomic_mirror_xy_clear_nest_and_rejections() {
    let (dir, proj_path) = make_two_setup_temp_project("p56_m3_d5");

    // Link setup_2 carryover -> setup_1 and add operations to verify transitive carryover dirtying
    let mut proj = ProjectDocument::load_from_path(&proj_path).unwrap();
    proj.setups[0].operations.push(Operation::new(
        "op_s1_face",
        "Setup 1 Face",
        OperationKind::Facing,
    ));
    proj.setups[1].carryover_from_setup_id = Some("setup_1".to_string());
    proj.setups[1].operations.push(Operation::new(
        "op_s2_face",
        "Setup 2 Face",
        OperationKind::Facing,
    ));
    proj.save_to_path(&proj_path).unwrap();

    // 1. `setup set-part-pose --mirror-x --mirror-y --center-xy --drop-z0` uses mirrored AABB & dirties carryover
    let s2_hash_before_pose = compute_operation_input_hash(&proj, 1, 0, 0).unwrap();
    let code_pose = run_setup_set_part_pose(SetupSetPartPoseArgs {
        project: proj_path.clone(),
        part: "part_1".to_string(),
        setup: Some("setup_1".to_string()),
        include: false,
        exclude: false,
        translate: None,
        rotate: None,
        rot_x: None,
        rot_y: None,
        rot_z: Some(30.0),
        rot_axis: None,
        rot_angle: None,
        move_x: None,
        move_y: None,
        move_z: None,
        y_up_to_z_up: false,
        lay_flat_face: None,
        center_xy: true,
        drop_z0: true,
        align_top_z0: false,
        mirror_x: Some(true),
        mirror_y: Some(true),
        reset: false,
        output: None,
        json: true,
    })
    .unwrap();
    assert_eq!(code_pose, CliExitCode::SUCCESS);

    let after_pose = ProjectDocument::load_from_path(&proj_path).unwrap();
    let pl = &after_pose.setups[0].part_placements[0];
    assert!(pl.mirror_x && pl.mirror_y);
    let part_cads = chip_project::load_project_part_cads(&after_pose, Some(&dir)).unwrap();
    let mirrored_aabb =
        pl.transform
            .posed_aabb_for_doc_mirrored(&part_cads["part_1"], &[], true, true);
    assert!(
        mirrored_aabb.center().x.abs() < 1e-4 && mirrored_aabb.center().y.abs() < 1e-4,
        "mirrored part must be centered on XY: {:?}",
        mirrored_aabb.center()
    );
    assert!(
        mirrored_aabb.min.z.abs() < 1e-4,
        "mirrored part bottom must rest on Z=0: {}",
        mirrored_aabb.min.z
    );
    let s2_hash_after_pose = compute_operation_input_hash(&after_pose, 1, 0, 0).unwrap();
    assert_ne!(
        s2_hash_before_pose, s2_hash_after_pose,
        "set-part-pose on setup_1 must invalidate carryover setup_2"
    );

    // 2. Negative-spacing rejection in `arrange-parts` leaves `.chip.toml` byte-for-byte unchanged
    let bytes_before_bad_arrange = std::fs::read(&proj_path).unwrap();
    let err_arr = run_setup_arrange_parts(SetupArrangePartsArgs {
        project: proj_path.clone(),
        setup: Some("setup_1".to_string()),
        mode: "linear-x".to_string(),
        gap: -3.0,
        max_row_width: None,
        ground_z: "zero".to_string(),
        parts: Vec::new(),
        output: None,
        json: false,
    })
    .unwrap_err();
    assert!(err_arr.to_string().contains("gap_mm"));
    assert_eq!(
        std::fs::read(&proj_path).unwrap(),
        bytes_before_bad_arrange,
        "rejected arrange-parts must leave .chip.toml byte-for-byte unchanged"
    );

    // 3. Atomic 4-quadrant `mirror-xy` pattern creates 3 patterns + 4 total placements
    let code_mxy = run_setup_pattern_parts(SetupPatternPartsArgs {
        project: proj_path.clone(),
        setup: Some("setup_1".to_string()),
        mode: Some("mirror-xy".to_string()),
        source_part: Some("part_1".to_string()),
        pattern_id: Some("quad".to_string()),
        count_x: None,
        count_y: None,
        spacing_x: None,
        spacing_y: None,
        alternating_mirror_x: false,
        count: None,
        center: None,
        radius: None,
        start_angle: None,
        sweep_deg: None,
        step_angle: None,
        rotate_instances: None,
        mirror_plane: None,
        offset: Some(80.0),
        keep_original: Some(true),
        clear: false,
        output: None,
        json: true,
    })
    .unwrap();
    assert_eq!(code_mxy, CliExitCode::SUCCESS);
    let after_mxy = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(after_mxy.setups[0].part_patterns.len(), 3);
    assert_eq!(after_mxy.setups[0].part_placements.len(), 4);

    // 4. `nest-sheet` oversized / tiny-sheet rejection leaves `.chip.toml` unchanged; valid nest + `--clear` clears `sheet_nest`!
    let code_nest = run_setup_nest_sheet(SetupNestSheetArgs {
        project: proj_path.clone(),
        setup: Some("setup_1".to_string()),
        sheet_width: 400.0,
        sheet_height: 300.0,
        margin: 10.0,
        part_spacing: Some(8.0),
        tool_diameter: Some(6.0),
        grain: "orthogonal".to_string(),
        angle_step: None,
        allow_mirror: false,
        qty: vec!["part_1=2".to_string()],
        sync_stock: true,
        output: None,
        json: true,
    })
    .unwrap();
    assert_eq!(code_nest, CliExitCode::SUCCESS);
    let after_nest = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert!(after_nest.setups[0].sheet_nest.is_some());

    // Invalid oversized margin / non-positive usable sheet rejects without modifying file
    let bytes_before_bad_nest = std::fs::read(&proj_path).unwrap();
    let err_nest = run_setup_nest_sheet(SetupNestSheetArgs {
        project: proj_path.clone(),
        setup: Some("setup_1".to_string()),
        sheet_width: 20.0,
        sheet_height: 20.0,
        margin: 15.0,
        part_spacing: Some(5.0),
        tool_diameter: None,
        grain: "locked".to_string(),
        angle_step: None,
        allow_mirror: false,
        qty: vec!["part_1=1".to_string()],
        sync_stock: false,
        output: None,
        json: false,
    })
    .unwrap_err();
    assert!(!err_nest.to_string().is_empty());
    assert_eq!(
        std::fs::read(&proj_path).unwrap(),
        bytes_before_bad_nest,
        "rejected nest-sheet must leave .chip.toml byte-for-byte unchanged"
    );

    // Clearing all patterns via `setup pattern-parts --clear` ALSO clears `setup.sheet_nest`!
    let code_clear = run_setup_pattern_parts(SetupPatternPartsArgs {
        project: proj_path.clone(),
        setup: Some("setup_1".to_string()),
        mode: Some("clear".to_string()),
        source_part: None,
        pattern_id: None,
        count_x: None,
        count_y: None,
        spacing_x: None,
        spacing_y: None,
        alternating_mirror_x: false,
        count: None,
        center: None,
        radius: None,
        start_angle: None,
        sweep_deg: None,
        step_angle: None,
        rotate_instances: None,
        mirror_plane: None,
        offset: None,
        keep_original: None,
        clear: true,
        output: None,
        json: true,
    })
    .unwrap();
    assert_eq!(code_clear, CliExitCode::SUCCESS);
    let after_clear = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert!(
        after_clear.setups[0].sheet_nest.is_none(),
        "clearing all patterns must clear setup.sheet_nest for cross-surface parity"
    );
    assert!(after_clear.setups[0].part_patterns.is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}
