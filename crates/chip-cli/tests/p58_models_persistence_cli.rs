#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use chip_cam::{
    FixedBoxZAlign, FixtureBody, FixtureKind, Operation, OperationKind, PartPatternSpec,
    PartSelector, RestMachiningMode, SetupPartPlacement, StockConfig,
};
use chip_cli::run_from_args;
use chip_fixtures::sample_sculpted_dome_stl_bytes;
use chip_math::ParamLength;
use chip_project::{
    GenerationScope, ModelEntry, ProjectDocument, ProjectSession, ToolpathCache,
    compute_operation_input_hash, load_project_part_cads,
};
use chip_sketch::{
    SketchEntity, SketchEntityEntry, SketchFontSource, SketchTextSpec, SvgImportOptions,
    import_svg_bytes,
};
use chip_tools::{CutterGeometry, Tool, ToolId, default_starter_tool_library};
use serde_json::Value;

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

fn fresh_temp_dir(label: &str) -> PathBuf {
    let n = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "chipcutter_p58_m3_{label}_{}_{}",
        std::process::id(),
        n
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

fn run_raw(args: &[&str]) -> chip_cli::CliRunOutput {
    let mut full = Vec::with_capacity(args.len() + 1);
    full.push("chipcutter");
    full.extend_from_slice(args);
    run_from_args(full)
}

fn run_ok(args: &[&str]) -> String {
    let out = run_raw(args);
    assert_eq!(
        out.exit_code,
        0,
        "command `chipcutter {}` failed (exit={}):\nSTDOUT:\n{}\nSTDERR:\n{}",
        args.join(" "),
        out.exit_code,
        out.stdout,
        out.stderr
    );
    out.stdout
}

fn run_json(args: &[&str]) -> Value {
    let stdout = run_ok(args);
    serde_json::from_str(&stdout).unwrap_or_else(|e| {
        panic!(
            "invalid JSON from `chipcutter {}`: {e}\nRAW:\n{stdout}",
            args.join(" ")
        )
    })
}

fn make_flat_tool(id: &str, tool_number: u32, dia: f64) -> Tool {
    let mut t = default_starter_tool_library()
        .tools
        .into_iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .expect("starter flat endmill");
    t.id = ToolId(id.to_string());
    t.tool_number = tool_number;
    t.length_offset_number = tool_number;
    t.diameter_offset_number = tool_number;
    t.name = format!("{dia:.1}mm Flat ({id})");
    if let CutterGeometry::FlatEndmill {
        diameter_mm,
        shank_diameter_mm,
        ..
    } = &mut t.geometry
    {
        *diameter_mm = dia;
        *shank_diameter_mm = dia;
    }
    t
}

#[test]
fn p58_project_new_machine_defaults_stock_alignment_and_rejections() {
    let dir = fresh_temp_dir("project_new");

    // 1. Rotary-capable machine defaults (`carvera`): default 3-axis setup gets `carvera` post &
    //    tools, and enabling rotary + syncing machine defaults applies `carvera_4axis` & chuck dims.
    let rotary_proj_path = dir.join("carvera_job.chip.toml");
    let rotary_json = run_json(&[
        "project",
        "new",
        rotary_proj_path.to_str().unwrap(),
        "--name",
        "Carvera Rotary Job",
        "--machine",
        "carvera",
        "--json",
    ]);
    assert_eq!(rotary_json["info"]["effective_machine_id"], "carvera");
    let rotary_doc = ProjectDocument::load_from_path(&rotary_proj_path).unwrap();
    assert_eq!(rotary_doc.machine_id.as_deref(), Some("carvera"));
    assert_eq!(rotary_doc.setups[0].post_profile, "carvera");
    assert!(
        !rotary_doc.tools.is_empty(),
        "Carvera starter tools must be embedded"
    );

    // Enabling 4th-axis rotary and syncing machine defaults applies 4-axis post & chuck defaults.
    run_json(&[
        "setup",
        "set-rotary",
        rotary_proj_path.to_str().unwrap(),
        "--mode",
        "indexed",
        "--axis",
        "x",
        "--json",
    ]);
    run_json(&[
        "project",
        "set-properties",
        rotary_proj_path.to_str().unwrap(),
        "--machine",
        "carvera",
        "--sync-setups",
        "--json",
    ]);
    let synced_rotary = ProjectDocument::load_from_path(&rotary_proj_path).unwrap();
    assert_eq!(synced_rotary.setups[0].post_profile, "carvera_4axis");
    assert!(
        (synced_rotary.setups[0].rotary.chuck_diameter.value_mm - 50.0).abs() < 1e-6,
        "expected Carvera rotary chuck diameter default (50 mm), got {}",
        synced_rotary.setups[0].rotary.chuck_diameter.value_mm
    );
    assert!(
        (synced_rotary.setups[0].rotary.chuck_length.value_mm - 20.0).abs() < 1e-6,
        "expected Carvera rotary chuck length default (20 mm), got {}",
        synced_rotary.setups[0].rotary.chuck_length.value_mm
    );

    // 2. 3-axis fixed-box stock dimensions honor default top-aligned Z policy (never CenterZ).
    let box_proj_path = dir.join("milo_box.chip.toml");
    let box_json = run_json(&[
        "project",
        "new",
        box_proj_path.to_str().unwrap(),
        "--name",
        "Milo Box Job",
        "--machine",
        "milo-1.5",
        "--stock-x",
        "110",
        "--stock-y",
        "75",
        "--stock-z",
        "18",
        "--json",
    ]);
    assert_eq!(box_json["info"]["effective_machine_id"], "milo-1.5");
    let box_doc = ProjectDocument::load_from_path(&box_proj_path).unwrap();
    match &box_doc.setups[0].stock {
        StockConfig::FixedBox {
            width_x,
            depth_y,
            height_z,
            z_align,
            ..
        } => {
            assert!((width_x.value_mm - 110.0).abs() < 1e-6);
            assert!((depth_y.value_mm - 75.0).abs() < 1e-6);
            assert!((height_z.value_mm - 18.0).abs() < 1e-6);
            assert_eq!(
                *z_align,
                FixedBoxZAlign::default(),
                "3D fixed-box stock must retain default Z alignment instead of forcing CenterZ"
            );
            assert_ne!(*z_align, FixedBoxZAlign::CenterZ);
        }
        other => panic!("expected FixedBox stock, got {other:?}"),
    }

    // 3. Blank project name rejected without writing output file.
    let blank_path = dir.join("blank_name.chip.toml");
    let blank_out = run_raw(&[
        "project",
        "new",
        blank_path.to_str().unwrap(),
        "--name",
        "   ",
    ]);
    assert_ne!(blank_out.exit_code, 0, "blank --name must fail");
    assert!(
        !blank_path.exists(),
        "rejected blank-name project must not be written"
    );

    // 4. Unknown machine rejected without writing output file.
    let unknown_machine_path = dir.join("unknown_machine.chip.toml");
    let unknown_out = run_raw(&[
        "project",
        "new",
        unknown_machine_path.to_str().unwrap(),
        "--name",
        "Bad Machine Job",
        "--machine",
        "nonexistent-cnc-9999",
    ]);
    assert_ne!(unknown_out.exit_code, 0, "unknown --machine must fail");
    assert!(
        !unknown_machine_path.exists(),
        "rejected unknown-machine project must not be written"
    );
}

#[test]
fn p58_project_add_model_collision_free_ids_after_deletion() {
    let dir = fresh_temp_dir("add_model_ids");
    let proj_path = dir.join("multi.chip.toml");
    let p = proj_path.to_str().unwrap();

    let stl_a = dir.join("part_a.stl");
    let stl_b = dir.join("part_b.stl");
    let stl_c = dir.join("part_c.stl");
    let stl_bytes = sample_sculpted_dome_stl_bytes();
    std::fs::write(&stl_a, &stl_bytes).unwrap();
    std::fs::write(&stl_b, &stl_bytes).unwrap();
    std::fs::write(&stl_c, &stl_bytes).unwrap();

    run_json(&["project", "new", p, "--name", "Multi Model", "--json"]);

    let added_1 = run_json(&["project", "add-model", p, stl_a.to_str().unwrap(), "--json"]);
    assert_eq!(added_1["id"], "model_1");

    let added_2 = run_json(&["project", "add-model", p, stl_b.to_str().unwrap(), "--json"]);
    assert_eq!(added_2["id"], "model_2");

    // Delete model_1, leaving [model_2] (len == 1). Next auto-allocated ID must NOT collide with model_2.
    run_json(&["project", "remove-model", p, "--id", "model_1", "--json"]);

    let added_3 = run_json(&["project", "add-model", p, stl_c.to_str().unwrap(), "--json"]);
    let third_id = added_3["id"].as_str().unwrap();
    assert_ne!(third_id, "model_2", "auto-allocated ID must not collide");
    assert_eq!(third_id, "model_3");

    let doc = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(doc.models.len(), 2);
    assert_eq!(doc.models[0].id, "model_2");
    assert_eq!(doc.models[1].id, "model_3");

    // Duplicate explicit --id is rejected without mutating the project.
    let before_text = std::fs::read_to_string(&proj_path).unwrap();
    let dup = run_raw(&[
        "project",
        "add-model",
        p,
        stl_a.to_str().unwrap(),
        "--id",
        "model_2",
    ]);
    assert_ne!(dup.exit_code, 0, "duplicate explicit --id must fail");
    assert_eq!(std::fs::read_to_string(&proj_path).unwrap(), before_text);
}

#[test]
fn p58_project_remove_model_prunes_placements_fixtures_and_patterns() {
    let dir = fresh_temp_dir("remove_model_prune");
    let proj_path = dir.join("referenced.chip.toml");
    let p = proj_path.to_str().unwrap();

    let stl_bytes = sample_sculpted_dome_stl_bytes();
    let part_path = dir.join("primary.stl");
    let aux_path = dir.join("aux_part.stl");
    std::fs::write(&part_path, &stl_bytes).unwrap();
    std::fs::write(&aux_path, &stl_bytes).unwrap();

    let mut doc = ProjectDocument::new("Remove Model Prune Test");
    doc.models.push(ModelEntry::new(
        "model_1",
        "primary.stl",
        chip_project::compute_sha256_hex(&stl_bytes),
    ));
    doc.models.push(ModelEntry::new(
        "aux_model",
        "aux_part.stl",
        chip_project::compute_sha256_hex(&stl_bytes),
    ));
    doc.setups[0].part_placements.push(SetupPartPlacement {
        model_id: "aux_model".to_string(),
        body_index: None,
        body_name_hint: None,
        instance_id: None,
        pattern_id: None,
        included: true,
        mirror_x: false,
        mirror_y: false,
        transform: Default::default(),
    });
    doc.setups[0].fixtures.push(FixtureBody {
        id: "fix_aux".to_string(),
        name: "Aux Imported Fixture".to_string(),
        enabled: true,
        clearance_margin: ParamLength::from_mm(2.0),
        allowed_overcut: ParamLength::from_mm(0.0),
        kind: FixtureKind::ImportedModel {
            model_id: "aux_model".to_string(),
            offset_wcs: [
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(0.0),
            ],
            rotate_deg: [0.0, 0.0, 0.0],
        },
        color_rgba: None,
    });
    doc.setups[0]
        .part_patterns
        .push(PartPatternSpec::Rectangular2D {
            pattern_id: "pat_aux".to_string(),
            source: PartSelector::whole_model("aux_model"),
            count_x: 2,
            count_y: 1,
            spacing_x_mm: 50.0,
            spacing_y_mm: 0.0,
            alternating_mirror_x: false,
        });
    doc.save_to_path(&proj_path).unwrap();

    let removed = run_json(&["project", "remove-model", p, "--id", "aux_model", "--json"]);
    assert_eq!(removed["removed_id"], "aux_model");
    assert_eq!(removed["remaining_models"], 1);

    let after = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(after.models.len(), 1);
    assert_eq!(after.models[0].id, "model_1");
    assert!(
        after.setups[0].part_placements.is_empty(),
        "part_placements referencing removed model must be pruned"
    );
    assert!(
        after.setups[0].fixtures.is_empty(),
        "FixtureKind::ImportedModel referencing removed model must be pruned"
    );
    assert!(
        after.setups[0].part_patterns.is_empty(),
        "part_patterns referencing removed model must be pruned"
    );

    // Removing an unknown model ID fails cleanly without modifying file.
    let before_err = std::fs::read_to_string(&proj_path).unwrap();
    let err_out = run_raw(&["project", "remove-model", p, "--id", "does_not_exist"]);
    assert_ne!(err_out.exit_code, 0);
    assert_eq!(std::fs::read_to_string(&proj_path).unwrap(), before_err);
}

#[test]
fn p58_project_save_cross_dir_normalization_and_sorted_tools() {
    let root = fresh_temp_dir("save_cross_dir");
    let dir_a = root.join("dir_a");
    let dir_b = root.join("dir_b");
    std::fs::create_dir_all(&dir_a).unwrap();
    std::fs::create_dir_all(&dir_b).unwrap();

    let model_file = dir_a.join("part.step");
    let vec_file = dir_a.join("logo.svg");
    let font_file = dir_a.join("custom.ttf");
    let svg_bytes = br#"<svg xmlns="http://www.w3.org/2000/svg" width="20mm" height="20mm"><rect x="0" y="0" width="20" height="20"/></svg>"#;
    std::fs::write(&model_file, b"ISO-10303-21;END-ISO-10303-21;").unwrap();
    std::fs::write(&vec_file, svg_bytes).unwrap();
    std::fs::write(&font_file, b"OTTO").unwrap();

    let mut doc = ProjectDocument::new("Cross Dir Save Test");
    doc.schema_version = 2;
    doc.models
        .push(ModelEntry::new("model_1", "part.step", "sha_part"));
    doc.models.push(ModelEntry::new(
        "model_builtin",
        "builtin://sample/machined-plate/machined_plate.step",
        "sha_builtin",
    ));
    let mut sk = import_svg_bytes(
        svg_bytes,
        &SvgImportOptions {
            sketch_id: "sketch_1".to_string(),
            setup_id: "setup_1".to_string(),
            source_path: Some("logo.svg".to_string()),
            ..SvgImportOptions::default()
        },
    )
    .unwrap()
    .sketch;
    sk.entities.push(SketchEntityEntry {
        id: "txt_1".to_string(),
        name: "Custom Font Title".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Text(SketchTextSpec {
            content: "CNC".to_string(),
            font: SketchFontSource::CustomFile {
                path: "custom.ttf".to_string(),
                sha256: "fontsha".to_string(),
                face_index: 0,
            },
            cap_height: ParamLength::from_mm(10.0),
            ..SketchTextSpec::default()
        }),
    });
    doc.sketches.push(sk);

    // Save then deliberately reverse the two `[[tools]]` sections in source TOML so `project save`
    // must sort them deterministically.
    doc.tools = vec![
        make_flat_tool("t_alpha", 1, 3.0),
        make_flat_tool("t_zeta", 5, 6.0),
    ];
    let src_path = dir_a.join("job.chip.toml");
    doc.save_to_path(&src_path).unwrap();
    let saved_src = std::fs::read_to_string(&src_path).unwrap();
    let tools_blocks: Vec<&str> = saved_src.split("[[tools]]").collect();
    assert_eq!(tools_blocks.len(), 3, "expected exactly 2 [[tools]] blocks");
    // Reverse order of the two tool blocks (keeping any trailing sections on block 2 cleanly).
    let (second_tool, trailing) = match tools_blocks[2].find("\n[[") {
        Some(pos) => (&tools_blocks[2][..pos], &tools_blocks[2][pos..]),
        None => (tools_blocks[2], ""),
    };
    let unsorted_toml = format!(
        "{}[[tools]]{}\n[[tools]]{}{}",
        tools_blocks[0], second_tool, tools_blocks[1], trailing
    );
    std::fs::write(&src_path, unsorted_toml).unwrap();
    let loaded_unsorted = ProjectDocument::load_from_path(&src_path).unwrap();
    assert_eq!(loaded_unsorted.tools[0].id.0, "t_zeta");
    assert_eq!(loaded_unsorted.tools[1].id.0, "t_alpha");

    let dest_path = dir_b.join("saved.chip.toml");
    let saved_json = run_json(&[
        "project",
        "save",
        src_path.to_str().unwrap(),
        "--output",
        dest_path.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        saved_json["schema_version"],
        ProjectDocument::CURRENT_SCHEMA_VERSION
    );

    let saved = ProjectDocument::load_from_path(&dest_path).unwrap();
    assert_eq!(saved.models[0].path, "../dir_a/part.step");
    assert_eq!(
        saved.models[1].path,
        "builtin://sample/machined-plate/machined_plate.step"
    );
    assert_eq!(
        saved.sketches[0].source_asset.as_ref().unwrap().path,
        "../dir_a/logo.svg"
    );
    match &saved.sketches[0].entities.last().unwrap().entity {
        SketchEntity::Text(txt) => match &txt.font {
            SketchFontSource::CustomFile { path, .. } => {
                assert_eq!(path, "../dir_a/custom.ttf");
            }
            other => panic!("expected CustomFile font, got {other:?}"),
        },
        other => panic!("expected Text entity, got {other:?}"),
    }
    assert_eq!(saved.tools[0].id.0, "t_alpha");
    assert_eq!(saved.tools[1].id.0, "t_zeta");
}

#[test]
fn p58_transform_model_invalid_rejection_and_valid_dirtying() {
    let dir = fresh_temp_dir("transform_model");
    let step_path = dir.join("facing.step");
    let proj_path = dir.join("facing.chip.toml");
    let p = proj_path.to_str().unwrap();

    run_ok(&[
        "generate-sample-step",
        step_path.to_str().unwrap(),
        "--tutorial",
        "01-facing",
        "--project-out",
        p,
    ]);

    let before_text = std::fs::read_to_string(&proj_path).unwrap();
    let before_doc = ProjectDocument::load_from_path(&proj_path).unwrap();
    let before_hash = compute_operation_input_hash(&before_doc, 0, 0, 1).unwrap();

    // Invalid zero scale rejected, file untouched.
    let bad_scale = run_raw(&["transform-model", p, "--scale", "0"]);
    assert_ne!(bad_scale.exit_code, 0, "zero scale must be rejected");
    assert_eq!(std::fs::read_to_string(&proj_path).unwrap(), before_text);

    // Invalid non-finite translation rejected, file untouched.
    let bad_nan = run_raw(&["transform-model", p, "--move-x", "NaN"]);
    assert_ne!(bad_nan.exit_code, 0, "NaN translation must be rejected");
    assert_eq!(std::fs::read_to_string(&proj_path).unwrap(), before_text);

    // Valid transform updates model transform and invalidates operation input hash.
    run_ok(&["transform-model", p, "--move-x", "12.5", "--move-y", "-4.0"]);
    let after_doc = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert!((after_doc.models[0].transform.translate_mm[0] - 12.5).abs() < 1e-6);
    assert!((after_doc.models[0].transform.translate_mm[1] - (-4.0)).abs() < 1e-6);
    let after_hash = compute_operation_input_hash(&after_doc, 0, 0, 1).unwrap();
    assert_ne!(
        before_hash, after_hash,
        "valid transform must change operation input hash"
    );
}

#[test]
fn p58_reload_step_compatible_rebind_and_strict_needs_repick_rejection() {
    let dir = fresh_temp_dir("reload_step");
    let v1_step = dir.join("part_v1.step");
    let v1_proj = dir.join("part_v1.chip.toml");
    let v2_step = dir.join("part_v2.step");

    run_ok(&[
        "generate-sample-step",
        v1_step.to_str().unwrap(),
        "--tutorial",
        "14-reload-v1",
        "--project-out",
        v1_proj.to_str().unwrap(),
    ]);
    run_ok(&[
        "generate-sample-step",
        v2_step.to_str().unwrap(),
        "--tutorial",
        "14-reload-v2",
    ]);

    // 1. Compatible reload (identical B-Rep geometry with modified trailing STEP comment -> new SHA).
    let v1_compat_step = dir.join("part_v1_compat.step");
    let mut compat_bytes = std::fs::read(&v1_step).unwrap();
    compat_bytes.extend_from_slice(b"\n/* compatible revision */\n");
    std::fs::write(&v1_compat_step, &compat_bytes).unwrap();
    let expected_compat_sha = chip_project::compute_sha256_hex(&compat_bytes);

    let compat_out_proj = dir.join("part_v1_rebound.chip.toml");
    let compat_json = run_json(&[
        "reload-step",
        v1_proj.to_str().unwrap(),
        "--step",
        v1_compat_step.to_str().unwrap(),
        "-o",
        compat_out_proj.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(compat_json["passed"], true);
    assert_eq!(compat_json["needs_repick_count"], 0);
    let rebound_doc = ProjectDocument::load_from_path(&compat_out_proj).unwrap();
    assert_eq!(rebound_doc.models[0].sha256, expected_compat_sha);

    // 2. Incompatible strict reload (without `--allow-needs-repick`): rejected and file unchanged.
    let v1_before_bytes = std::fs::read(&v1_proj).unwrap();
    let strict_out = run_raw(&[
        "reload-step",
        v1_proj.to_str().unwrap(),
        "--step",
        v2_step.to_str().unwrap(),
        "--json",
    ]);
    assert_ne!(
        strict_out.exit_code, 0,
        "strict reload with deleted bound features must exit non-zero"
    );
    let strict_json: Value = serde_json::from_str(&strict_out.stdout).expect("valid reload JSON");
    assert_eq!(strict_json["passed"], false);
    assert!(
        strict_json["needs_repick_count"].as_u64().unwrap_or(0) > 0,
        "expected needs_repick_count > 0 in strict reload report: {strict_json}"
    );
    assert_eq!(
        std::fs::read(&v1_proj).unwrap(),
        v1_before_bytes,
        "strict reload rejection must leave .chip.toml untouched on disk"
    );

    // 3. Re-running with `--allow-needs-repick` succeeds and writes updated project.
    let v2_proj = dir.join("part_v2.chip.toml");
    let allowed_json = run_json(&[
        "reload-step",
        v1_proj.to_str().unwrap(),
        "--step",
        v2_step.to_str().unwrap(),
        "-o",
        v2_proj.to_str().unwrap(),
        "--allow-needs-repick",
        "--json",
    ]);
    assert_eq!(allowed_json["passed"], true);
    let v2_doc = ProjectDocument::load_from_path(&v2_proj).unwrap();
    let expected_v2_sha = chip_project::compute_sha256_hex(&std::fs::read(&v2_step).unwrap());
    assert_eq!(v2_doc.models[0].sha256, expected_v2_sha);
}

#[test]
fn p58_generate_filtered_op_rest_dependency_and_unsuppressed_unrelated() {
    let dir = fresh_temp_dir("filtered_generate");
    let step_path = dir.join("adaptive_rest.step");
    let proj_path = dir.join("adaptive_rest.chip.toml");
    let cl_path = dir.join("rest_only.cl.json");
    let p = proj_path.to_str().unwrap();

    run_ok(&[
        "generate-sample-step",
        step_path.to_str().unwrap(),
        "--tutorial",
        "05-adaptive-rest",
        "--project-out",
        p,
    ]);

    // Add an independent unsuppressed Facing operation and locate the downstream Rest op.
    let mut doc = ProjectDocument::load_from_path(&proj_path).unwrap();
    let rough_idx = doc.setups[0]
        .operations
        .iter()
        .position(|op| {
            !matches!(
                op.passes.rest_machining.mode,
                RestMachiningMode::FromPrecedingOperations { .. }
            )
        })
        .expect("expected upstream roughing operation");
    let rest_idx = doc.setups[0]
        .operations
        .iter()
        .position(|op| {
            matches!(
                op.passes.rest_machining.mode,
                RestMachiningMode::FromPrecedingOperations { .. }
            )
        })
        .expect("expected downstream rest machining operation");
    let rough_id = doc.setups[0].operations[rough_idx].id.clone();
    let rest_id = doc.setups[0].operations[rest_idx].id.clone();

    let face_tool_id = doc.setups[0].operations[rough_idx]
        .tool_id
        .clone()
        .expect("roughing op has tool");
    let mut unrelated_face = Operation::new(
        "op_unrelated_face",
        "Unrelated Facing",
        OperationKind::Facing,
    );
    unrelated_face.tool_id = Some(face_tool_id);
    unrelated_face.suppressed = false;
    doc.setups[0].operations.push(unrelated_face);
    let face_idx = doc.setups[0].operations.len() - 1;
    doc.save_to_path(&proj_path).unwrap();

    // 1. CLI filtered generation targeting only the downstream Rest op.
    let gen_json = run_json(&[
        "generate",
        p,
        "--op",
        &rest_id,
        "--emit-cl",
        cl_path.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(gen_json["passed"], true);
    assert_eq!(gen_json["generated_count"], 1);
    let ops = gen_json["operations"].as_array().unwrap();
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0]["op_id"], rest_id);
    assert_eq!(ops[0]["status"], "ok");
    assert!(
        ops[0]["segment_count"].as_u64().unwrap_or(0) > 0,
        "targeted rest operation must produce segments"
    );

    let cl_json: Value = serde_json::from_str(&std::fs::read_to_string(&cl_path).unwrap()).unwrap();
    let cl_ops = cl_json["operations"].as_object().unwrap();
    let setup_id = ops[0]["setup_id"].as_str().unwrap();
    let rest_key = chip_project::reports::ClExportBundle::op_key(setup_id, &rest_id);
    let unrelated_key =
        chip_project::reports::ClExportBundle::op_key(setup_id, "op_unrelated_face");
    assert!(
        cl_ops.contains_key(&rest_key),
        "expected canonical CL key '{rest_key}', got {:?}",
        cl_ops.keys().collect::<Vec<_>>()
    );
    assert!(!cl_ops.contains_key(&unrelated_key));

    // 2. Verify via ProjectSession::generate_blocking_with_parts_filtered that upstream roughing
    //    dependency was computed, target rest op was computed, and unrelated op stayed unsuppressed
    //    and ungenerated (not in cache).
    let mut opened = ProjectSession::open_or_chipz(&proj_path).unwrap();
    let proj_dir = opened.dir.clone();
    let part_cads = load_project_part_cads(opened.session.doc(), proj_dir.as_deref()).unwrap();
    let scope = GenerationScope::from_filters(opened.session.doc(), None, Some(&rest_id)).unwrap();
    let mut cache = ToolpathCache::new(64);
    let batch = opened.session.generate_blocking_with_parts_filtered(
        &part_cads,
        proj_dir.as_deref(),
        &mut cache,
        1,
        &scope,
    );
    assert!(
        batch.errors.is_empty(),
        "filtered generation errors: {:?}",
        batch.errors
    );
    let rough_hash = compute_operation_input_hash(opened.session.doc(), 0, rough_idx, 1).unwrap();
    let rest_hash = compute_operation_input_hash(opened.session.doc(), 0, rest_idx, 1).unwrap();
    let face_hash = compute_operation_input_hash(opened.session.doc(), 0, face_idx, 1).unwrap();
    assert!(
        cache.get(&rough_id, rough_hash).is_some(),
        "required upstream roughing op must be generated"
    );
    assert!(
        cache.get(&rest_id, rest_hash).is_some(),
        "targeted downstream rest op must be generated"
    );
    assert!(
        cache.get("op_unrelated_face", face_hash).is_none(),
        "unrelated facing op must NOT be generated"
    );
    assert!(
        !opened.session.doc().setups[0].operations[face_idx].suppressed,
        "unrelated facing op must remain unsuppressed"
    );

    // 3. Unknown `--op` filter returns structured failure.
    let bad_op = run_raw(&["generate", p, "--op", "op_does_not_exist", "--json"]);
    assert_ne!(bad_op.exit_code, 0, "unknown --op must exit non-zero");
    let bad_json: Value = serde_json::from_str(&bad_op.stdout).expect("valid error JSON");
    assert_eq!(bad_json["passed"], false);
    assert_eq!(bad_json["errors"][0]["scope"], "Operation Filter");
}
