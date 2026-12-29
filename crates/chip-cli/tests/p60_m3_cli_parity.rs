#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Track 3B (`p60-m3`) integration tests covering:
//! 1. All 18 newly added CLI commands (success + structured fault rejection).
//! 2. `advisor fix --op` Decision 2 Option A (`--op` is strictly a scope filter; `--all` is
//!    required for Warning/Info fixes).
//! 3. Canonical `chip_project::reports::*` DTO round-trips (`generate`, `ClExportBundle`,
//!    `simulate`, `build_summary.json`, `advisor fix`, `verify-gcode`).
//! 4. Canonical `FixtureBody::default_*` defaults and `Auto` backend defaults across `simulate`,
//!    `build`, and `verify-gcode`.

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use chip_cam::{FixtureBody, FixtureKind};
use chip_cli::{Cli, run_from_args};
use chip_project::{
    ModelRole, ProjectDocument,
    reports::{
        AdvisorFixReportJson, BuildSummaryJson, ClExportBundle, GenerateReportJson,
        ProjectSimReportJson, VerifyGcodeReportJson,
    },
};
use clap::CommandFactory;
use serde_json::Value;

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let seq = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "chipcutter_p60_m3b_{label}_{}_{}",
            std::process::id(),
            seq
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run_ok(args: &[&str]) -> String {
    let mut argv = Vec::with_capacity(args.len() + 1);
    argv.push("chipcutter");
    argv.extend_from_slice(args);
    let out = run_from_args(argv);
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

fn run_fail(args: &[&str]) -> String {
    let mut argv = Vec::with_capacity(args.len() + 1);
    argv.push("chipcutter");
    argv.extend_from_slice(args);
    let out = run_from_args(argv);
    assert_ne!(
        out.exit_code,
        0,
        "command `chipcutter {}` unexpectedly succeeded:\nSTDOUT:\n{}\nSTDERR:\n{}",
        args.join(" "),
        out.stdout,
        out.stderr
    );
    format!("{}\n{}", out.stdout, out.stderr)
}

fn run_json(args: &[&str]) -> Value {
    let raw = run_ok(args);
    serde_json::from_str(&raw).unwrap_or_else(|e| {
        panic!(
            "invalid JSON from `chipcutter {}`: {e}\nRAW:\n{raw}",
            args.join(" ")
        )
    })
}

fn create_pure2d_project(dir: &Path, cfg_dir: &Path, name: &str) -> PathBuf {
    let proj_path = dir.join(format!("{name}.chip.toml"));
    let p = proj_path.to_str().unwrap();
    let cfg = cfg_dir.to_str().unwrap();
    run_json(&[
        "project",
        "new",
        p,
        "--name",
        name,
        "--machine",
        "generic",
        "--config-dir",
        cfg,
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
    proj_path
}

#[test]
fn p60_m3b_workholding_7_new_commands_success_and_faults() {
    let tmp = TempDirGuard::new("workholding_7");
    let cfg_dir = tmp.path().join("cfg");
    std::fs::create_dir_all(&cfg_dir).unwrap();
    let proj_path = create_pure2d_project(tmp.path(), &cfg_dir, "wh_job");
    let p = proj_path.to_str().unwrap();

    // Add clamp + spoilboard + modular fixture plate so we can test edit/duplicate/reorder/auto-avoid/plate hw
    let clamp = run_json(&[
        "workholding",
        "add-clamp",
        p,
        "--x",
        "-10",
        "--y",
        "15",
        "--json",
    ]);
    let clamp_id = clamp["fixture_id"].as_str().unwrap().to_string();

    let plate = run_json(&[
        "workholding",
        "add-plate",
        p,
        "--preset",
        "smw-20mm",
        "--json",
    ]);
    let plate_id = plate["fixture_id"].as_str().unwrap().to_string();

    // 1. workholding edit (success + fault)
    let edited = run_json(&[
        "workholding",
        "edit",
        p,
        "--id",
        &clamp_id,
        "--name",
        "Front Toe Clamp",
        "--clearance",
        "2.5",
        "--yaw",
        "45",
        "--offset",
        "-12,18",
        "--z-offset",
        "1.5",
        "--enabled",
        "false",
        "--json",
    ]);
    assert_eq!(edited["changed"], true);
    assert_eq!(edited["fixture_name"], "Front Toe Clamp");
    assert_eq!(edited["enabled"], false);
    assert!((edited["clearance_margin_mm"].as_f64().unwrap() - 2.5).abs() < 1e-6);

    // Fault: unknown fixture ID and unsupported --rotate on ToeClamp
    run_fail(&["workholding", "edit", p, "--id", "no_such_fixture"]);
    run_fail(&[
        "workholding",
        "edit",
        p,
        "--id",
        &clamp_id,
        "--rotate",
        "0,0,90",
    ]);

    // 2. workholding duplicate (success + fault)
    let dup = run_json(&["workholding", "duplicate", p, "--id", &clamp_id, "--json"]);
    let dup_id = dup["fixture_id"].as_str().unwrap().to_string();
    assert_ne!(dup_id, clamp_id);
    assert!(dup["fixture_name"].as_str().unwrap().contains("(Copy)"));
    run_fail(&["workholding", "duplicate", p, "--id", "missing_fix"]);

    // 3. workholding reorder (success + fault)
    let reordered = run_json(&[
        "workholding",
        "reorder",
        p,
        "--id",
        &plate_id,
        "--to",
        "0",
        "--json",
    ]);
    assert_eq!(reordered["to_index"], 0);
    assert_eq!(reordered["fixture_order"][0], plate_id);
    run_fail(&["workholding", "reorder", p, "--id", &plate_id, "--to", "99"]);

    // 4. workholding set-auto-avoid (success + no-op + fault)
    let aa_on = run_json(&[
        "workholding",
        "set-auto-avoid",
        p,
        "--enabled",
        "false",
        "--json",
    ]);
    assert_eq!(aa_on["auto_avoid_fixtures_on_rapids"], false);
    let aa_noop = run_json(&[
        "workholding",
        "set-auto-avoid",
        p,
        "--enabled",
        "false",
        "--json",
    ]);
    assert_eq!(aa_noop["changed"], false);
    let aa_back = run_json(&[
        "workholding",
        "set-auto-avoid",
        p,
        "--enabled",
        "true",
        "--json",
    ]);
    assert_eq!(aa_back["auto_avoid_fixtures_on_rapids"], true);
    assert_eq!(aa_back["changed"], true);
    run_fail(&[
        "workholding",
        "set-auto-avoid",
        p,
        "--setup",
        "missing_setup",
        "--enabled",
        "true",
    ]);

    // Add pin & plate clamp so we can test edit-pin, edit-plate-clamp, and remove --hardware-id
    let pin = run_json(&[
        "workholding",
        "add-pin",
        p,
        "--fixture",
        &plate_id,
        "--grid",
        "1,0",
        "--snap",
        "--json",
    ]);
    let pin_id = pin["pin_id"].as_str().unwrap().to_string();

    let pclamp = run_json(&[
        "workholding",
        "add-plate-clamp",
        p,
        "--fixture",
        &plate_id,
        "--grid",
        "0,0",
        "--snap",
        "--json",
    ]);
    let pclamp_id = pclamp["clamp_id"].as_str().unwrap().to_string();

    // 5. workholding edit-pin (success + fault)
    let epin = run_json(&[
        "workholding",
        "edit-pin",
        p,
        "--fixture",
        &plate_id,
        "--pin",
        &pin_id,
        "--grid",
        "1,2",
        "--snap",
        "--protrusion",
        "8.5",
        "--name",
        "Datum Pin A",
        "--reference-datum",
        "true",
        "--json",
    ]);
    assert_eq!(epin["changed"], true);
    assert_eq!(epin["pin_name"], "Datum Pin A");
    assert_eq!(epin["is_reference_datum"], true);
    assert!((epin["protrusion_mm"].as_f64().unwrap() - 8.5).abs() < 1e-6);
    run_fail(&[
        "workholding",
        "edit-pin",
        p,
        "--fixture",
        &plate_id,
        "--pin",
        "no_such_pin",
        "--protrusion",
        "5",
    ]);
    run_fail(&[
        "workholding",
        "edit-pin",
        p,
        "--fixture",
        &plate_id,
        "--pin",
        &pin_id,
        "--diameter",
        "-2",
    ]);

    // 6. workholding edit-plate-clamp (success + fault)
    let eclamp = run_json(&[
        "workholding",
        "edit-plate-clamp",
        p,
        "--fixture",
        &plate_id,
        "--clamp",
        &pclamp_id,
        "--grid",
        "2,0",
        "--snap",
        "--yaw",
        "180",
        "--strap",
        "40x14x8",
        "--nose",
        "7.5",
        "--name",
        "Left Edge Clamp",
        "--json",
    ]);
    assert_eq!(eclamp["changed"], true);
    assert_eq!(eclamp["clamp_name"], "Left Edge Clamp");
    assert!((eclamp["yaw_deg"].as_f64().unwrap() - 180.0).abs() < 1e-6);
    assert!((eclamp["nose_overhang_mm"].as_f64().unwrap() - 7.5).abs() < 1e-6);
    run_fail(&[
        "workholding",
        "edit-plate-clamp",
        p,
        "--fixture",
        &plate_id,
        "--clamp",
        "no_such_clamp",
        "--yaw",
        "90",
    ]);
    run_fail(&[
        "workholding",
        "edit-plate-clamp",
        p,
        "--fixture",
        &plate_id,
        "--clamp",
        &pclamp_id,
        "--nose",
        "0",
    ]);

    // 7. workholding remove --hardware-id (and --pin-id / --clamp-id aliases + faults)
    let rm_pin = run_json(&[
        "workholding",
        "remove",
        p,
        "--id",
        &plate_id,
        "--pin-id",
        &pin_id,
        "--json",
    ]);
    assert_eq!(rm_pin["removed_hardware_id"], pin_id);

    let rm_clamp = run_json(&[
        "workholding",
        "remove",
        p,
        "--id",
        &plate_id,
        "--clamp-id",
        &pclamp_id,
        "--json",
    ]);
    assert_eq!(rm_clamp["removed_hardware_id"], pclamp_id);

    // Faults: already removed hardware ID and non-plate fixture
    run_fail(&[
        "workholding",
        "remove",
        p,
        "--id",
        &plate_id,
        "--hardware-id",
        &pin_id,
    ]);
    run_fail(&[
        "workholding",
        "remove",
        p,
        "--id",
        &clamp_id,
        "--hardware-id",
        "pin_1",
    ]);
}

#[test]
fn p60_m3b_op_keepout_sketch_project_11_new_commands_success_and_faults() {
    let tmp = TempDirGuard::new("op_ko_sk_proj_11");
    let cfg_dir = tmp.path().join("cfg");
    std::fs::create_dir_all(&cfg_dir).unwrap();
    let cfg = cfg_dir.to_str().unwrap();
    let proj_path = create_pure2d_project(tmp.path(), &cfg_dir, "author_11");
    let p = proj_path.to_str().unwrap();

    // ── Sketch (5): create 2 sketches, add rect, duplicate-entity, edit, duplicate, reorder, remove ──
    run_json(&[
        "sketch",
        "create",
        p,
        "--name",
        "Primary Sketch",
        "--id",
        "sk_a",
        "--setup",
        "setup_1",
        "--json",
    ]);
    run_json(&[
        "sketch", "add-rect", p, "--sketch", "sk_a", "--id", "rect_1", "--width", "60", "--height",
        "40", "--json",
    ]);

    // 8. sketch duplicate-entity (success + fault)
    let dup_ent = run_json(&[
        "sketch",
        "duplicate-entity",
        p,
        "--sketch",
        "sk_a",
        "--entity",
        "rect_1",
        "--json",
    ]);
    assert_eq!(dup_ent["entity_count"], 2);
    run_fail(&[
        "sketch",
        "duplicate-entity",
        p,
        "--sketch",
        "sk_a",
        "--entity",
        "no_such_ent",
    ]);

    // 9. sketch edit (success + fault)
    let edit_sk = run_json(&[
        "sketch",
        "edit",
        p,
        "--sketch",
        "sk_a",
        "--name",
        "Primary Sketch Renamed",
        "--visible",
        "false",
        "--cut-depth",
        "4.5",
        "--z-offset",
        "-0.5",
        "--json",
    ]);
    assert_eq!(edit_sk["changed"], true);
    assert_eq!(edit_sk["name"], "Primary Sketch Renamed");
    assert_eq!(edit_sk["visible"], false);
    assert!((edit_sk["cut_depth_default_mm"].as_f64().unwrap() - 4.5).abs() < 1e-6);
    run_fail(&["sketch", "edit", p, "--sketch", "no_such_sk", "--name", "X"]);
    run_fail(&["sketch", "edit", p, "--sketch", "sk_a", "--name", "   "]);

    // 10. sketch duplicate (success + fault)
    let dup_sk = run_json(&["sketch", "duplicate", p, "--sketch", "sk_a", "--json"]);
    let sk_b_id = dup_sk["sketch_id"].as_str().unwrap().to_string();
    assert_ne!(sk_b_id, "sk_a");
    assert_eq!(dup_sk["entity_count"], 2);
    run_fail(&["sketch", "duplicate", p, "--sketch", "missing_sk"]);

    // 11. sketch reorder (success + fault)
    let reord_sk = run_json(&[
        "sketch", "reorder", p, "--sketch", &sk_b_id, "--to", "0", "--json",
    ]);
    assert_eq!(reord_sk["to_index"], 0);
    assert_eq!(reord_sk["sketch_order"][0], sk_b_id);
    run_fail(&["sketch", "reorder", p, "--sketch", &sk_b_id, "--to", "99"]);

    // 12. sketch remove (success + fault)
    let rm_sk = run_json(&["sketch", "remove", p, "--sketch", &sk_b_id, "--json"]);
    assert_eq!(rm_sk["removed_sketch_id"], sk_b_id);
    assert_eq!(rm_sk["remaining_sketches"], 1);
    run_fail(&["sketch", "remove", p, "--sketch", &sk_b_id]);

    // ── Operations (2): set-tabs & materialize-preset ──
    run_json(&[
        "op",
        "add",
        p,
        "--strategy",
        "contour-2d",
        "--id",
        "op_contour",
        "--tool",
        "T1",
        "--config-dir",
        cfg,
        "--rpm",
        "12000",
        "--json",
    ]);
    run_json(&[
        "op",
        "add",
        p,
        "--strategy",
        "pocket-2d",
        "--id",
        "op_pocket",
        "--tool",
        "T1",
        "--config-dir",
        cfg,
        "--json",
    ]);

    // 13. op set-tabs (automatic + manual + clear + faults)
    let tabs_auto = run_json(&[
        "op",
        "set-tabs",
        p,
        "--op",
        "op_contour",
        "--enabled",
        "true",
        "--count",
        "6",
        "--json",
    ]);
    assert_eq!(tabs_auto["tab_count"], 6);
    assert_eq!(tabs_auto["changed"], true);

    let tabs_manual = run_json(&[
        "op",
        "set-tabs",
        p,
        "--op",
        "op_contour",
        "--placement",
        "manual",
        "--manual-anchors-json",
        r#"[{"contour_index":0,"s_norm":0.25,"world_point_mm":[10.0,0.0,-5.0]},{"contour_index":0,"s_norm":0.75,"world_point_mm":[-10.0,0.0,-5.0]}]"#,
        "--json",
    ]);
    assert_eq!(tabs_manual["tab_count"], 2);
    assert_eq!(tabs_manual["changed"], true);

    let tabs_cleared = run_json(&[
        "op",
        "set-tabs",
        p,
        "--op",
        "op_contour",
        "--clear-anchors",
        "--json",
    ]);
    assert_eq!(tabs_cleared["tab_count"], 0);

    // Faults: non-contour strategy & empty update
    run_fail(&[
        "op",
        "set-tabs",
        p,
        "--op",
        "op_pocket",
        "--enabled",
        "true",
    ]);
    run_fail(&["op", "set-tabs", p, "--op", "op_contour"]);

    // 14. op materialize-preset (success + fault)
    let mat_preset = run_json(&[
        "op",
        "materialize-preset",
        p,
        "--op",
        "op_contour",
        "--max-spindle-rpm",
        "18000",
        "--config-dir",
        cfg,
        "--json",
    ]);
    assert!(!mat_preset["preset_id"].as_str().unwrap().is_empty());
    let doc_after_mat = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert!(
        doc_after_mat.setups[0].operations[0]
            .feed_overrides
            .spindle_rpm
            .is_none(),
        "materialize-preset must clear manual feed_overrides"
    );
    // Fault: non-positive max-spindle-rpm
    run_fail(&[
        "op",
        "materialize-preset",
        p,
        "--op",
        "op_contour",
        "--max-spindle-rpm",
        "-500",
    ]);

    // ── Keep-Outs (3): reorder, detach, promote ──
    let ko1 = run_json(&[
        "keepout",
        "add",
        p,
        "--name",
        "First Zone",
        "--sketches",
        "sk_a/entity/rect_1",
        "--json",
    ]);
    let ko1_id = ko1["keepout"]["id"].as_str().unwrap().to_string();
    let ko2 = run_json(&[
        "keepout",
        "add",
        p,
        "--name",
        "Second Zone",
        "--sketches",
        "sk_a/entity/rect_1",
        "--json",
    ]);
    let ko2_id = ko2["keepout"]["id"].as_str().unwrap().to_string();

    // 15. keepout reorder (success + fault)
    let reord_ko = run_json(&[
        "keepout", "reorder", p, "--id", &ko2_id, "--to", "0", "--json",
    ]);
    assert_eq!(reord_ko["to_index"], 0);
    assert_eq!(reord_ko["keepout_order"][0], ko2_id);
    run_fail(&["keepout", "reorder", p, "--id", &ko2_id, "--to", "99"]);

    // Link ko1 to op_pocket so we can detach -> local -> promote round-trip!
    run_json(&[
        "keepout",
        "link",
        p,
        "--id",
        &ko1_id,
        "--op",
        "op_pocket",
        "--json",
    ]);

    // 16. keepout detach (success + fault when not linked)
    let detached = run_json(&[
        "keepout",
        "detach",
        p,
        "--id",
        &ko1_id,
        "--op",
        "op_pocket",
        "--json",
    ]);
    assert_eq!(detached["keepout_id"], ko1_id);
    run_fail(&["keepout", "detach", p, "--id", &ko1_id, "--op", "op_pocket"]);

    // 17. keepout promote (success + fault when local keep-out is empty)
    let promoted = run_json(&[
        "keepout",
        "promote",
        p,
        "--op",
        "op_pocket",
        "--name",
        "Promoted Zone",
        "--json",
    ]);
    assert_eq!(promoted["name"], "Promoted Zone");
    assert_ne!(promoted["keepout_id"].as_str().unwrap(), ko1_id);
    run_fail(&["keepout", "promote", p, "--op", "op_contour"]);

    // ── Project (1): edit-model ──
    let step_path = tmp.path().join("sample.step");
    run_ok(&["generate-sample-step", step_path.to_str().unwrap()]);
    run_json(&[
        "project",
        "add-model",
        p,
        step_path.to_str().unwrap(),
        "--id",
        "m_part",
        "--role",
        "part",
        "--json",
    ]);

    // 18. project edit-model (success + clear + faults)
    let edited_model = run_json(&[
        "project",
        "edit-model",
        p,
        "--id",
        "m_part",
        "--role",
        "fixture",
        "--mesh-units",
        "in",
        "--json",
    ]);
    assert_eq!(edited_model["changed"], true);
    assert_eq!(edited_model["role"], "fixture");
    assert_eq!(edited_model["unit_override"], "inch");

    let cleared_units = run_json(&[
        "project",
        "edit-model",
        p,
        "--id",
        "m_part",
        "--role",
        "part",
        "--mesh-units",
        "auto",
        "--json",
    ]);
    assert_eq!(cleared_units["changed"], true);
    assert!(cleared_units.get("unit_override").is_none());
    let reloaded = ProjectDocument::load_from_path(&proj_path).unwrap();
    assert_eq!(reloaded.models[0].role, ModelRole::Part);
    assert_eq!(reloaded.models[0].unit_override, None);

    // Faults: unknown model ID & invalid role
    run_fail(&[
        "project",
        "edit-model",
        p,
        "--id",
        "no_such_model",
        "--role",
        "part",
    ]);
    run_fail(&[
        "project",
        "edit-model",
        p,
        "--id",
        "m_part",
        "--role",
        "invalid_role",
    ]);
}

#[test]
fn p60_m3b_advisor_fix_op_option_a_and_canonical_dtos_and_defaults() {
    let tmp = TempDirGuard::new("advisor_dtos_defaults");
    let cfg_dir = tmp.path().join("cfg");
    std::fs::create_dir_all(&cfg_dir).unwrap();
    let cfg = cfg_dir.to_str().unwrap();
    let proj_path = create_pure2d_project(tmp.path(), &cfg_dir, "dto_job");
    let p = proj_path.to_str().unwrap();

    // Verify canonical fixture & backend defaults directly on clap Command metadata
    let cmd = Cli::command();
    let find_default = |path: &[&str], arg_name: &str| -> String {
        let mut cur = &cmd;
        for seg in path {
            cur = cur
                .get_subcommands()
                .find(|s| s.get_name() == *seg)
                .unwrap_or_else(|| panic!("subcommand '{seg}' missing"));
        }
        let arg = cur
            .get_arguments()
            .find(|a| a.get_id().as_str() == arg_name || a.get_long() == Some(arg_name))
            .unwrap_or_else(|| panic!("arg '{arg_name}' missing on {path:?}"));
        arg.get_default_values()
            .first()
            .unwrap()
            .to_string_lossy()
            .into_owned()
    };
    assert_eq!(find_default(&["simulate"], "backend"), "auto");
    assert_eq!(find_default(&["build"], "backend"), "auto");
    assert_eq!(find_default(&["verify-gcode"], "backend"), "auto");
    assert_eq!(
        find_default(&["workholding", "add-model"], "clearance")
            .parse::<f64>()
            .unwrap(),
        FixtureBody::default_imported_model("", "", "")
            .clearance_margin
            .value_mm
    );
    assert_eq!(
        find_default(&["workholding", "add-spoilboard"], "clearance")
            .parse::<f64>()
            .unwrap(),
        FixtureBody::default_spoilboard("", "")
            .clearance_margin
            .value_mm
    );

    // Build a simple valid Pure-2D job with a custom tool preset mismatch (Warning-only finding!)
    run_json(&[
        "tools",
        "add",
        "--project",
        p,
        "--id",
        "t_al_only",
        "--number",
        "21",
        "--name",
        "6mm Al Flat",
        "--type",
        "flat",
        "--diameter",
        "6.0",
        "--flutes",
        "3",
        "--stickout",
        "22.0",
        "--json",
    ]);
    run_json(&[
        "tools",
        "add-preset",
        "--project",
        p,
        "--tool",
        "t_al_only",
        "--id",
        "al_6061",
        "--material-id",
        "aluminum-6061-t6",
        "--derive",
        "--json",
    ]);
    run_json(&[
        "sketch",
        "create",
        p,
        "--name",
        "Pocket Sketch",
        "--id",
        "sk_1",
        "--setup",
        "setup_1",
        "--json",
    ]);
    run_json(&[
        "sketch", "add-rect", p, "--sketch", "sk_1", "--id", "r_1", "--x", "60", "--y", "40",
        "--width", "30", "--height", "20", "--json",
    ]);
    run_json(&["sketch", "rebuild", p, "--sketch", "sk_1", "--json"]);
    run_json(&[
        "op",
        "add",
        p,
        "--strategy",
        "pocket-2d",
        "--id",
        "op_warn",
        "--tool",
        "t_al_only",
        "--preset",
        "al_6061",
        "--config-dir",
        cfg,
        "--top",
        "stock_top",
        "--bottom",
        "stock_top-2",
        "--stepdown",
        "1.0",
        "--json",
    ]);
    run_json(&[
        "op",
        "select",
        p,
        "--op",
        "op_warn",
        "--sketches",
        "sk_1/entity/r_1",
        "--json",
    ]);

    // Switch material to machinable-wax WITHOUT --apply-presets -> Warning-only preset mismatch!
    run_json(&[
        "project",
        "set-properties",
        p,
        "--material",
        "machinable-wax",
        "--json",
    ]);

    // Decision 2 Option A: `advisor fix --op op_warn` WITHOUT `--all` must NOT apply Warning fixes!
    let fix_op_only_raw = run_ok(&["advisor", "fix", p, "--op", "op_warn", "--json"]);
    let fix_op_only: AdvisorFixReportJson =
        serde_json::from_str(&fix_op_only_raw).expect("canonical AdvisorFixReportJson");
    assert_eq!(fix_op_only.before_critical_count, 0);
    assert!(fix_op_only.before_warning_count >= 1);
    assert_eq!(
        fix_op_only.applied_count, 0,
        "--op without --all must NOT apply Warning/Info fixes (Option A)"
    );
    assert!(
        fix_op_only.skipped_count >= 1,
        "skipped_count must reflect skipped non-critical fixable findings"
    );
    assert_eq!(
        fix_op_only.after_warning_count, fix_op_only.before_warning_count,
        "warning must remain untouched without --all"
    );
    assert!(fix_op_only.before_report.is_some());
    assert!(fix_op_only.after_report.is_some());

    // Now WITH `--op op_warn --all`, the warning fix MUST be applied!
    let fix_op_all_raw = run_ok(&["advisor", "fix", p, "--op", "op_warn", "--all", "--json"]);
    let fix_op_all: AdvisorFixReportJson =
        serde_json::from_str(&fix_op_all_raw).expect("canonical AdvisorFixReportJson");
    assert!(fix_op_all.applied_count >= 1);
    assert!(fix_op_all.after_warning_count < fix_op_all.before_warning_count);

    // Canonical GenerateReportJson + ClExportBundle
    let cl_path = tmp.path().join("bundle.cl.json");
    let gen_raw = run_ok(&[
        "generate",
        p,
        "--emit-cl",
        cl_path.to_str().unwrap(),
        "--json",
    ]);
    let gen_rep: GenerateReportJson =
        serde_json::from_str(&gen_raw).expect("canonical GenerateReportJson");
    assert!(gen_rep.passed);
    assert_eq!(gen_rep.generated_count, 1);
    assert!(gen_rep.total_est_time_sec > 0.0);
    assert!(gen_rep.operations[0].summary.linear_move_count > 0);

    let cl_bundle: ClExportBundle =
        serde_json::from_str(&std::fs::read_to_string(&cl_path).unwrap())
            .expect("canonical ClExportBundle");
    let expected_key = ClExportBundle::op_key("setup_1", "op_warn");
    assert!(cl_bundle.operations.contains_key(&expected_key));
    assert!(cl_bundle.find_operation("setup_1", "op_warn").is_some());

    // Canonical ProjectSimReportJson
    let sim_raw = run_ok(&["simulate", p, "--all-setups", "--json"]);
    let sim_rep: ProjectSimReportJson =
        serde_json::from_str(&sim_raw).expect("canonical ProjectSimReportJson");
    assert!(sim_rep.passed);
    assert!(sim_rep.all_setups);
    assert!(sim_rep.multi_setup.is_some());
    assert!(!sim_rep.setups[0].backend.adapter_name.is_empty());

    // Canonical BuildSummaryJson (single `byte_count`, no duplicate `byte_len`)
    let out_dir = tmp.path().join("build_out");
    run_ok(&[
        "build",
        p,
        "--post",
        "grblhal_atc",
        "-o",
        out_dir.to_str().unwrap(),
    ]);
    let summary_text = std::fs::read_to_string(out_dir.join("build_summary.json")).unwrap();
    assert!(
        !summary_text.contains("\"byte_len\""),
        "build_summary.json must use canonical `byte_count` only, never duplicate `byte_len`"
    );
    let build_sum: BuildSummaryJson =
        serde_json::from_str(&summary_text).expect("canonical BuildSummaryJson");
    assert_eq!(build_sum.file_count, build_sum.files.len());
    assert!(!build_sum.output_dir.is_empty());
    assert_eq!(build_sum.files[0].setup_id, "setup_1");
    assert!(build_sum.files[0].byte_count > 0);
    assert!(!build_sum.files[0].path.is_empty());

    // Canonical VerifyGcodeReportJson on the emitted G-code file
    let nc_path = out_dir.join(&build_sum.files[0].filename);
    let vg_raw = run_ok(&[
        "verify-gcode",
        nc_path.to_str().unwrap(),
        "--tool",
        "T21=flat:6:flute=18:stickout=22",
        "--stock-bounds",
        "0,0,-10,120,80,0",
        "--json",
    ]);
    let vg_rep: VerifyGcodeReportJson =
        serde_json::from_str(&vg_raw).expect("canonical VerifyGcodeReportJson");
    assert!(vg_rep.passed);
    assert_eq!(
        vg_rep.passed_strict,
        vg_rep.passed && vg_rep.warning_count == 0
    );
    assert_eq!(vg_rep.critical_error_count, 0);
    assert_eq!(vg_rep.fallback_warning_count, 0);
    assert!(vg_rep.removed_volume_mm3 > 0.0);

    // Check fixture default construction matches canonical `FixtureBody::default_spoilboard`
    let sp = run_json(&["workholding", "add-spoilboard", p, "--json"]);
    let reloaded = ProjectDocument::load_from_path(&proj_path).unwrap();
    let sp_fix = reloaded.setups[0]
        .fixtures
        .iter()
        .find(|f| f.id == sp["fixture_id"].as_str().unwrap())
        .unwrap();
    let canon_sp = FixtureBody::default_spoilboard("", "");
    assert!((sp_fix.clearance_margin.value_mm - canon_sp.clearance_margin.value_mm).abs() < 1e-9);
    assert!((sp_fix.allowed_overcut.value_mm - canon_sp.allowed_overcut.value_mm).abs() < 1e-9);
    assert!(matches!(sp_fix.kind, FixtureKind::Spoilboard { .. }));
}
