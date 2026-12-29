#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use chip_cli::run_from_args;
use chip_fixtures::sample_sculpted_dome_stl_bytes;
use chip_project::{ProjectDocument, compute_operation_input_hash};
use serde_json::Value;

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

fn fresh_temp_dir(label: &str) -> PathBuf {
    let n = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "chipcutter_m102_{label}_{}_{}",
        std::process::id(),
        n
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

fn run_ok(args: &[&str]) -> String {
    let mut full = Vec::with_capacity(args.len() + 1);
    full.push("chipcutter");
    full.extend_from_slice(args);
    let out = run_from_args(full);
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

#[test]
fn m102_pure_2d_full_authoring_generate_simulate_and_build() {
    let dir = fresh_temp_dir("pure2d_e2e");
    let proj_path = dir.join("plaque.chip.toml");
    let p = proj_path.to_str().unwrap();

    // 1. project new (--pure-2d + stock + machine + material)
    let created = run_json(&[
        "project",
        "new",
        p,
        "--name",
        "CLI Plaque",
        "--units",
        "mm",
        "--machine",
        "milo-1.5",
        "--material",
        "aluminum-6061-t6",
        "--pure-2d",
        "--stock-x",
        "120",
        "--stock-y",
        "80",
        "--stock-z",
        "10",
        "--json",
    ]);
    assert_eq!(created["info"]["schema_version"], 3);
    assert_eq!(created["info"]["effective_machine_id"], "milo-1.5");
    assert_eq!(created["info"]["workpiece_material_id"], "aluminum-6061-t6");
    assert_eq!(created["info"]["pure_2d"], true);

    // 2. project info & setup inspect
    let info = run_json(&["project", "info", p, "--json"]);
    assert_eq!(info["project_name"], "CLI Plaque");
    assert_eq!(info["setups"].as_array().unwrap().len(), 1);

    let s_info = run_json(&["setup", "inspect", p, "--setup", "setup_1", "--json"]);
    assert!((s_info["stock_aabb_wcs"]["size"][0].as_f64().unwrap() - 120.0).abs() < 1e-6);
    assert!((s_info["stock_aabb_wcs"]["size"][1].as_f64().unwrap() - 80.0).abs() < 1e-6);
    assert!((s_info["stock_aabb_wcs"]["size"][2].as_f64().unwrap() - 10.0).abs() < 1e-6);

    // 3. sketch create + all entity verbs (rect, circle, slot, polygon, polyline, bolt-circle, outline text, hershey text)
    let sk = run_json(&[
        "sketch",
        "create",
        p,
        "--name",
        "Plaque Layout",
        "--setup",
        "setup_1",
        "--anchor",
        "setup-xy",
        "--z-offset",
        "0",
        "--json",
    ]);
    let sk_id = sk["id"].as_str().unwrap().to_string();

    run_json(&[
        "sketch",
        "add-rect",
        p,
        "--sketch",
        &sk_id,
        "--id",
        "outer_rect",
        "--sub-layer",
        "PROFILE",
        "--anchor",
        "front-left",
        "--x",
        "10",
        "--y",
        "10",
        "--width",
        "100",
        "--height",
        "60",
        "--corner-radius",
        "5",
        "--json",
    ]);
    run_json(&[
        "sketch",
        "add-circle",
        p,
        "--sketch",
        &sk_id,
        "--id",
        "center_pocket",
        "--sub-layer",
        "POCKET",
        "--x",
        "60",
        "--y",
        "40",
        "--diameter",
        "26",
        "--json",
    ]);
    run_json(&[
        "sketch",
        "add-slot",
        p,
        "--sketch",
        &sk_id,
        "--id",
        "slot_1",
        "--sub-layer",
        "SLOTS",
        "--x",
        "30",
        "--y",
        "40",
        "--length",
        "16",
        "--width",
        "8",
        "--json",
    ]);
    run_json(&[
        "sketch",
        "add-polygon",
        p,
        "--sketch",
        &sk_id,
        "--id",
        "hex_1",
        "--sub-layer",
        "HEX",
        "--x",
        "90",
        "--y",
        "40",
        "--sides",
        "6",
        "--diameter",
        "14",
        "--json",
    ]);
    run_json(&[
        "sketch",
        "add-bolt-circle",
        p,
        "--sketch",
        &sk_id,
        "--id",
        "bolts_1",
        "--sub-layer",
        "HOLES",
        "--x",
        "60",
        "--y",
        "40",
        "--bcd",
        "44",
        "--hole-diameter",
        "5",
        "--count",
        "4",
        "--json",
    ]);
    run_json(&[
        "sketch",
        "add-polyline",
        p,
        "--sketch",
        &sk_id,
        "--id",
        "ref_line",
        "--points",
        "15,15;25,15;25,20",
        "--json",
    ]);
    run_json(&[
        "sketch",
        "add-text",
        p,
        "--sketch",
        &sk_id,
        "--id",
        "scribe_txt",
        "--sub-layer",
        "ENGRAVE",
        "--font",
        "hershey",
        "--text",
        "A1",
        "--height",
        "8",
        "--x",
        "60",
        "--y",
        "20",
        "--spacing",
        "0.5",
        "--mirror-x",
        "--json",
    ]);
    run_json(&[
        "sketch",
        "add-text",
        p,
        "--sketch",
        &sk_id,
        "--id",
        "outline_txt",
        "--sub-layer",
        "LOGO",
        "--font",
        "outline",
        "--text",
        "O",
        "--height",
        "12",
        "--x",
        "60",
        "--y",
        "60",
        "--json",
    ]);

    // Move, toggle construction, remove, rebuild
    run_json(&[
        "sketch",
        "move-entity",
        p,
        "--sketch",
        &sk_id,
        "--entity",
        "slot_1",
        "--dx",
        "1.5",
        "--dy",
        "-0.5",
        "--json",
    ]);
    run_json(&[
        "sketch",
        "set-construction",
        p,
        "--sketch",
        &sk_id,
        "--entity",
        "ref_line",
        "--value",
        "true",
        "--json",
    ]);
    run_json(&[
        "sketch",
        "remove-entity",
        p,
        "--sketch",
        &sk_id,
        "--entity",
        "ref_line",
        "--json",
    ]);
    run_json(&["sketch", "rebuild", p, "--sketch", &sk_id, "--json"]);

    let sk_list = run_json(&["sketch", "list", p, "--json"]);
    assert_eq!(sk_list.as_array().unwrap().len(), 1);

    let sk_insp = run_json(&["sketch", "inspect", p, "--sketch", &sk_id, "--json"]);
    assert!(sk_insp["region_count"].as_u64().unwrap() >= 4);
    assert!(sk_insp["total_island_count"].as_u64().unwrap() >= 1); // 'O' outline glyph has an interior island!
    assert!(sk_insp["open_chain_count"].as_u64().unwrap() >= 1); // Hershey single-line strokes
    assert_eq!(sk_insp["hole_count"].as_u64().unwrap(), 5); // 1 circle + 4 bolt-circle holes

    let feat = run_json(&[
        "sketch",
        "extract-features",
        p,
        "--sketch",
        &sk_id,
        "--setup",
        "setup_1",
        "--json",
    ]);
    assert_eq!(feat["aligned"], true);
    assert!(feat["feature_count"].as_u64().unwrap() >= 4);

    // 4. Add operations: 2D Pocket + 2D Contour with holding tabs + Rest op
    let pocket_op = run_json(&[
        "op",
        "add",
        p,
        "--setup",
        "setup_1",
        "--strategy",
        "pocket-2d",
        "--id",
        "op_pocket",
        "--name",
        "Center Pocket",
        "--top",
        "stock_top",
        "--bottom",
        "stock_top-4.0",
        "--stepdown",
        "2.0",
        "--stock-radial",
        "0.2",
        "--json",
    ]);
    assert_eq!(pocket_op["operation"]["id"], "op_pocket");
    run_json(&[
        "op",
        "select",
        p,
        "--op",
        "op_pocket",
        "--sketches",
        &format!("{sk_id}:POCKET"),
        "--clear",
        "--json",
    ]);

    let contour_op = run_json(&[
        "op",
        "add",
        p,
        "--setup",
        "setup_1",
        "--strategy",
        "contour-2d",
        "--id",
        "op_contour",
        "--name",
        "Outer Profile",
        "--top",
        "stock_top",
        "--bottom",
        "stock_bottom",
        "--stepdown",
        "5.0",
        "--tabs-count",
        "4",
        "--tabs-width",
        "5.0",
        "--tabs-height",
        "1.5",
        "--tabs-shape",
        "rectangular",
        "--feed-opt",
        "true",
        "--json",
    ]);
    assert_eq!(contour_op["operation"]["strategy"]["tabs"]["enabled"], true);
    run_json(&[
        "op",
        "select",
        p,
        "--op",
        "op_contour",
        "--sketches",
        &format!("{sk_id}:PROFILE"),
        "--clear",
        "--json",
    ]);

    // Test op edit, duplicate, suppress, unsuppress, reorder, remove
    run_json(&[
        "op",
        "edit",
        p,
        "--op",
        "op_pocket",
        "--stock-radial",
        "0.0",
        "--json",
    ]);
    let dup = run_json(&["op", "duplicate", p, "--op", "op_pocket", "--json"]);
    let dup_id = dup["id"].as_str().unwrap().to_string();
    run_json(&["op", "suppress", p, "--op", &dup_id, "--json"]);
    run_json(&["op", "unsuppress", p, "--op", &dup_id, "--json"]);
    run_json(&["op", "reorder", p, "--op", &dup_id, "--to", "0", "--json"]);
    run_json(&["op", "remove", p, "--op", &dup_id, "--json"]);

    let ops = run_json(&["op", "list", p, "--setup", "setup_1", "--json"]);
    assert_eq!(ops.as_array().unwrap().len(), 2);
    let op_insp = run_json(&["op", "inspect", p, "--op", "op_contour", "--json"]);
    assert_eq!(op_insp["operation"]["id"], "op_contour");

    // 5. Keepout CRUD + link/unlink + apply-to-setup
    let ko = run_json(&[
        "keepout",
        "add",
        p,
        "--name",
        "Corner Clamp",
        "--box",
        "5,5,2,6,6,6",
        "--radial-clearance",
        "1.0",
        "--axial-clearance",
        "0.5",
        "--json",
    ]);
    let ko_id = ko["keepout"]["id"].as_str().unwrap().to_string();
    let created_box_fixture_id = ko["created_box_fixture_id"].as_str().unwrap().to_string();
    run_json(&[
        "keepout",
        "edit",
        p,
        "--id",
        &ko_id,
        "--name",
        "Corner Clamp Revised",
        "--json",
    ]);
    run_json(&[
        "keepout",
        "link",
        p,
        "--id",
        &ko_id,
        "--op",
        "op_pocket",
        "--json",
    ]);
    run_json(&[
        "keepout",
        "unlink",
        p,
        "--id",
        &ko_id,
        "--op",
        "op_pocket",
        "--json",
    ]);
    run_json(&[
        "keepout",
        "apply-to-setup",
        p,
        "--setup",
        "setup_1",
        "--id",
        &ko_id,
        "--json",
    ]);
    let ko_list = run_json(&["keepout", "list", p, "--json"]);
    assert_eq!(ko_list[0]["usage_count"], 2);
    run_json(&["keepout", "remove", p, "--id", &ko_id, "--json"]);
    run_json(&[
        "workholding",
        "remove",
        p,
        "--setup",
        "setup_1",
        "--id",
        &created_box_fixture_id,
        "--json",
    ]);

    // 6. Save canonical + generate + simulate + build G-code end-to-end!
    let saved = run_json(&["project", "save", p, "--json"]);
    assert_eq!(saved["schema_version"], 3);

    let gen_report = run_json(&["generate", p, "--json"]);
    assert_eq!(gen_report["passed"], true);
    assert_eq!(gen_report["generated_count"], 2);

    let sim = run_json(&["simulate", p, "--json"]);
    assert_eq!(sim["passed"], true);

    let gcode_dir = dir.join("gcode_out");
    let build_out = run_ok(&[
        "build",
        p,
        "-o",
        gcode_dir.to_str().unwrap(),
        "--allow-warnings",
    ]);
    assert!(
        build_out.contains("Build SUCCEEDED"),
        "unexpected build stdout:\n{build_out}"
    );
    let nc_files: Vec<PathBuf> = std::fs::read_dir(&gcode_dir)
        .expect("read gcode_out dir")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|e| e != "json")
        })
        .collect();
    assert!(
        !nc_files.is_empty(),
        "expected at least one posted G-code file"
    );
    let nc_text = std::fs::read_to_string(&nc_files[0]).expect("read generated G-code");
    assert!(nc_text.contains("G54"), "expected G54 in posted G-code");
}

#[test]
fn m102_3d_step_setup_wcs_stock_rotary_machine_swap_and_misaligned_sketch() {
    let dir = fresh_temp_dir("3d_step_authoring");
    let step_path = dir.join("sample_bracket.step");
    let proj_path = dir.join("bracket.chip.toml");
    let sp = step_path.to_str().unwrap();
    let p = proj_path.to_str().unwrap();

    run_ok(&["generate-sample-step", sp]);

    // 1. Create empty 3D project & attach STEP model
    run_json(&[
        "project",
        "new",
        p,
        "--name",
        "3D Bracket",
        "--machine",
        "milo-1.5",
        "--material",
        "aluminum-6061-t6",
        "--json",
    ]);
    let added = run_json(&[
        "project",
        "add-model",
        p,
        sp,
        "--role",
        "part",
        "--id",
        "bracket_step",
        "--json",
    ]);
    assert_eq!(added["id"], "bracket_step");
    assert!(added["faces"].as_u64().unwrap() > 0);

    // 2. Setup CRUD + stock modes + WCS modes + rotary + post + target bodies
    let s2 = run_json(&[
        "setup",
        "add",
        p,
        "--name",
        "Setup 2 Flip",
        "--wcs-slot",
        "g55",
        "--post",
        "linuxcnc",
        "--json",
    ]);
    let s2_id = s2["id"].as_str().unwrap().to_string();

    run_json(&[
        "setup",
        "set-stock",
        p,
        "--setup",
        "setup_1",
        "--mode",
        "relative-box",
        "--side-x",
        "3",
        "--side-y",
        "3",
        "--top-offset",
        "1.5",
        "--round-increment",
        "5",
        "--json",
    ]);
    let s1_insp = run_json(&["setup", "inspect", p, "--setup", "setup_1", "--json"]);
    let sx = s1_insp["stock_aabb_wcs"]["size"][0].as_f64().unwrap();
    assert!(
        (sx % 5.0).abs() < 1e-6,
        "expected stock X={sx} rounded to 5mm increment"
    );

    run_json(&[
        "setup",
        "set-wcs",
        p,
        "--setup",
        "setup_1",
        "--origin",
        "model-box-point",
        "--anchor",
        "top-center",
        "--offset",
        "0,0,0",
        "--clock-deg",
        "15",
        "--json",
    ]);

    // Configure Setup 2 with carryover from Setup 1, fixed-cylinder, and 4th-axis rotary!
    run_json(&[
        "setup",
        "set-stock",
        p,
        "--setup",
        &s2_id,
        "--mode",
        "fixed-cylinder",
        "--axis",
        "x",
        "--diameter",
        "120",
        "--length",
        "160",
        "--carryover-from",
        "setup_1",
        "--json",
    ]);
    let rot_resp = run_json(&[
        "setup",
        "set-rotary",
        p,
        "--setup",
        &s2_id,
        "--mode",
        "indexed",
        "--axis",
        "a",
        "--chuck-diameter",
        "80",
        "--chuck-length",
        "25",
        "--chuck-side",
        "negative",
        "--clearance-radius",
        "12",
        "--json",
    ]);
    assert_eq!(rot_resp["setup"]["rotary_envelope"]["axis_letter"], "A");
    assert!(
        rot_resp["setup"]["rotary_envelope"]["clearance_radius_mm"]
            .as_f64()
            .unwrap()
            > 60.0
    );

    run_json(&[
        "setup", "set-post", p, "--setup", &s2_id, "--post", "grbl", "--json",
    ]);
    run_json(&[
        "setup",
        "set-target-bodies",
        p,
        "--setup",
        "setup_1",
        "--bodies",
        "0",
        "--json",
    ]);

    // Duplicate, reorder, remove
    let s_dup = run_json(&["setup", "duplicate", p, "--setup", &s2_id, "--json"]);
    let s_dup_id = s_dup["id"].as_str().unwrap().to_string();
    run_json(&[
        "setup", "reorder", p, "--setup", &s_dup_id, "--to", "0", "--json",
    ]);
    run_json(&["setup", "remove", p, "--setup", &s_dup_id, "--json"]);
    let s_list = run_json(&["setup", "list", p, "--json"]);
    assert_eq!(s_list.as_array().unwrap().len(), 2);

    // 3. Misaligned planar-face sketch error exposure (`sketch extract-features`)
    // Reset Setup 1 WCS to unclocked model orientation so vertical side face has normal · +Z ≈ 0
    run_json(&[
        "setup",
        "set-wcs",
        p,
        "--setup",
        "setup_1",
        "--align",
        "model",
        "--clock-deg",
        "0",
        "--json",
    ]);
    let faces_report = run_json(&["measure", sp, "--entities", "--json"]);
    let vertical_face_id = faces_report["faces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| {
            f["kind"] == "plane"
                && f["normal_or_axis_wcs"][2]
                    .as_f64()
                    .is_some_and(|nz| nz.abs() < 0.05)
        })
        .expect("sample STEP must contain a vertical planar face")["face_id"]
        .as_u64()
        .unwrap();
    let vface_str = vertical_face_id.to_string();

    let side_sk = run_json(&[
        "sketch",
        "create",
        p,
        "--name",
        "Side Wall Sketch",
        "--setup",
        "setup_1",
        "--anchor",
        "planar-face",
        "--face",
        &vface_str,
        "--json",
    ]);
    let side_sk_id = side_sk["id"].as_str().unwrap().to_string();
    run_json(&[
        "sketch",
        "add-circle",
        p,
        "--sketch",
        &side_sk_id,
        "--diameter",
        "6",
        "--json",
    ]);

    let misaligned = run_from_args([
        "chipcutter",
        "sketch",
        "extract-features",
        p,
        "--sketch",
        &side_sk_id,
        "--setup",
        "setup_1",
        "--json",
    ]);
    assert_ne!(
        misaligned.exit_code, 0,
        "misaligned sketch extraction must fail cleanly"
    );
    let mis_val: Value = serde_json::from_str(&misaligned.stdout).unwrap();
    assert_eq!(mis_val["aligned"], false);
    assert_eq!(mis_val["error_kind"], "sketch_not_aligned_with_setup_z");

    // 4. Add an operation with manual RPM override, then change material with `--apply-presets`
    // and verify manual RPM override is preserved while preset updates!
    run_json(&[
        "op",
        "add",
        p,
        "--setup",
        "setup_1",
        "--strategy",
        "facing",
        "--id",
        "op_face",
        "--rpm",
        "14500",
        "--json",
    ]);
    let props = run_json(&[
        "project",
        "set-properties",
        p,
        "--material",
        "brass-c360",
        "--apply-presets",
        "--json",
    ]);
    assert_eq!(props["info"]["workpiece_material_id"], "brass-c360");
    let op_after = run_json(&["op", "inspect", p, "--op", "op_face", "--json"]);
    assert_eq!(
        op_after["operation"]["feed_overrides"]["spindle_rpm"],
        14500.0
    );

    // 5. Machine swap dry-run & apply with `--prune-unused`
    let dry = run_json(&[
        "project",
        "swap-machine",
        p,
        "--machine",
        "carvera",
        "--prune-unused",
        "--dry-run",
        "--json",
    ]);
    assert_eq!(dry["dry_run"], true);
    assert_eq!(dry["target_machine_id"], "carvera");

    let applied = run_json(&[
        "project",
        "swap-machine",
        p,
        "--machine",
        "carvera",
        "--prune-unused",
        "--json",
    ]);
    assert_eq!(applied["dry_run"], false);
    let info_after = run_json(&["project", "info", p, "--json"]);
    assert_eq!(info_after["effective_machine_id"], "carvera");

    // 6. Remove model
    let rem = run_json(&[
        "project",
        "remove-model",
        p,
        "--id",
        "bracket_step",
        "--json",
    ]);
    assert_eq!(rem["remaining_models"], 0);
}

#[test]
fn m102_tools_crud_presets_and_workholding_extensions() {
    let dir = fresh_temp_dir("tools_and_workholding");
    let cfg_dir = dir.join("config");
    let step_path = dir.join("part.step");
    let stl_fixture_path = dir.join("custom_jaw.stl");
    let proj_path = dir.join("job.chip.toml");

    let p = proj_path.to_str().unwrap();
    let cfg = cfg_dir.to_str().unwrap();
    let sp = step_path.to_str().unwrap();
    let fp = stl_fixture_path.to_str().unwrap();

    run_ok(&["generate-sample-step", sp]);
    std::fs::write(&stl_fixture_path, sample_sculpted_dome_stl_bytes()).unwrap();

    run_json(&[
        "project",
        "new",
        p,
        "--name",
        "Tools & Workholding",
        "--json",
    ]);
    run_json(&["project", "add-model", p, sp, "--role", "part", "--json"]);

    // 1. Global tool library CRUD via `--config-dir`
    let added_global = run_json(&[
        "tools",
        "add",
        "--config-dir",
        cfg,
        "--id",
        "custom_ball_8",
        "--number",
        "42",
        "--name",
        "8mm Ball Finisher",
        "--type",
        "ball",
        "--diameter",
        "8.0",
        "--flutes",
        "2",
        "--stickout",
        "32.0",
        "--json",
    ]);
    assert_eq!(added_global["tool"]["id"], "custom_ball_8");
    assert_eq!(added_global["tool"]["tool_number"], 42);

    run_json(&[
        "tools",
        "edit",
        "custom_ball_8",
        "--config-dir",
        cfg,
        "--stickout",
        "36.0",
        "--json",
    ]);
    let insp_g = run_json(&[
        "tools",
        "inspect",
        "custom_ball_8",
        "--config-dir",
        cfg,
        "--json",
    ]);
    assert_eq!(insp_g["stickout_length_mm"], 36.0);

    run_json(&[
        "tools",
        "preset",
        "add",
        "--config-dir",
        cfg,
        "--tool",
        "custom_ball_8",
        "--id",
        "alu_finish",
        "--name",
        "Alu Finish",
        "--material",
        "aluminum-6061-t6",
        "--sfm",
        "250",
        "--chipload",
        "0.03",
        "--stepdown",
        "0.5",
        "--stepover",
        "0.4",
        "--json",
    ]);
    let dup_g = run_json(&[
        "tools",
        "duplicate",
        "custom_ball_8",
        "--config-dir",
        cfg,
        "--new-id",
        "custom_ball_8_b",
        "--json",
    ]);
    assert_eq!(dup_g["tool"]["id"], "custom_ball_8_b");
    run_json(&[
        "tools",
        "preset",
        "delete",
        "--config-dir",
        cfg,
        "--tool",
        "custom_ball_8",
        "--preset",
        "alu_finish",
        "--json",
    ]);
    run_json(&[
        "tools",
        "remove",
        "custom_ball_8_b",
        "--config-dir",
        cfg,
        "--json",
    ]);

    // 2. Project tool CRUD (including undercut cutters, sync-from-machine, prune-unused)
    for (tid, ttype, dia) in [
        ("t_lollipop", "lollipop", "6.0"),
        ("t_slot", "slot-mill", "12.0"),
        ("t_dovetail", "dovetail", "12.0"),
        ("t_thread", "thread-mill", "6.0"),
    ] {
        run_json(&[
            "tools",
            "add",
            "--project",
            p,
            "--id",
            tid,
            "--type",
            ttype,
            "--diameter",
            dia,
            "--flutes",
            "3",
            "--json",
        ]);
    }
    let proj_tools = run_json(&["tools", "list", "--project", p, "--json"]);
    assert!(proj_tools["count"].as_u64().unwrap() >= 4);

    // Assign one tool to an op and verify remove refuses without `--force`, and prune-unused keeps only used tool
    run_json(&[
        "op",
        "add",
        p,
        "--setup",
        "setup_1",
        "--strategy",
        "facing",
        "--tool",
        "T1",
        "--id",
        "op_face_1",
        "--json",
    ]);
    let refuse = run_from_args([
        "chipcutter",
        "tools",
        "remove",
        "T1",
        "--project",
        p,
        "--json",
    ]);
    assert_ne!(refuse.exit_code, 0);

    let pruned = run_json(&["tools", "prune-unused", "--project", p, "--json"]);
    assert!(pruned["pruned_count"].as_u64().unwrap() >= 4);
    assert_eq!(pruned["remaining_tools"], 1);

    let synced = run_json(&[
        "tools",
        "sync-from-machine",
        "--project",
        p,
        "--machine",
        "milo-1.5",
        "--json",
    ]);
    assert!(synced["synced_count"].as_u64().unwrap() > 0);

    // 3. Workholding extensions (`add-model`, `add-vise`, `remove`, `flip-jig --pin-protrusion`, `soft-jaws --bolt-pattern --z-band-bottom`, `--json`)
    let vise = run_json(&[
        "workholding",
        "add-vise",
        p,
        "--setup",
        "setup_1",
        "--parallels",
        "--json",
    ]);
    let vise_id = vise["fixture_id"].as_str().unwrap().to_string();

    let model_fix = run_json(&[
        "workholding",
        "add-model",
        p,
        fp,
        "--setup",
        "setup_1",
        "--name",
        "Custom STL Stop",
        "--offset",
        "80,0,-10",
        "--rotate",
        "0,0,90",
        "--json",
    ]);
    assert_eq!(model_fix["kind"], "Model");
    assert!(model_fix["triangle_count"].as_u64().unwrap() > 0);
    let model_fix_id = model_fix["fixture_id"].as_str().unwrap().to_string();

    let wh_list = run_json(&["workholding", "list", p, "--setup", "setup_1", "--json"]);
    assert_eq!(
        wh_list["setups"][0]["fixtures"].as_array().unwrap().len(),
        2
    );

    run_json(&[
        "workholding",
        "remove",
        p,
        "--setup",
        "setup_1",
        "--id",
        &model_fix_id,
        "--json",
    ]);
    run_json(&[
        "workholding",
        "remove",
        p,
        "--setup",
        "setup_1",
        "--id",
        &vise_id,
        "--json",
    ]);

    let fj = run_json(&[
        "workholding",
        "flip-jig",
        p,
        "--setup",
        "setup_1",
        "--count",
        "2",
        "--pin-protrusion",
        "7.5",
        "--json",
    ]);
    assert_eq!(fj["pin_count"], 2);
    assert_eq!(fj["pin_protrusion_mm"], 7.5);

    let sj = run_json(&[
        "workholding",
        "soft-jaws",
        p,
        "--setup",
        "setup_1",
        "--bolt-pattern",
        "kurt6",
        "--z-band-bottom",
        "1.5",
        "--add-setup",
        "--json",
    ]);
    assert_eq!(sj["z_band_bottom_mm"], 1.5);
    assert!(sj["added_setup_id"].as_str().is_some());
}

#[test]
fn m102_all_18_operation_strategies_and_params_json() {
    let dir = fresh_temp_dir("all_18_ops");
    let proj_path = dir.join("all_ops.chip.toml");
    let p = proj_path.to_str().unwrap();

    run_json(&["project", "new", p, "--name", "All 18 Strategies", "--json"]);

    let strategies = [
        "facing",
        "contour-2d",
        "pocket-2d",
        "adaptive-2d",
        "drill-bore",
        "chamfer-trace",
        "vcarve",
        "waterline-3d",
        "adaptive-3d",
        "parallel-3d",
        "scallop-3d",
        "pencil-3d",
        "deburr-3d",
        "rotary-2linear",
        "rotary-4axis-sim",
        "thread-mill",
        "slot-undercut",
        "dovetail",
        "undercut-3d",
    ];

    for strat in strategies {
        let resp = run_json(&[
            "op",
            "add",
            p,
            "--setup",
            "setup_1",
            "--strategy",
            strat,
            "--params-json",
            "{}",
            "--json",
        ]);
        assert!(
            resp["operation"]["id"].as_str().is_some(),
            "strategy '{strat}' failed to add"
        );
    }

    let doc = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(doc.setups[0].operations.len(), strategies.len());
}

#[test]
fn p46_m2_sketch_transform_and_import_2d_cli() {
    let dir = fresh_temp_dir("p46_m2_sketch_cli");
    let proj_path = dir.join("plate.chip.toml");
    let p = proj_path.to_str().unwrap();

    run_json(&["project", "new", p, "--name", "P46 M2 Sketch", "--json"]);

    let svg_path = dir.join("badge.svg");
    std::fs::write(
        &svg_path,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="50mm" viewBox="0 0 100 50"><rect x="10" y="10" width="80" height="30"/><circle cx="50" cy="25" r="5"/></svg>"#,
    )
    .unwrap();

    // 1. sketch import-2d with --scale 2.0 --center-origin --rotate 90
    let imp = run_json(&[
        "sketch",
        "import-2d",
        p,
        "--input",
        svg_path.to_str().unwrap(),
        "--name",
        "Scaled Badge",
        "--scale",
        "2.0",
        "--center-origin",
        "--rotate",
        "90",
        "--json",
    ]);
    let sk_id = imp["sketch_id"].as_str().unwrap().to_string();
    assert!((imp["width_mm"].as_f64().unwrap() - 60.0).abs() < 0.5);
    assert!((imp["height_mm"].as_f64().unwrap() - 160.0).abs() < 0.5);
    assert!(imp["region_count"].as_u64().unwrap() >= 1);

    // 2. sketch transform with --fit-width 120 --dx 10 --dy -5 --anchor origin
    let xform = run_json(&[
        "sketch",
        "transform",
        p,
        "--sketch",
        &sk_id,
        "--fit-width",
        "120",
        "--dx",
        "10",
        "--dy",
        "-5",
        "--anchor",
        "origin",
        "--json",
    ]);
    assert!((xform["width_mm"].as_f64().unwrap() - 120.0).abs() < 0.5);
    assert!((xform["height_mm"].as_f64().unwrap() - 320.0).abs() < 0.5);
    let min_x = xform["min_xy"][0].as_f64().unwrap();
    let max_x = xform["max_xy"][0].as_f64().unwrap();
    assert!(((min_x + max_x) * 0.5 - 10.0).abs() < 0.1);

    // 3. Invalid scale must fail cleanly
    let bad = run_from_args([
        "chipcutter",
        "sketch",
        "transform",
        p,
        "--sketch",
        &sk_id,
        "--scale",
        "-1.0",
        "--json",
    ]);
    assert_ne!(bad.exit_code, 0);
}

#[test]
fn p53_m3_cli_setup_rename_duplicate_wcs_carryover_and_rest_invalidation() {
    let dir = fresh_temp_dir("p53_m3_session_parity");
    let proj_path = dir.join("parity.chip.toml");
    let p = proj_path.to_str().unwrap();

    run_json(&[
        "project",
        "new",
        p,
        "--name",
        "P53 M3 Parity",
        "--pure-2d",
        "--stock-x",
        "100",
        "--stock-y",
        "60",
        "--stock-z",
        "10",
        "--json",
    ]);

    // Add roughing + downstream Rest Machining op on setup_1
    run_json(&[
        "op",
        "add",
        p,
        "--setup",
        "setup_1",
        "--strategy",
        "pocket-2d",
        "--id",
        "op_rough",
        "--name",
        "Rough Pocket",
        "--json",
    ]);
    run_json(&[
        "op",
        "add",
        p,
        "--setup",
        "setup_1",
        "--strategy",
        "pocket-2d",
        "--id",
        "op_rest",
        "--name",
        "Rest Pocket",
        "--rest-mode",
        "preceding",
        "--json",
    ]);

    let doc_before_rename = ProjectDocument::load_from_path(&proj_path).unwrap();
    let hash_before_rename = compute_operation_input_hash(&doc_before_rename, 0, 0, 0).unwrap();

    // 1. `setup rename` updates title, emits expected JSON schema, and preserves Clean op hash
    let renamed = run_json(&[
        "setup",
        "rename",
        p,
        "--setup",
        "setup_1",
        "--name",
        "  Op 1 Top Face  ",
        "--json",
    ]);
    assert_eq!(renamed["setup_id"], "setup_1");
    assert_eq!(renamed["old_name"], doc_before_rename.setups[0].name);
    assert_eq!(renamed["name"], "Op 1 Top Face");
    assert!(renamed["output_path"].as_str().is_some());

    let doc_after_rename = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(doc_after_rename.setups[0].name, "Op 1 Top Face");
    let hash_after_rename = compute_operation_input_hash(&doc_after_rename, 0, 0, 0).unwrap();
    assert_eq!(hash_before_rename, hash_after_rename);

    // 2. Blank setup rename exits non-zero and leaves project untouched
    let blank = run_from_args([
        "chipcutter",
        "setup",
        "rename",
        p,
        "--setup",
        "setup_1",
        "--name",
        "   ",
        "--json",
    ]);
    assert_ne!(blank.exit_code, 0, "blank setup name must fail");
    let doc_after_blank = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(doc_after_blank.setups[0].name, "Op 1 Top Face");

    // 3. `op suppress` and `op reorder` on upstream roughing op invalidate downstream Rest op hash
    let rest_hash_baseline = compute_operation_input_hash(&doc_after_blank, 0, 1, 0).unwrap();

    let sup = run_json(&["op", "suppress", p, "--op", "op_rough", "--json"]);
    assert_eq!(sup["suppressed"], true);
    let doc_after_sup = ProjectDocument::load_from_path(&proj_path).unwrap();
    let rest_hash_sup = compute_operation_input_hash(&doc_after_sup, 0, 1, 0).unwrap();
    assert_ne!(
        rest_hash_baseline, rest_hash_sup,
        "suppressing upstream op must invalidate downstream Rest Machining op"
    );

    run_json(&["op", "unsuppress", p, "--op", "op_rough", "--json"]);
    let doc_after_unsup = ProjectDocument::load_from_path(&proj_path).unwrap();
    let rest_hash_unsup = compute_operation_input_hash(&doc_after_unsup, 0, 1, 0).unwrap();
    assert_eq!(rest_hash_baseline, rest_hash_unsup);

    // Reorder `op_rough` after `op_rest` -> `op_rest` is now index 0 with no upstream roughing op
    let reord = run_json(&[
        "op", "reorder", p, "--op", "op_rough", "--to", "1", "--json",
    ]);
    assert_eq!(reord["to_index"], 1);
    let doc_after_reord = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(doc_after_reord.setups[0].operations[0].id, "op_rest");
    let rest_hash_reord = compute_operation_input_hash(&doc_after_reord, 0, 0, 0).unwrap();
    assert_ne!(
        rest_hash_baseline, rest_hash_reord,
        "reordering upstream op past downstream Rest Machining op must invalidate it"
    );

    // 4. `setup duplicate` allocates unique non-colliding WCS slots (G54 -> G55 -> G56)
    let dup1 = run_json(&[
        "setup",
        "duplicate",
        p,
        "--setup",
        "setup_1",
        "--name",
        "Op 2 Flip",
        "--json",
    ]);
    let dup1_id = dup1["id"].as_str().unwrap().to_string();
    let dup2 = run_json(&[
        "setup",
        "duplicate",
        p,
        "--setup",
        "setup_1",
        "--name",
        "Op 3 Side",
        "--json",
    ]);
    let dup2_id = dup2["id"].as_str().unwrap().to_string();

    let listed = run_json(&["setup", "list", p, "--json"]);
    let slots: Vec<&str> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["wcs_slot"].as_str().unwrap())
        .collect();
    assert_eq!(slots, vec!["G54", "G56", "G55"]);

    // 5. Carryover cleanup when upstream `setup_1` is removed
    run_json(&[
        "setup",
        "set-stock",
        p,
        "--setup",
        &dup1_id,
        "--carryover-from",
        "setup_1",
        "--json",
    ]);
    let before_rm = ProjectDocument::load_from_path(&proj_path).unwrap();
    let dup1_idx_before = before_rm
        .setups
        .iter()
        .position(|s| s.id == dup1_id)
        .unwrap();
    assert_eq!(
        before_rm.setups[dup1_idx_before]
            .carryover_from_setup_id
            .as_deref(),
        Some("setup_1")
    );
    let dup1_hash_before = compute_operation_input_hash(&before_rm, dup1_idx_before, 0, 0).unwrap();

    let rm = run_json(&["setup", "remove", p, "--setup", "setup_1", "--json"]);
    assert_eq!(rm["removed_id"], "setup_1");
    assert_eq!(rm["remaining_setups"], 2);

    let after_rm = ProjectDocument::load_from_path(&proj_path).unwrap();
    let dup1_idx_after = after_rm
        .setups
        .iter()
        .position(|s| s.id == dup1_id)
        .unwrap();
    assert_eq!(
        after_rm.setups[dup1_idx_after].carryover_from_setup_id,
        None
    );
    let dup1_hash_after = compute_operation_input_hash(&after_rm, dup1_idx_after, 0, 0).unwrap();
    assert_ne!(dup1_hash_before, dup1_hash_after);

    // Removing down to 1 setup succeeds, then removing the final remaining setup exits non-zero
    run_json(&["setup", "remove", p, "--setup", &dup2_id, "--json"]);
    let rm_last = run_from_args([
        "chipcutter",
        "setup",
        "remove",
        p,
        "--setup",
        &dup1_id,
        "--json",
    ]);
    assert_ne!(
        rm_last.exit_code, 0,
        "removing the last remaining setup must fail"
    );
}

#[test]
fn p55_m3_cli_d1_d3_d2_core_cam_command_adoption_and_bug_fixes() {
    use chip_cam::OperationStatus;
    use chip_project::{CommandOutcome, ProjectCommand, ProjectSession};

    let dir = fresh_temp_dir("p55_m3_core_cam");
    let proj_path = dir.join("core_cam.chip.toml");
    let p = proj_path.to_str().unwrap();

    run_json(&[
        "project",
        "new",
        p,
        "--name",
        "P55 M3 Core CAM",
        "--machine",
        "milo-1.5",
        "--material",
        "aluminum-6061-t6",
        "--pure-2d",
        "--stock-x",
        "120",
        "--stock-y",
        "80",
        "--stock-z",
        "12",
        "--json",
    ]);

    // Create a sketch for selections and keep-outs
    let sk = run_json(&[
        "sketch",
        "create",
        p,
        "--name",
        "Main Sketch",
        "--setup",
        "setup_1",
        "--id",
        "sk_main",
        "--json",
    ]);
    assert_eq!(sk["id"], "sk_main");
    run_json(&[
        "sketch", "add-rect", p, "--sketch", "sk_main", "--id", "r_pocket", "--x", "60", "--y",
        "40", "--width", "40", "--height", "24", "--json",
    ]);
    run_json(&[
        "sketch",
        "add-circle",
        p,
        "--sketch",
        "sk_main",
        "--id",
        "c_clamp",
        "--x",
        "15",
        "--y",
        "15",
        "--diameter",
        "8",
        "--json",
    ]);
    run_json(&["sketch", "rebuild", p, "--sketch", "sk_main", "--json"]);

    // ── D1: Setup Add explicit ID + post profile, carryover cycle rejection, post Clean preservation
    let s2 = run_json(&[
        "setup",
        "add",
        p,
        "--id",
        "setup_flip",
        "--name",
        "Setup 2 Flip",
        "--post",
        "linuxcnc",
        "--json",
    ]);
    assert_eq!(s2["id"], "setup_flip");
    assert_eq!(s2["post_profile"], "linuxcnc");

    // Duplicate setup ID & blank post must fail cleanly
    let dup_setup = run_from_args([
        "chipcutter",
        "setup",
        "add",
        p,
        "--id",
        "setup_flip",
        "--json",
    ]);
    assert_ne!(dup_setup.exit_code, 0, "duplicate setup ID must fail");
    let blank_post = run_from_args([
        "chipcutter",
        "setup",
        "set-post",
        p,
        "--setup",
        "setup_flip",
        "--post",
        "   ",
        "--json",
    ]);
    assert_ne!(blank_post.exit_code, 0, "blank post profile must fail");

    // Link setup_flip -> setup_1 carryover, then reject cyclic setup_1 -> setup_flip
    run_json(&[
        "setup",
        "set-stock",
        p,
        "--setup",
        "setup_flip",
        "--carryover-from",
        "setup_1",
        "--json",
    ]);
    let cyclic = run_from_args([
        "chipcutter",
        "setup",
        "set-stock",
        p,
        "--setup",
        "setup_1",
        "--carryover-from",
        "setup_flip",
        "--json",
    ]);
    assert_ne!(cyclic.exit_code, 0, "transitive carryover cycle must fail");

    // Clear carryover on setup_flip so we can verify D3 scoped isolation across setups cleanly
    run_json(&[
        "setup",
        "set-stock",
        p,
        "--setup",
        "setup_flip",
        "--carryover-from",
        "none",
        "--json",
    ]);

    // ── D2: op add unique-ID & tool compatibility validation
    run_json(&[
        "op",
        "add",
        p,
        "--setup",
        "setup_1",
        "--strategy",
        "pocket-2d",
        "--id",
        "op_rough",
        "--name",
        "Rough Pocket",
        "--tool",
        "T1",
        "--stepdown",
        "2.0",
        "--json",
    ]);
    run_json(&[
        "op",
        "add",
        p,
        "--setup",
        "setup_1",
        "--strategy",
        "pocket-2d",
        "--id",
        "op_rest",
        "--name",
        "Rest Pocket",
        "--tool",
        "T1",
        "--rest-mode",
        "preceding",
        "--json",
    ]);
    run_json(&[
        "op",
        "add",
        p,
        "--setup",
        "setup_1",
        "--strategy",
        "facing",
        "--id",
        "op_unrelated",
        "--name",
        "Unrelated Face",
        "--tool",
        "T1",
        "--json",
    ]);
    run_json(&[
        "op",
        "add",
        p,
        "--setup",
        "setup_flip",
        "--strategy",
        "facing",
        "--id",
        "op_s2",
        "--name",
        "Setup 2 Face",
        "--tool",
        "T1",
        "--json",
    ]);

    // Duplicate op ID rejected
    let dup_op = run_from_args([
        "chipcutter",
        "op",
        "add",
        p,
        "--setup",
        "setup_1",
        "--strategy",
        "facing",
        "--id",
        "op_rough",
        "--json",
    ]);
    assert_ne!(dup_op.exit_code, 0, "duplicate op ID must fail");

    // Incompatible tool on `op add` (flat endmill T1 on V-Carve) rejected cleanly
    let incompat_add = run_from_args([
        "chipcutter",
        "op",
        "add",
        p,
        "--setup",
        "setup_1",
        "--strategy",
        "vcarve",
        "--id",
        "op_bad_vcarve",
        "--tool",
        "T1",
        "--json",
    ]);
    assert_ne!(
        incompat_add.exit_code, 0,
        "incompatible tool on op add must fail"
    );

    // ── D3: Keep-Out CRUD, validation, scoped Rest invalidation, & unrelated-setup isolation
    let ko = run_json(&[
        "keepout",
        "add",
        p,
        "--id",
        "ko_clamp",
        "--name",
        "Clamp Zone",
        "--sketches",
        "sk_main/entity/c_clamp",
        "--radial-clearance",
        "1.5",
        "--suppressed",
        "--json",
    ]);
    assert_eq!(ko["keepout"]["id"], "ko_clamp");
    assert_eq!(ko["keepout"]["suppressed"], true);

    // Duplicate keepout ID & negative clearance rejected cleanly
    let dup_ko = run_from_args([
        "chipcutter",
        "keepout",
        "add",
        p,
        "--id",
        "ko_clamp",
        "--name",
        "Duplicate",
        "--json",
    ]);
    assert_ne!(dup_ko.exit_code, 0, "duplicate keepout ID must fail");
    let neg_ko = run_from_args([
        "chipcutter",
        "keepout",
        "add",
        p,
        "--id",
        "ko_neg",
        "--radial-clearance=-1.0",
        "--json",
    ]);
    assert_ne!(neg_ko.exit_code, 0, "negative keepout clearance must fail");

    // Link keep-out to op_rough (idempotent on repeat), verify op_rough + op_rest invalidated while op_s2 stays untouched
    let doc_pre_ko = ProjectDocument::load_from_path(&proj_path).unwrap();
    let h_rough_0 = compute_operation_input_hash(&doc_pre_ko, 0, 0, 0).unwrap();
    let h_rest_0 = compute_operation_input_hash(&doc_pre_ko, 0, 1, 0).unwrap();
    let h_s2_0 = compute_operation_input_hash(&doc_pre_ko, 1, 0, 0).unwrap();

    let link1 = run_json(&[
        "keepout", "link", p, "--id", "ko_clamp", "--op", "op_rough", "--json",
    ]);
    assert_eq!(link1["changed"], true);
    let link2 = run_json(&[
        "keepout", "link", p, "--id", "ko_clamp", "--op", "op_rough", "--json",
    ]);
    assert_eq!(link2["changed"], false);

    // Edit keepout: unsuppress & bump clearance -> invalidates op_rough & op_rest, leaves op_s2 untouched
    run_json(&[
        "keepout",
        "edit",
        p,
        "--id",
        "ko_clamp",
        "--suppressed",
        "false",
        "--radial-clearance",
        "2.5",
        "--json",
    ]);
    let doc_post_ko_edit = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_ne!(
        h_rough_0,
        compute_operation_input_hash(&doc_post_ko_edit, 0, 0, 0).unwrap()
    );
    assert_ne!(
        h_rest_0,
        compute_operation_input_hash(&doc_post_ko_edit, 0, 1, 0).unwrap()
    );
    assert_eq!(
        h_s2_0,
        compute_operation_input_hash(&doc_post_ko_edit, 1, 0, 0).unwrap(),
        "keep-out edit in setup_1 must leave unrelated setup_2 untouched"
    );

    // Negative clearance & blank name rejected on keepout edit
    let neg_edit = run_from_args([
        "chipcutter",
        "keepout",
        "edit",
        p,
        "--id",
        "ko_clamp",
        "--axial-clearance=-0.5",
        "--json",
    ]);
    assert_ne!(neg_edit.exit_code, 0, "negative edit clearance must fail");
    let blank_ko_name = run_from_args([
        "chipcutter",
        "keepout",
        "edit",
        p,
        "--id",
        "ko_clamp",
        "--name",
        "   ",
        "--json",
    ]);
    assert_ne!(blank_ko_name.exit_code, 0, "blank keepout name must fail");

    // Apply-to-setup & remove keep-out cleanly with scoped invalidation
    let apply_resp = run_json(&[
        "keepout",
        "apply-to-setup",
        p,
        "--setup",
        "setup_1",
        "--id",
        "ko_clamp",
        "--avoid-all-fixtures",
        "true",
        "--json",
    ]);
    assert_eq!(apply_resp["keepout_changed"], true);
    assert_eq!(apply_resp["avoid_all_updated_ops"], 3);
    let doc_post_apply = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(
        h_s2_0,
        compute_operation_input_hash(&doc_post_apply, 1, 0, 0).unwrap(),
        "apply-to-setup on setup_1 must not affect setup_2"
    );

    let h_rest_pre_rm = compute_operation_input_hash(&doc_post_apply, 0, 1, 0).unwrap();
    let rm_ko = run_json(&["keepout", "remove", p, "--id", "ko_clamp", "--json"]);
    assert_eq!(rm_ko["remaining_keepouts"], 0);
    let doc_post_rm = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_ne!(
        h_rest_pre_rm,
        compute_operation_input_hash(&doc_post_rm, 0, 1, 0).unwrap(),
        "removing keep-out must invalidate referencing op and downstream Rest op"
    );
    assert_eq!(
        h_s2_0,
        compute_operation_input_hash(&doc_post_rm, 1, 0, 0).unwrap()
    );

    // ── D2: `op edit` preserves unrelated Dirty ops, flags Rest ops, & rejects invalid inputs
    let edit_resp = run_json(&[
        "op",
        "edit",
        p,
        "--op",
        "op_rough",
        "--stepdown",
        "1.5",
        "--json",
    ]);
    let inv_ids: Vec<&str> = edit_resp["invalidated_op_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(inv_ids.contains(&"op_rough"));
    assert!(inv_ids.contains(&"op_rest"));
    assert!(
        !inv_ids.contains(&"op_unrelated"),
        "op edit must not report unrelated operations as invalidated: {inv_ids:?}"
    );

    // Direct in-memory proof that UpdateOperationConfig preserves an unrelated Dirty op's status
    {
        let mut doc = ProjectDocument::load_from_path(&proj_path).unwrap();
        doc.setups[0].operations[0].runtime_status = OperationStatus::Clean;
        doc.setups[0].operations[1].runtime_status = OperationStatus::Clean;
        doc.setups[0].operations[2].runtime_status = OperationStatus::Dirty;
        let mut session = ProjectSession::new(doc);
        let mut draft = session.doc().setups[0].operations[0].clone();
        draft.passes.stock_to_leave_radial = chip_math::ParamLength::from_mm(0.25);
        let CommandOutcome::OperationConfigUpdated {
            invalidated_op_ids, ..
        } = session
            .execute(ProjectCommand::UpdateOperationConfig {
                setup_idx: 0,
                op_idx: 0,
                operation: Box::new(draft),
                undo_label: Some("CLI Edit Operation".to_string()),
                embed_tools: Vec::new(),
            })
            .unwrap()
        else {
            panic!("expected OperationConfigUpdated");
        };
        assert_eq!(invalidated_op_ids, vec!["op_rough", "op_rest"]);
        assert_eq!(
            session.doc().setups[0].operations[2].runtime_status,
            OperationStatus::Dirty,
            "unrelated Dirty operation status must be preserved"
        );
    }

    // Blank name and non-positive feedrate rejected cleanly on `op edit`
    let blank_op_name = run_from_args([
        "chipcutter",
        "op",
        "edit",
        p,
        "--op",
        "op_rough",
        "--name",
        "   ",
        "--json",
    ]);
    assert_ne!(blank_op_name.exit_code, 0, "blank op name must fail");
    let bad_feed = run_from_args([
        "chipcutter",
        "op",
        "edit",
        p,
        "--op",
        "op_rough",
        "--feed",
        "0",
        "--json",
    ]);
    assert_ne!(bad_feed.exit_code, 0, "zero feedrate must fail");

    // ── D2: `op select` invalidates op + downstream Rest op while leaving unrelated op untouched
    let doc_pre_sel = ProjectDocument::load_from_path(&proj_path).unwrap();
    let h_rest_pre_sel = compute_operation_input_hash(&doc_pre_sel, 0, 1, 0).unwrap();
    let h_unrel_pre_sel = compute_operation_input_hash(&doc_pre_sel, 0, 2, 0).unwrap();
    run_json(&[
        "op",
        "select",
        p,
        "--op",
        "op_rough",
        "--sketches",
        "sk_main/entity/r_pocket",
        "--clear",
        "--json",
    ]);
    let doc_post_sel = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_ne!(
        h_rest_pre_sel,
        compute_operation_input_hash(&doc_post_sel, 0, 1, 0).unwrap(),
        "op select on upstream op must invalidate downstream Rest op"
    );
    assert_eq!(
        h_unrel_pre_sel,
        compute_operation_input_hash(&doc_post_sel, 0, 2, 0).unwrap()
    );

    // ── D2: `advisor fix` flags downstream Rest ops while skipping suppressed ops
    // Configure an intentionally aggressive cut (on low-power `carvera-air`) on both `op_rough`
    // and a suppressed operation `op_suppressed` so the advisor emits actionable Critical fixes.
    run_json(&[
        "op",
        "edit",
        p,
        "--op",
        "op_rough",
        "--multiple-depths",
        "true",
        "--stepdown",
        "12.0",
        "--rpm",
        "24000",
        "--feed",
        "4000",
        "--json",
    ]);
    run_json(&[
        "op",
        "add",
        p,
        "--setup",
        "setup_1",
        "--strategy",
        "pocket-2d",
        "--id",
        "op_suppressed",
        "--name",
        "Suppressed Overloaded",
        "--tool",
        "T1",
        "--multiple-depths",
        "true",
        "--stepdown",
        "12.0",
        "--rpm",
        "24000",
        "--feed",
        "4000",
        "--json",
    ]);
    run_json(&["op", "suppress", p, "--op", "op_suppressed", "--json"]);

    let doc_pre_adv = ProjectDocument::load_from_path(&proj_path).unwrap();
    let h_rest_pre_adv = compute_operation_input_hash(&doc_pre_adv, 0, 1, 0).unwrap();

    let adv_resp = run_json(&[
        "advisor",
        "fix",
        p,
        "--machine",
        "carvera-air",
        "--all",
        "--json",
    ]);
    let applied = adv_resp["applied_fixes"].as_array().unwrap();
    assert!(
        applied.iter().any(|f| f["op_id"] == "op_rough"),
        "advisor fix must fix active op_rough: {applied:?}"
    );
    assert!(
        !applied.iter().any(|f| f["op_id"] == "op_suppressed"),
        "advisor fix must skip suppressed operations: {applied:?}"
    );

    let doc_post_adv = ProjectDocument::load_from_path(&proj_path).unwrap();
    let sup_op = doc_post_adv.setups[0]
        .operations
        .iter()
        .find(|o| o.id == "op_suppressed")
        .unwrap();
    assert_eq!(
        sup_op.feed_overrides.spindle_rpm,
        Some(24000.0),
        "suppressed operation parameters must remain untouched by advisor fix"
    );
    assert_eq!(
        sup_op.feed_overrides.cutting_feed_mm_min,
        Some(4000.0),
        "suppressed operation feed must remain untouched by advisor fix"
    );
    assert_ne!(
        h_rest_pre_adv,
        compute_operation_input_hash(&doc_post_adv, 0, 1, 0).unwrap(),
        "advisor fix on upstream op_rough must invalidate downstream Rest Machining op_rest"
    );
}

#[test]
fn p56_m3_cli_d4_d5_workholding_and_placement_command_adoption() {
    use chip_cam::{FixtureKind, OperationStatus, WcsOriginMode};
    use chip_project::{CommandOutcome, ProjectCommand, ProjectSession};

    let dir = fresh_temp_dir("p56_m3_d4_d5");
    let step_path = dir.join("part.step");
    let proj_path = dir.join("job.chip.toml");
    let p = proj_path.to_str().unwrap();

    run_ok(&[
        "generate-sample-step",
        step_path.to_str().unwrap(),
        "--project-out",
        p,
    ]);

    // Add a carryover Setup 2 with an op so we can assert transitive carryover dirtying.
    run_json(&[
        "setup", "add", p, "--id", "setup_2", "--name", "Op 2", "--json",
    ]);
    run_json(&[
        "setup",
        "set-stock",
        p,
        "--setup",
        "setup_2",
        "--carryover-from",
        "setup_1",
        "--json",
    ]);
    run_json(&[
        "op",
        "add",
        p,
        "--setup",
        "setup_2",
        "--strategy",
        "facing",
        "--id",
        "op_s2_face",
        "--name",
        "Op 2 Face",
        "--json",
    ]);

    // 1. D4: `workholding add-rotary` syncs `setup.rotary.{chuck_diameter, chuck_length}` & reports carryover invalidation!
    run_json(&[
        "setup",
        "set-rotary",
        p,
        "--setup",
        "setup_1",
        "--mode",
        "indexed",
        "--chuck-diameter",
        "99",
        "--chuck-length",
        "45",
        "--json",
    ]);
    let rot_resp = run_json(&[
        "workholding",
        "add-rotary",
        p,
        "--setup",
        "setup_1",
        "--preset",
        "carvera-air",
        "--json",
    ]);
    let rot_inv_setups: Vec<&str> = rot_resp["invalidated_setup_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(
        rot_inv_setups.contains(&"setup_1") && rot_inv_setups.contains(&"setup_2"),
        "add-rotary must invalidate setup_1 and carryover setup_2: {rot_inv_setups:?}"
    );
    let doc_rot = ProjectDocument::load_from_path(&proj_path).unwrap();
    let FixtureKind::RotaryModule(rot_spec) = &doc_rot.setups[0]
        .fixtures
        .iter()
        .find(|f| f.id == rot_resp["fixture_id"].as_str().unwrap())
        .unwrap()
        .kind
    else {
        panic!("expected RotaryModule fixture");
    };
    assert!(
        (doc_rot.setups[0].rotary.chuck_diameter.value_mm - rot_spec.chuck_diameter.value_mm).abs()
            < 1e-6
            && (doc_rot.setups[0].rotary.chuck_length.value_mm - rot_spec.chuck_length.value_mm)
                .abs()
                < 1e-6,
        "CLI add-rotary must sync setup.rotary chuck_diameter & chuck_length"
    );

    // 2. D4: Plate + pin + invalid slot rejection leaves `.chip.toml` unchanged; anchor WCS to pin;
    //    link plate to shared keep-out used by setup_2; `workholding remove` cleans ALL refs & resets WCS!
    let plate_resp = run_json(&[
        "workholding",
        "add-plate",
        p,
        "--setup",
        "setup_1",
        "--preset",
        "smw-20mm",
        "--pattern",
        "checkerboard",
        "--json",
    ]);
    let plate_id = plate_resp["fixture_id"].as_str().unwrap().to_string();

    // Invalid pin slot (0,0 is threaded on checkerboard) rejected without mutating `.chip.toml`
    let before_bad_pin = std::fs::read(&proj_path).unwrap();
    let bad_pin = run_from_args([
        "chipcutter",
        "workholding",
        "add-pin",
        p,
        "--setup",
        "setup_1",
        "--fixture",
        &plate_id,
        "--grid",
        "0,0",
        "--json",
    ]);
    assert_ne!(bad_pin.exit_code, 0, "invalid plate pin slot must fail");
    assert_eq!(
        std::fs::read(&proj_path).unwrap(),
        before_bad_pin,
        "invalid plate pin slot must leave .chip.toml unchanged"
    );

    // Add valid pin (-1, 0) & anchor WCS to it
    let pin_resp = run_json(&[
        "workholding",
        "add-pin",
        p,
        "--setup",
        "setup_1",
        "--fixture",
        &plate_id,
        "--grid",
        "-1,0",
        "--reference-datum",
        "--json",
    ]);
    let pin_id = pin_resp["pin_id"].as_str().unwrap().to_string();
    run_json(&[
        "setup",
        "set-wcs",
        p,
        "--setup",
        "setup_1",
        "--origin",
        "fixture-pin",
        "--fixture",
        &plate_id,
        "--pin",
        &pin_id,
        "--json",
    ]);

    // Link plate to a shared keep-out region linked to setup_2's op
    run_json(&[
        "keepout",
        "add",
        p,
        "--id",
        "ko_plate",
        "--name",
        "Plate Keep-Out",
        "--fixtures",
        &plate_id,
        "--json",
    ]);
    run_json(&[
        "keepout",
        "link",
        p,
        "--setup",
        "setup_2",
        "--op",
        "op_s2_face",
        "--id",
        "ko_plate",
        "--json",
    ]);

    // Proof via ProjectSession that RemovePlateHardware also resets FixtureDatumPin WCS & dirties carryover
    {
        let mut doc = ProjectDocument::load_from_path(&proj_path).unwrap();
        doc.setups[1].operations[0].runtime_status = OperationStatus::Clean;
        let plate_idx = doc.setups[0]
            .fixtures
            .iter()
            .position(|f| f.id == plate_id)
            .unwrap();
        let mut session = ProjectSession::new(doc);
        let CommandOutcome::PlateHardwareRemoved {
            cleared_wcs_pin_datum,
            invalidated_setup_ids,
            ..
        } = session
            .execute(ProjectCommand::RemovePlateHardware {
                setup_idx: 0,
                fixture_idx: plate_idx,
                hardware_id: pin_id.clone(),
            })
            .unwrap()
        else {
            panic!("expected PlateHardwareRemoved");
        };
        assert!(cleared_wcs_pin_datum);
        assert!(invalidated_setup_ids.contains(&"setup_2".to_string()));
        assert!(matches!(
            session.doc().setups[0].wcs.origin,
            WcsOriginMode::StockBoxPoint { .. }
        ));
    }

    // Now test CLI `workholding remove`: prunes keepout refs, resets WCS FixtureDatumPin, & dirties setup_2!
    let rm_resp = run_json(&[
        "workholding",
        "remove",
        p,
        "--setup",
        "setup_1",
        "--id",
        &plate_id,
        "--json",
    ]);
    assert_eq!(rm_resp["cleared_wcs_pin_datum"], true);
    let rm_inv_ops: Vec<&str> = rm_resp["invalidated_op_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(
        rm_inv_ops.contains(&"op_s2_face"),
        "removing plate fixture must invalidate cross-setup keep-out & carryover op_s2_face: {rm_inv_ops:?}"
    );
    let doc_after_rm = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert!(matches!(
        doc_after_rm.setups[0].wcs.origin,
        WcsOriginMode::StockBoxPoint { .. }
    ));
    assert!(
        !doc_after_rm
            .avoid_region("ko_plate")
            .unwrap()
            .fixture_ids
            .contains(&plate_id),
        "removing fixture must prune its ID from shared keep-out regions"
    );

    // 3. D4: Repeated Flip-Jig & Soft-Jaw wizard invocations allocate unique Setup IDs & auto-pick tools!
    let fj1 = run_json(&[
        "workholding",
        "flip-jig",
        p,
        "--setup",
        "setup_1",
        "--no-spoilboard",
        "--json",
    ]);
    let fj2 = run_json(&[
        "workholding",
        "flip-jig",
        p,
        "--setup",
        "setup_1",
        "--no-spoilboard",
        "--json",
    ]);
    assert_ne!(
        fj1["setup2_id"], fj2["setup2_id"],
        "repeated flip-jig wizard runs must allocate unique setup IDs"
    );

    let sj1 = run_json(&[
        "workholding",
        "soft-jaws",
        p,
        "--setup",
        "setup_1",
        "--add-setup",
        "--json",
    ]);
    let sj2 = run_json(&[
        "workholding",
        "soft-jaws",
        p,
        "--setup",
        "setup_1",
        "--add-setup",
        "--json",
    ]);
    assert_ne!(
        sj1["added_setup_id"], sj2["added_setup_id"],
        "repeated soft-jaws wizard runs must allocate unique setup IDs"
    );
    let doc_wiz = ProjectDocument::load_from_path(&proj_path).unwrap();
    let sj_setup = doc_wiz
        .setups
        .iter()
        .find(|s| s.id == sj1["added_setup_id"].as_str().unwrap())
        .unwrap();
    assert!(
        sj_setup.operations.iter().any(|op| op.tool_id.is_some()),
        "soft-jaws wizard must auto-pick a compatible tool"
    );

    // 4. D5: `setup pattern-parts --mode mirror-xy` + `setup nest-sheet` + `--clear` + `set-part-pose` JSON parity
    let mxy = run_json(&[
        "setup",
        "pattern-parts",
        p,
        "--setup",
        "setup_1",
        "--mode",
        "mirror-xy",
        "--offset",
        "90",
        "--json",
    ]);
    assert_eq!(mxy["mode"], "mirror-xy");
    assert_eq!(mxy["pattern_ids"].as_array().unwrap().len(), 3);
    assert_eq!(mxy["derived_count"], 3);

    run_json(&[
        "setup",
        "nest-sheet",
        p,
        "--setup",
        "setup_1",
        "--sheet-width",
        "400",
        "--sheet-height",
        "300",
        "--qty",
        "model_1=2",
        "--json",
    ]);
    let cleared = run_json(&[
        "setup",
        "pattern-parts",
        p,
        "--setup",
        "setup_1",
        "--clear",
        "--json",
    ]);
    assert_eq!(cleared["sheet_nest_cleared"], true);
    let doc_final = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert!(doc_final.setups[0].sheet_nest.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}
