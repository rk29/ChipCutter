#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use chip_cad::{MeshImportOptions, load_mesh_bytes};
use chip_cli::{commands::generate::ClExportBundle, run_from_args};
use chip_math::ParamLength;
use chip_project::ProjectDocument;
use serde_json::Value;

fn cli_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_chipcutter"))
}

struct TempTestDir(PathBuf);

impl TempTestDir {
    fn new(tag: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "chipcutter_m101_{tag}_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn generate_tutorial_project(dir: &Path, slug: &str) -> (PathBuf, PathBuf) {
    let step_path = dir.join(format!("{slug}.step"));
    let proj_path = dir.join(format!("{slug}.chip.toml"));
    let out = run_from_args([
        "chipcutter",
        "generate-sample-step",
        step_path.to_str().unwrap(),
        "--tutorial",
        slug,
        "--project-out",
        proj_path.to_str().unwrap(),
    ]);
    assert!(
        out.success(),
        "generate-sample-step --tutorial {slug} failed:\nstdout: {}\nstderr: {}",
        out.stdout,
        out.stderr
    );
    (step_path, proj_path)
}

#[test]
fn generate_command_emits_json_cl_bundle_filters_and_errors() {
    let tmp = TempTestDir::new("generate");
    let (_step, proj_path) = generate_tutorial_project(tmp.path(), "02-contour");
    let cl_path = tmp.path().join("cl_out/bundle.json");

    // 1. Full project generation with --emit-cl and --json
    let out = run_from_args([
        "chipcutter",
        "generate",
        proj_path.to_str().unwrap(),
        "--emit-cl",
        cl_path.to_str().unwrap(),
        "--json",
    ]);
    assert!(
        out.success(),
        "generate failed:\nstdout: {}\nstderr: {}",
        out.stdout,
        out.stderr
    );
    let rep: Value = serde_json::from_str(&out.stdout).expect("parse generate JSON");
    assert_eq!(rep["passed"], Value::Bool(true));
    assert!(rep["generated_count"].as_u64().unwrap() >= 1);
    assert_eq!(rep["error_count"].as_u64().unwrap(), 0);
    assert!(rep["total_est_time_sec"].as_f64().unwrap() > 0.0);
    let ops = rep["operations"].as_array().unwrap();
    assert!(!ops.is_empty());
    let first_op_id = ops[0]["op_id"].as_str().unwrap().to_string();
    let first_setup_id = ops[0]["setup_id"].as_str().unwrap().to_string();
    assert!(ops[0]["segment_count"].as_u64().unwrap() > 0);
    assert!(ops[0]["min_feed_mm_min"].as_f64().unwrap() > 0.0);

    // Verify CL-data JSON bundle deserializes cleanly into GeneratedToolpath under canonical key
    let cl_text = std::fs::read_to_string(&cl_path).expect("read CL bundle");
    let cl_bundle: ClExportBundle = serde_json::from_str(&cl_text).expect("parse ClExportBundle");
    assert_eq!(cl_bundle.schema_version, 1);
    let canonical_key = ClExportBundle::op_key(&first_setup_id, &first_op_id);
    assert!(
        cl_bundle.operations.contains_key(&canonical_key),
        "expected canonical CL key '{canonical_key}', got {:?}",
        cl_bundle.operations.keys().collect::<Vec<_>>()
    );
    let exported_tp = &cl_bundle
        .find_operation(&first_setup_id, &first_op_id)
        .expect("find_operation must resolve canonical key")
        .toolpath;
    assert!(!exported_tp.segments_wcs.is_empty());

    // 2. Targeted --setup and --op filter
    let out_filtered = run_from_args([
        "chipcutter",
        "generate",
        proj_path.to_str().unwrap(),
        "--setup",
        &first_setup_id,
        "--op",
        &first_op_id,
        "--json",
    ]);
    assert!(out_filtered.success(), "filtered generate failed");
    let rep_f: Value = serde_json::from_str(&out_filtered.stdout).unwrap();
    assert_eq!(rep_f["operations"].as_array().unwrap().len(), 1);
    assert_eq!(rep_f["operations"][0]["op_id"], Value::String(first_op_id));

    // 3. Unknown --op filter -> non-zero exit + structured JSON error
    let out_bad_filter = run_from_args([
        "chipcutter",
        "generate",
        proj_path.to_str().unwrap(),
        "--op",
        "nonexistent_op_xyz",
        "--json",
    ]);
    assert!(!out_bad_filter.success());
    let rep_err: Value = serde_json::from_str(&out_bad_filter.stdout).unwrap();
    assert_eq!(rep_err["passed"], Value::Bool(false));
    assert!(rep_err["error_count"].as_u64().unwrap() >= 1);

    // 4. Broken project op (missing tool) -> non-zero exit + structured JSON error
    let mut broken = ProjectDocument::load_from_path(&proj_path).unwrap();
    broken.setups[0].operations[0].tool_id = None;
    let broken_path = tmp.path().join("broken.chip.toml");
    broken.save_to_path(&broken_path).unwrap();
    let out_broken = run_from_args([
        "chipcutter",
        "generate",
        broken_path.to_str().unwrap(),
        "--json",
    ]);
    assert!(!out_broken.success());
    let rep_broken: Value = serde_json::from_str(&out_broken.stdout).unwrap();
    assert_eq!(rep_broken["passed"], Value::Bool(false));
    assert!(rep_broken["error_count"].as_u64().unwrap() >= 1);
}

#[test]
fn measure_command_lists_entities_measures_bores_and_planes() {
    let tmp = TempTestDir::new("measure");
    let step_path = tmp.path().join("torture.step");
    let out_gen = run_from_args([
        "chipcutter",
        "generate-sample-step",
        step_path.to_str().unwrap(),
        "--cam-torture",
    ]);
    assert!(out_gen.success());

    // 1. List entities
    let out_ent = run_from_args([
        "chipcutter",
        "measure",
        step_path.to_str().unwrap(),
        "--entities",
        "--json",
    ]);
    assert!(
        out_ent.success(),
        "measure --entities failed: {}",
        out_ent.stderr
    );
    let ent: Value = serde_json::from_str(&out_ent.stdout).unwrap();
    let holes = ent["logical_holes"].as_array().unwrap();
    assert!(
        holes.len() >= 2,
        "expected >= 2 logical holes in torture block"
    );
    let faces = ent["faces"].as_array().unwrap();

    // 2. Single bore measurement
    let bore_a = holes[0]["representative_face_id"]
        .as_u64()
        .unwrap()
        .to_string();
    let bore_b = holes[1]["representative_face_id"]
        .as_u64()
        .unwrap()
        .to_string();
    let out_single = run_from_args([
        "chipcutter",
        "measure",
        step_path.to_str().unwrap(),
        "--bore",
        &bore_a,
        "--json",
    ]);
    assert!(
        out_single.success(),
        "measure --bore failed: {}",
        out_single.stderr
    );
    let single: Value = serde_json::from_str(&out_single.stdout).unwrap();
    assert_eq!(single["measurement"]["kind"], "single_cylinder");
    assert!(single["measurement"]["diameter_mm"].as_f64().unwrap() > 1.0);
    assert!(single["measurement"]["depth_mm"].as_f64().unwrap() > 1.0);

    // 3. Pair bore measurement (pitch & wall thickness)
    let pair_bores = format!("{bore_a},{bore_b}");
    let out_bores = run_from_args([
        "chipcutter",
        "measure",
        step_path.to_str().unwrap(),
        "--bores",
        &pair_bores,
        "--json",
    ]);
    assert!(
        out_bores.success(),
        "measure --bores failed: {}",
        out_bores.stderr
    );
    let bores_val: Value = serde_json::from_str(&out_bores.stdout).unwrap();
    assert_eq!(bores_val["measurement"]["kind"], "cylinder_to_cylinder");
    assert!(
        bores_val["measurement"]["center_distance_xy_mm"]
            .as_f64()
            .unwrap()
            > 1.0
    );
    assert!(bores_val["measurement"]["parallel_axes"].as_bool().unwrap());

    // 4. Parallel & angled planar face measurements
    let planar_faces: Vec<&Value> = faces.iter().filter(|f| f["kind"] == "plane").collect();
    assert!(planar_faces.len() >= 4);

    // Find a parallel horizontal pair (both |nz| > 0.99, distinct Z)
    let horiz: Vec<&Value> = planar_faces
        .iter()
        .copied()
        .filter(|f| f["normal_or_axis_wcs"][2].as_f64().unwrap().abs() > 0.99)
        .collect();
    let p_a = horiz[0];
    let p_b = horiz
        .iter()
        .copied()
        .find(|f| {
            (f["centroid_wcs"][2].as_f64().unwrap() - p_a["centroid_wcs"][2].as_f64().unwrap())
                .abs()
                > 1.0
        })
        .expect("find parallel horizontal plane pair");
    let pair_par = format!(
        "{},{}",
        p_a["face_id"].as_u64().unwrap(),
        p_b["face_id"].as_u64().unwrap()
    );
    let out_par = run_from_args([
        "chipcutter",
        "measure",
        step_path.to_str().unwrap(),
        "--faces",
        &pair_par,
        "--json",
    ]);
    assert!(out_par.success());
    let par_val: Value = serde_json::from_str(&out_par.stdout).unwrap();
    assert_eq!(par_val["measurement"]["kind"], "parallel_planes");
    assert!(
        par_val["measurement"]["perpendicular_gap_mm"]
            .as_f64()
            .unwrap()
            > 1.0
    );

    // Find an orthogonal plane pair (horizontal vs vertical wall)
    let vert = planar_faces
        .iter()
        .copied()
        .find(|f| f["normal_or_axis_wcs"][2].as_f64().unwrap().abs() < 0.1)
        .expect("find vertical plane");
    let pair_ang = format!(
        "{},{}",
        p_a["face_id"].as_u64().unwrap(),
        vert["face_id"].as_u64().unwrap()
    );
    let out_ang = run_from_args([
        "chipcutter",
        "measure",
        step_path.to_str().unwrap(),
        "--faces",
        &pair_ang,
        "--json",
    ]);
    assert!(out_ang.success());
    let ang_val: Value = serde_json::from_str(&out_ang.stdout).unwrap();
    assert_eq!(ang_val["measurement"]["kind"], "angled_planes");
    assert!((ang_val["measurement"]["acute_angle_deg"].as_f64().unwrap() - 90.0).abs() < 0.1);

    // 5. --bore on a planar face must fail non-zero
    let planar_id = p_a["face_id"].as_u64().unwrap().to_string();
    let out_bad = run_from_args([
        "chipcutter",
        "measure",
        step_path.to_str().unwrap(),
        "--bore",
        &planar_id,
    ]);
    assert!(!out_bad.success());
}

#[test]
fn reach_command_reports_cutter_fit_and_stickout_issues() {
    let tmp = TempTestDir::new("reach");
    let step_path = tmp.path().join("torture.step");
    let proj_path = tmp.path().join("torture.chip.toml");
    let out_gen = run_from_args([
        "chipcutter",
        "generate-sample-step",
        step_path.to_str().unwrap(),
        "--cam-torture",
        "--project-out",
        proj_path.to_str().unwrap(),
    ]);
    assert!(out_gen.success());

    // Reach analysis by --tool T7 (large 38mm face mill -> blocked holes / tight corners!)
    let out_t7 = run_from_args([
        "chipcutter",
        "reach",
        proj_path.to_str().unwrap(),
        "--tool",
        "T7",
        "--json",
    ]);
    assert!(
        out_t7.success(),
        "reach --tool T7 failed: {}",
        out_t7.stderr
    );
    let rep: Value = serde_json::from_str(&out_t7.stdout).unwrap();
    assert!(rep["tool_diameter_mm"].as_f64().unwrap() > 20.0);
    assert!(
        rep["crimson_count"].as_u64().unwrap() + rep["amber_count"].as_u64().unwrap() > 0,
        "large face mill should report reach/fit issues on small holes/corners"
    );

    // Reach analysis by --op
    let proj = ProjectDocument::load_from_path(&proj_path).unwrap();
    let op_id = proj.setups[0].operations[1].id.clone();
    let out_op = run_from_args([
        "chipcutter",
        "reach",
        proj_path.to_str().unwrap(),
        "--op",
        &op_id,
        "--json",
    ]);
    assert!(out_op.success(), "reach --op failed: {}", out_op.stderr);
    let rep_op: Value = serde_json::from_str(&out_op.stdout).unwrap();
    assert!(rep_op["tool_diameter_mm"].as_f64().unwrap() > 0.0);
}

#[test]
fn advisor_check_strict_and_fix_reduces_findings() {
    let tmp = TempTestDir::new("advisor");
    let (_step, proj_path) = generate_tutorial_project(tmp.path(), "03-pocket");

    // Configure an intentionally aggressive cut on a low-power desktop machine (`carvera-air`)
    // so the advisor emits Critical findings with actionable MachinabilityFix suggestions.
    let mut proj = ProjectDocument::load_from_path(&proj_path).unwrap();
    proj.machine_id = Some("carvera-air".to_string());
    let op = &mut proj.setups[0].operations[0];
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(12.0);
    op.feed_overrides.spindle_rpm = Some(24_000.0);
    op.feed_overrides.cutting_feed_mm_min = Some(4_000.0);
    let agg_path = tmp.path().join("aggressive.chip.toml");
    proj.save_to_path(&agg_path).unwrap();

    // 1. advisor check --strict fails non-zero
    let out_check = run_from_args([
        "chipcutter",
        "advisor",
        "check",
        agg_path.to_str().unwrap(),
        "--machine",
        "carvera-air",
        "--strict",
        "--json",
    ]);
    assert!(
        !out_check.success(),
        "expected --strict failure on overloaded cut; stdout={}",
        out_check.stdout
    );
    let check_rep: Value = serde_json::from_str(&out_check.stdout).unwrap();
    let before_crit = check_rep["critical_count"].as_u64().unwrap();
    assert!(
        before_crit >= 1,
        "expected critical findings on aggressive cut"
    );

    // 2. advisor fix --all writes fixed project and reduces findings
    let fixed_path = tmp.path().join("fixed.chip.toml");
    let out_fix = run_from_args([
        "chipcutter",
        "advisor",
        "fix",
        agg_path.to_str().unwrap(),
        "--machine",
        "carvera-air",
        "--all",
        "-o",
        fixed_path.to_str().unwrap(),
        "--json",
    ]);
    assert!(out_fix.success(), "advisor fix failed: {}", out_fix.stderr);
    let fix_rep: Value = serde_json::from_str(&out_fix.stdout).unwrap();
    assert!(fix_rep["applied_count"].as_u64().unwrap() >= 1);
    assert!(fixed_path.is_file());
    let reloaded = ProjectDocument::load_from_path(&fixed_path).expect("reload fixed project");
    assert_eq!(reloaded.project_name, proj.project_name);
    assert!(
        fix_rep["after_critical_count"].as_u64().unwrap() <= before_crit,
        "fixing should not increase critical count"
    );
}

#[test]
fn posts_crud_config_dir_builtin_readonly_and_env_isolation() {
    let tmp = TempTestDir::new("posts");
    let cfg_dir = tmp.path().join("cfg");
    let cfg_str = cfg_dir.to_str().unwrap();

    // 1. Backward-compatible `list-posts` alias
    let alias_out = run_from_args(["chipcutter", "list-posts"]);
    assert!(alias_out.success());
    assert!(alias_out.stdout.contains("grbl\t"));
    assert!(alias_out.stdout.contains("linuxcnc\t"));

    // 2. `posts list --config-dir --json`
    let list_out = run_from_args([
        "chipcutter",
        "posts",
        "list",
        "--config-dir",
        cfg_str,
        "--json",
    ]);
    assert!(list_out.success());
    let posts: Vec<Value> = serde_json::from_str(&list_out.stdout).unwrap();
    assert!(posts.len() >= 8);
    assert!(
        posts
            .iter()
            .any(|p| p["id"] == "grbl" && p["is_builtin"] == true)
    );
    assert!(
        posts
            .iter()
            .any(|p| p["id"] == "carvera" && p["is_builtin"] == true)
    );
    assert!(
        posts
            .iter()
            .any(|p| p["id"] == "carvera_4axis" && p["is_builtin"] == true)
    );

    // 3. Built-in read-only enforcement on edit, delete, and clone-into-builtin
    for bad_argv in [
        vec![
            "chipcutter",
            "posts",
            "edit",
            "grbl",
            "--extension",
            "gcode",
            "--config-dir",
            cfg_str,
        ],
        vec![
            "chipcutter",
            "posts",
            "delete",
            "grbl",
            "--config-dir",
            cfg_str,
        ],
        vec![
            "chipcutter",
            "posts",
            "clone",
            "grbl",
            "linuxcnc",
            "--config-dir",
            cfg_str,
        ],
    ] {
        let res = run_from_args(bad_argv);
        assert!(!res.success(), "built-in mutation must fail");
        assert!(
            res.stderr.to_ascii_lowercase().contains("read-only"),
            "expected BuiltInReadOnly message, got: {}",
            res.stderr
        );
    }

    // 4. Clone -> Edit -> Inspect -> Export -> Delete -> Import lifecycle
    let clone_out = run_from_args([
        "chipcutter",
        "posts",
        "clone",
        "grbl",
        "my_grbl_shop",
        "--name",
        "Shop GRBL",
        "--config-dir",
        cfg_str,
        "--json",
    ]);
    assert!(
        clone_out.success(),
        "posts clone failed: {}",
        clone_out.stderr
    );

    let edit_out = run_from_args([
        "chipcutter",
        "posts",
        "edit",
        "my_grbl_shop",
        "--extension",
        "gcode",
        "--units",
        "in",
        "--comment-style",
        "semicolon",
        "--rapid-rate",
        "6500",
        "--config-dir",
        cfg_str,
        "--json",
    ]);
    assert!(edit_out.success(), "posts edit failed: {}", edit_out.stderr);

    let insp_out = run_from_args([
        "chipcutter",
        "posts",
        "inspect",
        "my_grbl_shop",
        "--config-dir",
        cfg_str,
        "--json",
    ]);
    assert!(insp_out.success());
    let insp: Value = serde_json::from_str(&insp_out.stdout).unwrap();
    assert_eq!(insp["id"], "my_grbl_shop");
    assert_eq!(insp["is_builtin"], false);
    assert_eq!(insp["extension"], "gcode");
    assert_eq!(insp["units"], "inch");
    assert_eq!(insp["comment_style"], "semicolon");
    assert!((insp["rapid_rate_mm_min"].as_f64().unwrap() - 6500.0).abs() < 1e-6);

    let export_path = tmp.path().join("exported.post.toml");
    let exp_out = run_from_args([
        "chipcutter",
        "posts",
        "export",
        "my_grbl_shop",
        "-o",
        export_path.to_str().unwrap(),
        "--config-dir",
        cfg_str,
        "--json",
    ]);
    assert!(exp_out.success());
    assert!(export_path.is_file());

    // Verify CHIPCUTTER_CONFIG_DIR env var in a real subprocess sees `my_grbl_shop`
    let env_list = Command::new(cli_bin())
        .env("CHIPCUTTER_CONFIG_DIR", &cfg_dir)
        .args(["posts", "list", "--json"])
        .output()
        .expect("run posts list with CHIPCUTTER_CONFIG_DIR");
    assert!(env_list.status.success());
    let env_posts: Vec<Value> = serde_json::from_slice(&env_list.stdout).unwrap();
    assert!(env_posts.iter().any(|p| p["id"] == "my_grbl_shop"));

    let del_out = run_from_args([
        "chipcutter",
        "posts",
        "delete",
        "my_grbl_shop",
        "--config-dir",
        cfg_str,
        "--json",
    ]);
    assert!(del_out.success());
    let insp_after_del = run_from_args([
        "chipcutter",
        "posts",
        "inspect",
        "my_grbl_shop",
        "--config-dir",
        cfg_str,
    ]);
    assert!(!insp_after_del.success());

    let imp_out = run_from_args([
        "chipcutter",
        "posts",
        "import",
        export_path.to_str().unwrap(),
        "--config-dir",
        cfg_str,
        "--json",
    ]);
    assert!(imp_out.success(), "posts import failed: {}", imp_out.stderr);
    let imp_val: Value = serde_json::from_str(&imp_out.stdout).unwrap();
    assert_eq!(imp_val["id"], "my_grbl_shop");
}

#[test]
fn machines_edit_delete_config_dir_and_builtin_readonly() {
    let tmp = TempTestDir::new("machines");
    let cfg_dir = tmp.path().join("cfg");
    let cfg_str = cfg_dir.to_str().unwrap();

    // 1. Built-in read-only guard on edit & delete
    for bad_argv in [
        vec![
            "chipcutter",
            "machines",
            "edit",
            "milo-1.5",
            "--max-rpm",
            "30000",
            "--config-dir",
            cfg_str,
        ],
        vec![
            "chipcutter",
            "machines",
            "delete",
            "milo-1.5",
            "--config-dir",
            cfg_str,
        ],
    ] {
        let res = run_from_args(bad_argv);
        assert!(!res.success(), "built-in machine mutation must fail");
        assert!(
            res.stderr.to_ascii_lowercase().contains("read-only"),
            "expected BuiltInReadOnly message, got: {}",
            res.stderr
        );
    }

    // 2. Clone -> Edit -> Inspect JSON -> Delete
    let clone_out = run_from_args([
        "chipcutter",
        "machines",
        "clone",
        "milo-1.5",
        "my-shop-milo",
        "--name",
        "Shop Milo",
        "--config-dir",
        cfg_str,
        "--json",
    ]);
    assert!(
        clone_out.success(),
        "machines clone failed: {}",
        clone_out.stderr
    );

    let edit_out = run_from_args([
        "chipcutter",
        "machines",
        "edit",
        "my-shop-milo",
        "--travel-x",
        "350",
        "--max-rpm",
        "28000",
        "--power-watts",
        "2200",
        "--config-dir",
        cfg_str,
        "--json",
    ]);
    assert!(
        edit_out.success(),
        "machines edit failed: {}",
        edit_out.stderr
    );

    let insp_out = run_from_args([
        "chipcutter",
        "machines",
        "inspect",
        "my-shop-milo",
        "--config-dir",
        cfg_str,
        "--json",
    ]);
    assert!(insp_out.success());
    let m: Value = serde_json::from_str(&insp_out.stdout).unwrap();
    assert_eq!(m["id"], "my-shop-milo");
    assert_eq!(m["is_builtin"], false);
    assert!((m["travel_mm"]["x_mm"].as_f64().unwrap() - 350.0).abs() < 1e-6);
    assert!((m["spindle"]["max_rpm"].as_f64().unwrap() - 28000.0).abs() < 1e-6);
    assert!((m["spindle"]["power_watts"].as_f64().unwrap() - 2200.0).abs() < 1e-6);

    let del_out = run_from_args([
        "chipcutter",
        "machines",
        "delete",
        "my-shop-milo",
        "--config-dir",
        cfg_str,
        "--json",
    ]);
    assert!(del_out.success());
    let list_out = run_from_args([
        "chipcutter",
        "machines",
        "list",
        "--config-dir",
        cfg_str,
        "--json",
    ]);
    assert!(list_out.success());
    let list: Vec<Value> = serde_json::from_str(&list_out.stdout).unwrap();
    assert!(!list.iter().any(|item| item["id"] == "my-shop-milo"));
}

#[test]
fn tools_calc_match_preset_and_materials() {
    let tmp = TempTestDir::new("tools");
    let (_step, proj_path) = generate_tutorial_project(tmp.path(), "01-facing");

    // 1. tools materials --json
    let mat_out = run_from_args(["chipcutter", "tools", "materials", "--json"]);
    assert!(mat_out.success());
    let mats: Vec<Value> = serde_json::from_str(&mat_out.stdout).unwrap();
    assert_eq!(mats.len(), 13);
    assert!(mats.iter().any(|m| m["id"] == "aluminum-6063-t5"));
    assert!(mats.iter().any(|m| m["id"] == "epoxy-tooling-board"));
    assert!(mats.iter().any(|m| m["id"] == "machinable-wax"));

    // 2. tools calc forward (SFM + chipload + radial chip thinning)
    let calc_out = run_from_args([
        "chipcutter",
        "tools",
        "calc",
        "--diameter",
        "6.0",
        "--flutes",
        "3",
        "--sfm",
        "200",
        "--chipload",
        "0.04",
        "--ae",
        "0.6",
        "--max-thinning-mult",
        "2.5",
        "--json",
    ]);
    assert!(calc_out.success(), "tools calc failed: {}", calc_out.stderr);
    let c: Value = serde_json::from_str(&calc_out.stdout).unwrap();
    let expected_rpm = (200.0 * 1000.0) / (std::f64::consts::PI * 6.0);
    assert!((c["spindle_rpm"].as_f64().unwrap() - expected_rpm).abs() < 1e-3);
    let expected_feed = expected_rpm * 3.0 * 0.04;
    assert!((c["cutting_feed_mm_min"].as_f64().unwrap() - expected_feed).abs() < 1e-3);
    assert_eq!(c["radial_thinning"]["thinning_active"], Value::Bool(true));
    assert!(
        c["radial_thinning"]["compensated_feed_mm_min"]
            .as_f64()
            .unwrap()
            > expected_feed * 1.5
    );

    // 3. tools calc reverse (RPM + feed -> chipload)
    let rev_out = run_from_args([
        "chipcutter",
        "tools",
        "calc",
        "--diameter",
        "6.0",
        "--flutes",
        "3",
        "--rpm",
        "10000",
        "--feed",
        "1200",
        "--json",
    ]);
    assert!(rev_out.success());
    let r: Value = serde_json::from_str(&rev_out.stdout).unwrap();
    assert!((r["chipload_mm_tooth"].as_f64().unwrap() - 0.04).abs() < 1e-9);

    // 4. tools match-preset
    let proj_tools = ProjectDocument::load_from_path(&proj_path).unwrap().tools;
    let first_tool_id = proj_tools[0].id.0.clone();
    let mp_out = run_from_args([
        "chipcutter",
        "tools",
        "match-preset",
        "--project",
        proj_path.to_str().unwrap(),
        "--tool",
        &first_tool_id,
        "--material",
        "aluminum-6063-t5",
        "--json",
    ]);
    assert!(
        mp_out.success(),
        "tools match-preset failed: {}",
        mp_out.stderr
    );
    let mp: Value = serde_json::from_str(&mp_out.stdout).unwrap();
    assert_eq!(mp["resolved_material_id"], "aluminum-6063-t5");
    assert_eq!(mp["exact_builtin_material"], Value::Bool(true));
    assert!(mp["matched_preset"].is_object());
}

#[test]
fn simulate_extensions_smooth_stl_ray_tabs_and_initial_stock_from_part() {
    let tmp = TempTestDir::new("simulate_ext");

    // 1. 02-contour tutorial (has holding tabs!) -> test --setup, --smooth-preview, --export-stock-stl, --probe-ray, --verify-tabs
    let (_step_c, proj_c) = generate_tutorial_project(tmp.path(), "02-contour");
    let stl_out = tmp.path().join("stock_out.stl");
    let sim_out = run_from_args([
        "chipcutter",
        "simulate",
        proj_c.to_str().unwrap(),
        "--setup",
        "0",
        "--engine",
        "tri-dexel",
        "--backend",
        "cpu",
        "--smooth-preview",
        "--export-stock-stl",
        stl_out.to_str().unwrap(),
        "--probe-ray",
        "30,20,-50,0,0,1",
        "--verify-tabs",
        "--json",
    ]);
    assert!(
        sim_out.success(),
        "simulate extensions failed:\nstdout: {}\nstderr: {}",
        sim_out.stdout,
        sim_out.stderr
    );
    let sim_val: Value = serde_json::from_str(&sim_out.stdout).unwrap();
    assert_eq!(sim_val["passed"], Value::Bool(true));
    let s0 = &sim_val["setups"][0];

    // Smooth preview & metrology invariance
    let sp = &s0["smooth_preview"];
    assert_eq!(sp["metrology_invariant"], Value::Bool(true));
    assert!(sp["volume_delta_mm3"].as_f64().unwrap() <= 1e-9);
    assert!(sp["raw_triangle_count"].as_u64().unwrap() > 0);
    assert!(sp["smoothed_triangle_count"].as_u64().unwrap() > 0);

    // Exported binary STL is valid & readable
    assert!(stl_out.is_file());
    let stl_bytes = std::fs::read(&stl_out).unwrap();
    let parsed_stl = load_mesh_bytes("stock_out.stl", &stl_bytes, &MeshImportOptions::default())
        .expect("parse exported stock STL");
    assert!(parsed_stl.diagnostics.valid_triangle_count > 0);

    // Ray probe returned solid span(s)
    let probes = s0["ray_probes"].as_array().unwrap();
    assert_eq!(probes.len(), 1);
    assert_eq!(probes[0]["hit"], Value::Bool(true));
    assert!(probes[0]["span_count"].as_u64().unwrap() >= 1);

    // Holding tabs verified intact
    let tv = &s0["tab_verification"];
    assert_eq!(tv["passed"], Value::Bool(true));
    assert!(tv["total_tabs"].as_u64().unwrap() >= 1);
    assert_eq!(tv["failed_tabs"].as_u64().unwrap(), 0);

    // 2. --initial-stock-from-part on 21-deburr-boss
    let (_step_d, proj_d) = generate_tutorial_project(tmp.path(), "21-deburr-boss");
    let sim_part = run_from_args([
        "chipcutter",
        "simulate",
        proj_d.to_str().unwrap(),
        "--backend",
        "cpu",
        "--initial-stock-from-part",
        "--json",
    ]);
    assert!(
        sim_part.success(),
        "simulate --initial-stock-from-part failed:\nstdout: {}\nstderr: {}",
        sim_part.stdout,
        sim_part.stderr
    );
    let sp_val: Value = serde_json::from_str(&sim_part.stdout).unwrap();
    assert_eq!(sp_val["passed"], Value::Bool(true));
    assert_eq!(sp_val["setups"][0]["stock_kind"], "tri_dexel");
    assert!(
        sp_val["setups"][0]["initial_stock_volume_mm3"]
            .as_f64()
            .unwrap()
            > 0.0
    );
}

#[test]
fn inspect_and_reload_step_emit_structured_json() {
    let tmp = TempTestDir::new("inspect_reload");
    let (step_path, proj_path) = generate_tutorial_project(tmp.path(), "14-reload-v1");

    // 1. inspect --json on STEP
    let insp_out = run_from_args([
        "chipcutter",
        "inspect",
        step_path.to_str().unwrap(),
        "--json",
    ]);
    assert!(
        insp_out.success(),
        "inspect --json failed: {}",
        insp_out.stderr
    );
    let insp: Value = serde_json::from_str(&insp_out.stdout).unwrap();
    assert_eq!(insp["kind"], "step");
    assert!(insp["face_count"].as_u64().unwrap() > 0);
    assert!(insp["edge_count"].as_u64().unwrap() > 0);
    assert!(
        insp["bounds_mm"]["z_max_mm"].as_f64().unwrap()
            > insp["bounds_mm"]["z_min_mm"].as_f64().unwrap()
    );

    // 2. reload-step --json
    let out_proj = tmp.path().join("reloaded.chip.toml");
    let rel_out = run_from_args([
        "chipcutter",
        "reload-step",
        proj_path.to_str().unwrap(),
        "--step",
        step_path.to_str().unwrap(),
        "-o",
        out_proj.to_str().unwrap(),
        "--json",
    ]);
    assert!(
        rel_out.success(),
        "reload-step --json failed: {}",
        rel_out.stderr
    );
    let rel: Value = serde_json::from_str(&rel_out.stdout).unwrap();
    assert_eq!(rel["passed"], Value::Bool(true));
    assert!(rel["rebound_dirty_count"].as_u64().unwrap() >= 1);
    assert_eq!(rel["needs_repick_count"].as_u64().unwrap(), 0);
    assert!(!rel["operation_outcomes"].as_array().unwrap().is_empty());
}

#[test]
fn inspect_segmented_stl_exposes_25d_features_text_and_json() {
    use chip_cad::encode_binary_stl;
    use chip_math::DVec3;
    use std::f64::consts::TAU;

    let tmp = TempTestDir::new("inspect_stl_25d");
    let stl_path = tmp.path().join("prismatic_plate.stl");

    let push_quad = |tris: &mut Vec<[DVec3; 3]>, a: DVec3, b: DVec3, c: DVec3, d: DVec3| {
        tris.push([a, b, c]);
        tris.push([a, c, d]);
    };
    let mut tris: Vec<[DVec3; 3]> = Vec::new();
    let n = 48usize;
    let q = n / 4;
    let push_ring = |tris: &mut Vec<[DVec3; 3]>,
                     x0: f64,
                     x1: f64,
                     y0: f64,
                     y1: f64,
                     z: f64,
                     cx: f64,
                     cy: f64,
                     r: f64,
                     up: bool| {
        let ring: Vec<DVec3> = (0..n)
            .map(|i| {
                let th = (i as f64) * TAU / (n as f64);
                DVec3::new(cx + r * th.cos(), cy + r * th.sin(), z)
            })
            .collect();
        let corners = [
            DVec3::new(x1, y1, z),
            DVec3::new(x0, y1, z),
            DVec3::new(x0, y0, z),
            DVec3::new(x1, y0, z),
        ];
        for qi in 0..4 {
            let corner = corners[qi];
            let next_c = corners[(qi + 1) % 4];
            let s0 = qi * q;
            for step in 0..q {
                let (a, b, c) = (corner, ring[(s0 + step + 1) % n], ring[s0 + step]);
                tris.push(if up { [a, b, c] } else { [a, c, b] });
            }
            let (a, b, c) = (corner, next_c, ring[(s0 + q) % n]);
            tris.push(if up { [a, b, c] } else { [a, c, b] });
        }
    };
    let push_cyl =
        |tris: &mut Vec<[DVec3; 3]>, cx: f64, cy: f64, r: f64, zb: f64, zt: f64, internal: bool| {
            for i in 0..n {
                let t0 = (i as f64) * TAU / (n as f64);
                let t1 = ((i + 1) % n) as f64 * TAU / (n as f64);
                let b0 = DVec3::new(cx + r * t0.cos(), cy + r * t0.sin(), zb);
                let b1 = DVec3::new(cx + r * t1.cos(), cy + r * t1.sin(), zb);
                let u0 = DVec3::new(cx + r * t0.cos(), cy + r * t0.sin(), zt);
                let u1 = DVec3::new(cx + r * t1.cos(), cy + r * t1.sin(), zt);
                if internal {
                    push_quad(tris, b0, u0, u1, b1);
                } else {
                    push_quad(tris, b0, b1, u1, u0);
                }
            }
        };

    // Left cell [0..40] x [0..40]: 10mm through hole at (20, 20)
    push_ring(&mut tris, 0.0, 40.0, 0.0, 40.0, 16.0, 20.0, 20.0, 5.0, true);
    push_ring(&mut tris, 0.0, 40.0, 0.0, 40.0, 0.0, 20.0, 20.0, 5.0, false);
    push_cyl(&mut tris, 20.0, 20.0, 5.0, 0.0, 16.0, true);

    // Right cell [40..80] x [0..40]: 18mm external boss at (60, 20) rising to Z=24
    push_ring(
        &mut tris, 40.0, 80.0, 0.0, 40.0, 16.0, 60.0, 20.0, 9.0, true,
    );
    push_cyl(&mut tris, 60.0, 20.0, 9.0, 16.0, 24.0, false);
    let cap_c = DVec3::new(60.0, 20.0, 24.0);
    for i in 0..n {
        let t0 = (i as f64) * TAU / (n as f64);
        let t1 = ((i + 1) % n) as f64 * TAU / (n as f64);
        tris.push([
            cap_c,
            DVec3::new(60.0 + 9.0 * t0.cos(), 20.0 + 9.0 * t0.sin(), 24.0),
            DVec3::new(60.0 + 9.0 * t1.cos(), 20.0 + 9.0 * t1.sin(), 24.0),
        ]);
    }
    push_quad(
        &mut tris,
        DVec3::new(40.0, 0.0, 0.0),
        DVec3::new(40.0, 40.0, 0.0),
        DVec3::new(80.0, 40.0, 0.0),
        DVec3::new(80.0, 0.0, 0.0),
    );
    for (xa, xb) in [(0.0, 40.0), (40.0, 80.0)] {
        push_quad(
            &mut tris,
            DVec3::new(xa, 0.0, 0.0),
            DVec3::new(xb, 0.0, 0.0),
            DVec3::new(xb, 0.0, 16.0),
            DVec3::new(xa, 0.0, 16.0),
        );
    }
    for (xa, xb) in [(80.0, 40.0), (40.0, 0.0)] {
        push_quad(
            &mut tris,
            DVec3::new(xa, 40.0, 0.0),
            DVec3::new(xb, 40.0, 0.0),
            DVec3::new(xb, 40.0, 16.0),
            DVec3::new(xa, 40.0, 16.0),
        );
    }
    push_quad(
        &mut tris,
        DVec3::new(0.0, 40.0, 0.0),
        DVec3::new(0.0, 0.0, 0.0),
        DVec3::new(0.0, 0.0, 16.0),
        DVec3::new(0.0, 40.0, 16.0),
    );
    push_quad(
        &mut tris,
        DVec3::new(80.0, 0.0, 0.0),
        DVec3::new(80.0, 40.0, 0.0),
        DVec3::new(80.0, 40.0, 16.0),
        DVec3::new(80.0, 0.0, 16.0),
    );
    std::fs::write(&stl_path, encode_binary_stl("prismatic_plate", &tris)).unwrap();

    // 1. JSON mode
    let out_json = run_from_args([
        "chipcutter",
        "inspect",
        stl_path.to_str().unwrap(),
        "--json",
    ]);
    assert!(
        out_json.success(),
        "inspect --json failed: {}",
        out_json.stderr
    );
    let j: Value = serde_json::from_str(&out_json.stdout).unwrap();
    assert_eq!(j["kind"], "mesh");
    assert_eq!(j["is_watertight"], Value::Bool(true));
    assert!(j["face_count"].as_u64().unwrap() >= 8);
    assert!(j["planar_faces"].as_u64().unwrap() >= 6);
    assert!(j["horizontal_planar_faces"].as_u64().unwrap() >= 3);
    assert_eq!(j["internal_hole_faces"].as_u64().unwrap(), 1);
    assert_eq!(j["logical_hole_count"].as_u64().unwrap(), 1);
    assert_eq!(j["external_cylinder_faces"].as_u64().unwrap(), 1);
    assert!(j["edge_count"].as_u64().unwrap() >= 12);
    assert!(j["arc_edges"].as_u64().unwrap() >= 2);
    let hole_d = j["internal_holes"][0]["diameter_mm"].as_f64().unwrap();
    assert!((hole_d - 10.0).abs() < 0.05, "hole_d={hole_d}");
    let boss_d = j["external_cylinders"][0]["diameter_mm"].as_f64().unwrap();
    assert!((boss_d - 18.0).abs() < 0.05, "boss_d={boss_d}");

    // 2. Human-readable text mode
    let out_txt = run_from_args(["chipcutter", "inspect", stl_path.to_str().unwrap()]);
    assert!(out_txt.success(), "inspect text failed: {}", out_txt.stderr);
    assert!(
        out_txt.stdout.contains("2.5D Faces"),
        "stdout: {}",
        out_txt.stdout
    );
    assert!(
        out_txt.stdout.contains("Internal Holes:"),
        "stdout: {}",
        out_txt.stdout
    );
    assert!(
        out_txt.stdout.contains("External Bosses:"),
        "stdout: {}",
        out_txt.stdout
    );
    assert!(
        out_txt.stdout.contains("10.000 mm"),
        "stdout: {}",
        out_txt.stdout
    );
    assert!(
        out_txt.stdout.contains("18.000 mm"),
        "stdout: {}",
        out_txt.stdout
    );
}
