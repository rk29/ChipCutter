#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Phase 54 (`p54-m3`) integration tests covering every new and extended CLI inspection &
//! measurement subcommand/flag in both `--json` and human-readable text output, plus single-fault
//! negative exit-code & structured error-code paths.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use chip_cli::run_from_args;
use serde_json::Value;

struct TempTestDir(PathBuf);

impl TempTestDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "chipcutter_p54_m3_{tag}_{}_{}",
            std::process::id(),
            n
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run_ok(args: &[&str]) -> String {
    let mut argv = Vec::with_capacity(args.len() + 1);
    argv.push("chipcutter");
    argv.extend_from_slice(args);
    let out = run_from_args(argv);
    assert!(
        out.success(),
        "expected exit 0 for `chipcutter {}`, got {}\nstdout:\n{}\nstderr:\n{}",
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
            "failed to parse JSON from `chipcutter {}`: {e}\nstdout:\n{stdout}",
            args.join(" ")
        )
    })
}

fn run_fail_json(args: &[&str]) -> Value {
    let mut argv = Vec::with_capacity(args.len() + 1);
    argv.push("chipcutter");
    argv.extend_from_slice(args);
    let out = run_from_args(argv);
    assert!(
        !out.success(),
        "expected non-zero exit for `chipcutter {}`, got 0\nstdout:\n{}",
        args.join(" "),
        out.stdout
    );
    serde_json::from_str(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "expected structured JSON error from `chipcutter {}`: {e}\nstdout:\n{}\nstderr:\n{}",
            args.join(" "),
            out.stdout,
            out.stderr
        )
    })
}

fn generate_tutorial(dir: &Path, slug: &str) -> (PathBuf, PathBuf) {
    let asset = dir.join(format!("{slug}.step"));
    let proj = dir.join(format!("{slug}.chip.toml"));
    run_ok(&[
        "generate-sample-step",
        asset.to_str().unwrap(),
        "--tutorial",
        slug,
        "--project-out",
        proj.to_str().unwrap(),
    ]);
    (asset, proj)
}

#[test]
fn inspect_topology_and_expand_work_in_json_and_text_with_negative_face_error() {
    let tmp = TempTestDir::new("inspect_topo");
    let step = tmp.path().join("bracket.step");
    run_ok(&[
        "generate-sample-step",
        step.to_str().unwrap(),
        "--multi-feature",
    ]);
    let s = step.to_str().unwrap();

    // JSON with --topology
    let topo = run_json(&["inspect", s, "--topology", "--json"]);
    assert_eq!(topo["kind"], "step");
    assert_eq!(topo["all_face_normals_outward"], Value::Bool(true));
    let faces = topo["faces_topology"].as_array().unwrap();
    assert!(!faces.is_empty());
    assert!(
        faces
            .iter()
            .any(|f| f["inner_loop_count"].as_u64().unwrap() >= 1)
    );
    assert!(
        faces
            .iter()
            .any(|f| f["is_periodic_surface"] == Value::Bool(true)
                && f["periodic_seam_closed"] == Value::Bool(true))
    );
    assert!(topo["cad_report"]["face_count"].as_u64().unwrap() > 0);

    // Find a planar face with inner loop to test --expand pocket_walls & coplanar
    let seed_face = faces
        .iter()
        .find(|f| f["surface_kind"] == "plane" && f["inner_loop_count"].as_u64().unwrap() >= 1)
        .unwrap()["face_id"]
        .as_u64()
        .unwrap();

    let exp_spec = format!("pocket_walls:{seed_face}");
    let exp_json = run_json(&["inspect", s, "--topology", "--expand", &exp_spec, "--json"]);
    assert_eq!(exp_json["expand_mode"], "pocket_walls");
    assert!(
        !exp_json["expanded_ids"].as_array().unwrap().is_empty(),
        "expected non-empty pocket_walls expansion"
    );
    assert_eq!(
        exp_json["topology_expansion"]["seed_face_id"].as_u64(),
        Some(seed_face)
    );

    // Text mode with --topology and --expand
    let txt = run_ok(&["inspect", s, "--topology", "--expand", &exp_spec]);
    assert!(txt.contains("Normals Check:"));
    assert!(txt.contains("Topology Faces"));
    assert!(txt.contains("Expansion (pocket_walls:"));

    // Negative: unknown face ID
    let err = run_fail_json(&["inspect", s, "--expand", "coplanar:999999", "--json"]);
    assert_eq!(err["error_code"], "unknown-face-id");
}

#[test]
fn measure_extended_cad_entities_and_negative_paths() {
    let tmp = TempTestDir::new("measure_cad");
    let step = tmp.path().join("bracket.step");
    run_ok(&[
        "generate-sample-step",
        step.to_str().unwrap(),
        "--multi-feature",
    ]);
    let s = step.to_str().unwrap();

    // Entities lists welded_vertex_count
    let ent = run_json(&["measure", s, "--entities", "--json"]);
    assert!(ent["welded_vertex_count"].as_u64().unwrap() >= 8);
    let planar_id = ent["faces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["kind"] == "plane")
        .unwrap()["face_id"]
        .as_u64()
        .unwrap()
        .to_string();

    // Single --face
    let single_face = run_json(&["measure", s, "--face", &planar_id, "--json"]);
    assert_eq!(single_face["measurement"]["kind"], "single_plane");
    assert!(single_face["report"]["suggested_bottom_z_wcs"].is_number());
    let single_face_txt = run_ok(&["measure", s, "--face", &planar_id]);
    assert!(single_face_txt.contains("ChipCutter Exact Measurement"));

    // Single --edge & pair --edges
    let edge0 = run_json(&["measure", s, "--edge", "0", "--json"]);
    assert_eq!(edge0["measurement"]["kind"], "single_edge");
    assert!(edge0["measurement"]["length_mm"].as_f64().unwrap() > 0.0);
    let edge_pair = run_json(&["measure", s, "--edges", "0,1", "--json"]);
    assert!(edge_pair["report"]["distance_3d_mm"].is_number());

    // Single --vertex & pair --vertices
    let v0 = run_json(&["measure", s, "--vertex", "0", "--json"]);
    assert_eq!(v0["measurement"]["kind"], "single_point");
    let v_pair = run_json(&["measure", s, "--vertices", "0,1", "--json"]);
    assert_eq!(v_pair["measurement"]["kind"], "point_to_point");
    assert!(v_pair["report"]["distance_3d_mm"].as_f64().unwrap() >= 0.0);
    let v_pair_txt = run_ok(&["measure", s, "--vertices", "0,1"]);
    assert!(v_pair_txt.contains("ChipCutter Exact Measurement"));

    // --mesh-point
    let mp = run_json(&["measure", s, "--mesh-point", "10.0,-5.0,2.5", "--json"]);
    assert_eq!(mp["measurement"]["kind"], "single_point");
    assert!((mp["report"]["anchor_a_wcs"][2].as_f64().unwrap() - 2.5).abs() < 1e-6);

    // Negative: unknown edge, unknown vertex
    let bad_edge = run_fail_json(&["measure", s, "--edge", "999999", "--json"]);
    assert_eq!(bad_edge["error_code"], "unknown-edge-id");
    let bad_vtx = run_fail_json(&["measure", s, "--vertex", "999999", "--json"]);
    assert_eq!(bad_vtx["error_code"], "entity-not-found");
}

#[test]
fn measure_setup_clearances_and_setup_inspect_route_through_project_query() {
    let tmp = TempTestDir::new("clearances");
    let (_asset, proj) = generate_tutorial(tmp.path(), "01-facing");
    let p = proj.to_str().unwrap();

    // Add a vise with parallels to exercise vise & parallels readouts
    run_ok(&["workholding", "add-vise", p, "--parallels"]);

    let clr = run_json(&["measure", p, "--setup-clearances", "--json"]);
    assert_eq!(clr["setup_idx"], 0);
    assert!(clr["placed_instance_count"].as_u64().unwrap() >= 1);
    assert!(clr["stock_border_margins"]["min_xy_margin_mm"].is_number());
    assert!(!clr["vise_readouts"].as_array().unwrap().is_empty());
    assert!(!clr["parallels_readouts"].as_array().unwrap().is_empty());

    let clr_txt = run_ok(&["measure", p, "--setup-clearances"]);
    assert!(clr_txt.contains("Setup Clearances:"));
    assert!(clr_txt.contains("Vise"));

    // setup inspect preserves existing keys AND exposes canonical `inspection`
    let si = run_json(&["setup", "inspect", p, "--setup", "0", "--json"]);
    assert!(si["stock_aabb_wcs"]["size"].is_array());
    assert_eq!(si["inspection"]["setup_idx"], 0);
    assert!(si["inspection"]["clearance_z_wcs"].is_number());
    let si_txt = run_ok(&["setup", "inspect", p, "--setup", "0"]);
    assert!(si_txt.contains("WCS Origin:"));

    // Negative out-of-range setup index on both commands
    let bad_clr = run_fail_json(&[
        "measure",
        p,
        "--setup-clearances",
        "--setup",
        "99",
        "--json",
    ]);
    assert_eq!(bad_clr["error_code"], "out-of-range-setup-index");
    let bad_si = run_fail_json(&["setup", "inspect", p, "--setup", "99", "--json"]);
    assert_eq!(bad_si["error_code"], "out-of-range-setup-index");
}

#[test]
fn measure_simulated_stock_caliper_probes_and_negative_faults() {
    let tmp = TempTestDir::new("sim_caliper");
    let (_asset, proj) = generate_tutorial(tmp.path(), "02-contour");
    let p = proj.to_str().unwrap();

    // Point probe (JSON & text)
    let pt = run_json(&[
        "measure",
        p,
        "--simulated-stock",
        "--stock-point",
        "30,20,0",
        "--json",
    ]);
    assert_eq!(pt["probe"]["kind"], "point");
    assert_eq!(pt["probe"]["hit"], Value::Bool(true));
    assert!(pt["probe"]["surface_z_wcs"].is_number());
    let pt_txt = run_ok(&[
        "measure",
        p,
        "--simulated-stock",
        "--stock-point",
        "30,20,0",
    ]);
    assert!(pt_txt.contains("Simulated Stock Caliper Probe"));

    // Ray probe (JSON & text)
    let ray = run_json(&[
        "measure",
        p,
        "--simulated-stock",
        "--stock-ray",
        "30,20,-50,0,0,1",
        "--engine",
        "tri-dexel",
        "--json",
    ]);
    assert_eq!(ray["probe"]["kind"], "ray");
    assert_eq!(ray["probe"]["hit"], Value::Bool(true));
    assert!(ray["probe"]["span_count"].as_u64().unwrap() >= 1);

    // Verify tabs (JSON & text)
    let tabs = run_json(&["measure", p, "--simulated-stock", "--verify-tabs", "--json"]);
    assert_eq!(tabs["probe"]["kind"], "verify_tabs");
    assert_eq!(tabs["probe"]["passed"], Value::Bool(true));
    assert!(tabs["probe"]["total_tabs"].as_u64().unwrap() >= 1);
    assert!(tabs["probe"]["min_bridge_height_mm"].as_f64().unwrap() > 0.0);
    let tabs_txt = run_ok(&["measure", p, "--simulated-stock", "--verify-tabs"]);
    assert!(tabs_txt.contains("Holding Tabs:"));

    // Groove section
    let groove = run_json(&[
        "measure",
        p,
        "--simulated-stock",
        "--groove-section",
        "0,20,60,20,0",
        "--json",
    ]);
    assert_eq!(groove["probe"]["kind"], "groove_section");
    assert!(groove["probe"]["sample_count"].as_u64().unwrap() > 0);

    // Negative: --require-existing-sim -> unsimulated-setup
    let unsim = run_fail_json(&[
        "measure",
        p,
        "--simulated-stock",
        "--stock-point",
        "30,20,0",
        "--require-existing-sim",
        "--json",
    ]);
    assert_eq!(unsim["error_code"], "unsimulated-setup");

    // Negative: zero-length ray -> zero-length-ray
    let zero_ray = run_fail_json(&[
        "measure",
        p,
        "--simulated-stock",
        "--stock-ray",
        "0,0,0,0,0,0",
        "--json",
    ]);
    assert_eq!(zero_ray["error_code"], "zero-length-ray");

    // Negative: out-of-range setup
    let bad_setup = run_fail_json(&[
        "measure",
        p,
        "--simulated-stock",
        "--setup",
        "99",
        "--stock-point",
        "0,0,0",
        "--json",
    ]);
    assert_eq!(bad_setup["error_code"], "out-of-range-setup-index");
}

#[test]
fn op_inspect_toolpath_and_generate_summary_route_through_project_query() {
    let tmp = TempTestDir::new("op_toolpath");
    let (_asset, proj) = generate_tutorial(tmp.path(), "03-pocket");
    let p = proj.to_str().unwrap();

    // generate --json emits extended Part-A4 summary fields alongside existing fields
    let gen_rep = run_json(&["generate", p, "--json"]);
    assert_eq!(gen_rep["passed"], Value::Bool(true));
    let op0 = &gen_rep["operations"][0];
    let op_id = op0["op_id"].as_str().unwrap().to_string();
    assert!(op0["bounds_min_wcs"].is_array());
    assert!(op0["bounds_max_wcs"].is_array());
    assert!(op0["segment_count"].as_u64().unwrap() > 0);

    // op inspect-toolpath --clearances --json & text
    let tp = run_json(&[
        "op",
        "inspect-toolpath",
        p,
        "--op",
        &op_id,
        "--clearances",
        "--json",
    ]);
    assert_eq!(tp["summary"]["op_id"], op_id);
    assert!(tp["distinct_z_level_count"].as_u64().unwrap() >= 1);
    assert!(tp["feed_max_mm_min"].as_f64().unwrap() > 0.0);
    let tp_txt = run_ok(&["op", "inspect-toolpath", p, "--op", &op_id, "--clearances"]);
    assert!(tp_txt.contains("Toolpath Inspection:"));
    assert!(tp_txt.contains("Z Levels"));

    // Negative: --require-generated without --cl-bundle -> ungenerated-operation
    let ungen = run_fail_json(&[
        "op",
        "inspect-toolpath",
        p,
        "--op",
        &op_id,
        "--require-generated",
        "--json",
    ]);
    assert_eq!(ungen["error_code"], "ungenerated-operation");

    // Negative: out-of-range op index
    let bad_op = run_fail_json(&["op", "inspect-toolpath", p, "--op", "99", "--json"]);
    assert_eq!(bad_op["error_code"], "out-of-range-operation-index");
}

#[test]
fn sketch_inspect_measure_pair_and_measure_sketch_pair_work() {
    let tmp = TempTestDir::new("sketch_inspect");
    let proj = tmp.path().join("sk.chip.toml");
    let p = proj.to_str().unwrap();
    let cfg = tmp.path().join("cfg");
    fs::create_dir_all(&cfg).unwrap();
    let c = cfg.to_str().unwrap();

    run_ok(&[
        "project",
        "new",
        p,
        "--pure-2d",
        "--stock-x",
        "100",
        "--stock-y",
        "80",
        "--stock-z",
        "10",
        "--config-dir",
        c,
    ]);
    run_ok(&[
        "sketch", "create", p, "--id", "sk_main", "--name", "Main", "--setup", "setup_1",
    ]);
    run_ok(&[
        "sketch",
        "add-circle",
        p,
        "--sketch",
        "sk_main",
        "--id",
        "c1",
        "--x",
        "10",
        "--y",
        "20",
        "--diameter",
        "8",
    ]);
    run_ok(&[
        "sketch",
        "add-circle",
        p,
        "--sketch",
        "sk_main",
        "--id",
        "c2",
        "--x",
        "40",
        "--y",
        "20",
        "--diameter",
        "8",
    ]);

    // sketch inspect --measure-pair c1,c2 (JSON & text)
    let sk = run_json(&[
        "sketch",
        "inspect",
        p,
        "--sketch",
        "sk_main",
        "--measure-pair",
        "c1,c2",
        "--json",
    ]);
    assert_eq!(sk["id"], "sk_main");
    assert_eq!(sk["hole_count"], 2);
    let pair = &sk["inspection"]["pair_distance"];
    assert!((pair["center_distance_mm"].as_f64().unwrap() - 30.0).abs() < 1e-4);
    assert!((pair["min_edge_distance_mm"].as_f64().unwrap() - 22.0).abs() < 1e-3);
    assert!(sk["inspection"]["resolved_plane_wcs"].is_object());

    let sk_txt = run_ok(&[
        "sketch",
        "inspect",
        p,
        "--sketch",
        "sk_main",
        "--measure-pair",
        "0,1",
    ]);
    assert!(sk_txt.contains("Pair [c1 <-> c2]"));

    // measure --sketch-pair sk_main:c1,c2
    let ms = run_json(&["measure", p, "--sketch-pair", "sk_main:c1,c2", "--json"]);
    assert!((ms["report"]["distance_xy_mm"].as_f64().unwrap() - 30.0).abs() < 1e-4);

    // Negative: out-of-range entity index & unknown sketch
    let bad_ent = run_fail_json(&[
        "sketch",
        "inspect",
        p,
        "--sketch",
        "sk_main",
        "--measure-pair",
        "0,99",
        "--json",
    ]);
    assert_eq!(bad_ent["error_code"], "entity-not-found");
    let bad_sk = run_fail_json(&["sketch", "inspect", p, "--sketch", "missing_sk", "--json"]);
    assert_eq!(bad_sk["error_code"], "sketch-not-found");
}

#[test]
fn tools_inspect_axial_caliper_and_negative_faults() {
    let tmp = TempTestDir::new("tools_inspect");
    let (_asset, proj) = generate_tutorial(tmp.path(), "01-facing");
    let p = proj.to_str().unwrap();

    let list = run_json(&["tools", "list", "--project", p, "--json"]);
    let tool_id = list["tools"][0]["id"].as_str().unwrap().to_string();

    // New positional project + --tool + repeatable --at-z form (JSON & text)
    let ti = run_json(&[
        "tools", "inspect", p, "--tool", &tool_id, "--at-z", "0.0", "--at-z", "5.0", "--at-z",
        "80.0", "--json",
    ]);
    assert_eq!(ti["id"], tool_id);
    let probes = ti["profile"]["probes"].as_array().unwrap();
    assert_eq!(probes.len(), 3);
    assert!(probes[0]["diameter_mm"].as_f64().unwrap() > 0.0);
    assert_eq!(probes[2]["zone"], "holder");
    assert!(!ti["profile"]["holder_steps"].as_array().unwrap().is_empty());

    let ti_txt = run_ok(&[
        "tools", "inspect", p, "--tool", &tool_id, "--at-z", "0.0", "--at-z", "5.0",
    ]);
    assert!(ti_txt.contains("Probe dZ=0.000 mm"));
    assert!(ti_txt.contains("Holder:"));

    // Backward-compatible form: `tools inspect <tool> --project <proj> --at-z 2.0 --json`
    let ti_compat = run_json(&[
        "tools",
        "inspect",
        &tool_id,
        "--project",
        p,
        "--at-z",
        "2.0",
        "--json",
    ]);
    assert_eq!(ti_compat["profile"]["probes"].as_array().unwrap().len(), 1);

    // Global library lookup without --project
    let ti_global = run_json(&["tools", "inspect", "T1", "--at-z", "0.0", "--json"]);
    assert_eq!(ti_global["profile"]["probes"].as_array().unwrap().len(), 1);

    // Negative: negative axial height -> negative-axial-height
    let neg_z = run_fail_json(&[
        "tools", "inspect", p, "--tool", &tool_id, "--at-z", "-1.5", "--json",
    ]);
    assert_eq!(neg_z["error_code"], "negative-axial-height");

    // Negative: unknown tool ID -> unknown-tool-id
    let bad_tool = run_fail_json(&[
        "tools",
        "inspect",
        p,
        "--tool",
        "no_such_tool_999",
        "--json",
    ]);
    assert_eq!(bad_tool["error_code"], "unknown-tool-id");
}
