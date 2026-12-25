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
