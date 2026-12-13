#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use chip_cli::run_from_args;
use serde_json::Value;

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "chipcutter_verify_gcode_cli_{prefix}_{}_{id}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_box_stl(path: &std::path::Path, min: [f64; 3], max: [f64; 3]) {
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    let p = |x, y, z| chip_math::DVec3::new(x, y, z);
    let tris = vec![
        // Bottom (z0)
        [p(x0, y0, z0), p(x1, y1, z0), p(x1, y0, z0)],
        [p(x0, y0, z0), p(x0, y1, z0), p(x1, y1, z0)],
        // Top (z1)
        [p(x0, y0, z1), p(x1, y0, z1), p(x1, y1, z1)],
        [p(x0, y0, z1), p(x1, y1, z1), p(x0, y1, z1)],
        // Front (y0)
        [p(x0, y0, z0), p(x1, y0, z0), p(x1, y0, z1)],
        [p(x0, y0, z0), p(x1, y0, z1), p(x0, y0, z1)],
        // Back (y1)
        [p(x0, y1, z0), p(x1, y1, z1), p(x1, y1, z0)],
        [p(x0, y1, z0), p(x0, y1, z1), p(x1, y1, z1)],
        // Left (x0)
        [p(x0, y0, z0), p(x0, y0, z1), p(x0, y1, z1)],
        [p(x0, y0, z0), p(x0, y1, z1), p(x0, y1, z0)],
        // Right (x1)
        [p(x1, y0, z0), p(x1, y1, z1), p(x1, y0, z1)],
        [p(x1, y0, z0), p(x1, y1, z0), p(x1, y1, z1)],
    ];
    let bytes = chip_cad::encode_binary_stl("ref_box", &tris);
    std::fs::write(path, bytes).unwrap();
}

#[test]
fn verify_gcode_clean_pass_json_stl_and_report() {
    let tmp = TempDir::new("clean");
    let nc = tmp.0.join("clean.nc");
    let stl = tmp.0.join("stock.stl");
    let rep = tmp.0.join("report.json");
    std::fs::write(
        &nc,
        "\
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15
G0 X0 Y0 Z2
G1 Z-2 F300
G1 X30 Y0 F800
G1 X30 Y20
G1 X0 Y20
G1 X0 Y0
G0 Z15
M5
M30
",
    )
    .unwrap();

    let out = run_from_args([
        "chipcutter",
        "verify-gcode",
        nc.to_str().unwrap(),
        "--tool",
        "T1=flat:6:flute=18:stickout=28",
        "--backend",
        "cpu",
        "--export-stock-stl",
        stl.to_str().unwrap(),
        "--report",
        rep.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        out.exit_code, 0,
        "stderr: {}\nstdout: {}",
        out.stderr, out.stdout
    );
    let json: Value = serde_json::from_str(&out.stdout).unwrap();
    assert_eq!(json["passed"], Value::Bool(true));
    assert_eq!(json["critical_error_count"], Value::from(0));
    assert!(json["removed_volume_mm3"].as_f64().unwrap() > 10.0);
    assert!(stl.exists());
    assert!(rep.exists());
    assert!(json["exported_stock_stl_triangles"].as_u64().unwrap() > 0);
}

#[test]
fn verify_gcode_rapid_crash_reports_exact_line_and_nonzero_exit() {
    let tmp = TempDir::new("rapid");
    let nc = tmp.0.join("rapid_crash.nc");
    std::fs::write(
        &nc,
        "\
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15
G1 Z-2 F300
G1 X20 Y0 F800
G0 X30 Y10 Z-4
G0 Z15
M5
M30
",
    )
    .unwrap();

    let out = run_from_args([
        "chipcutter",
        "verify-gcode",
        nc.to_str().unwrap(),
        "--tool",
        "T1=flat:6",
        "--backend",
        "cpu",
        "--json",
    ]);
    assert_ne!(out.exit_code, 0, "rapid crash must exit non-zero");
    let json: Value = serde_json::from_str(&out.stdout).unwrap();
    assert_eq!(json["passed"], Value::Bool(false));
    let diags = json["diagnostics"].as_array().unwrap();
    let crash = diags
        .iter()
        .find(|d| d["kind"] == "rapid_into_stock")
        .expect("expected rapid_into_stock diagnostic");
    assert_eq!(crash["source_line"], Value::from(7));
    assert!(
        crash["source_gcode"]
            .as_str()
            .unwrap()
            .contains("G0 X30 Y10 Z-4")
    );
}

#[test]
fn verify_gcode_strict_fails_on_fallback_warning_and_passes_with_tool_override() {
    let tmp = TempDir::new("strict");
    let nc = tmp.0.join("no_header_tool.nc");
    std::fs::write(
        &nc,
        "\
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15
G1 Z-1 F300
G1 X20 Y0 F800
G0 Z15
M5
M30
",
    )
    .unwrap();

    // Without --tool override, fallback tool warning causes --strict to fail
    let out_strict_fail = run_from_args([
        "chipcutter",
        "verify-gcode",
        nc.to_str().unwrap(),
        "--backend",
        "cpu",
        "--strict",
        "--json",
    ]);
    assert_ne!(out_strict_fail.exit_code, 0);
    let j_fail: Value = serde_json::from_str(&out_strict_fail.stdout).unwrap();
    assert_eq!(j_fail["passed"], Value::Bool(false));
    assert!(j_fail["warning_count"].as_u64().unwrap() >= 1);

    // With explicit --tool override, --strict passes
    let out_strict_pass = run_from_args([
        "chipcutter",
        "verify-gcode",
        nc.to_str().unwrap(),
        "--tool",
        "T1=flat:6:flute=18:stickout=28",
        "--backend",
        "cpu",
        "--strict",
        "--json",
    ]);
    assert_eq!(
        out_strict_pass.exit_code, 0,
        "stderr: {}\nstdout: {}",
        out_strict_pass.stderr, out_strict_pass.stdout
    );
}

#[test]
fn verify_gcode_target_cad_gouge_detected_with_line_number() {
    let tmp = TempDir::new("gouge");
    let nc = tmp.0.join("gouge.nc");
    let target_stl = tmp.0.join("part.stl");
    // Reference part: [0..40] x [0..40] x [-10..-2]
    write_box_stl(&target_stl, [0.0, 0.0, -10.0], [40.0, 40.0, -2.0]);
    // Line 7 plunges down to Z=-6 right through the middle of the reference part!
    std::fs::write(
        &nc,
        "\
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X20 Y20 Z15
G0 X20 Y20 Z1
G1 Z-1 F300
G1 Z-6 F300
G1 X30 Y20 F600
G0 Z15
M5
M30
",
    )
    .unwrap();

    let out = run_from_args([
        "chipcutter",
        "verify-gcode",
        nc.to_str().unwrap(),
        "--tool",
        "T1=flat:6",
        "--target",
        target_stl.to_str().unwrap(),
        "--stock-bounds",
        "-5,-5,-12,45,45,0",
        "--backend",
        "cpu",
        "--json",
    ]);
    assert_ne!(out.exit_code, 0, "target gouge must exit non-zero");
    let json: Value = serde_json::from_str(&out.stdout).unwrap();
    let diags = json["diagnostics"].as_array().unwrap();
    let gouge = diags
        .iter()
        .find(|d| d["kind"] == "target_model_gouge")
        .expect("expected target_model_gouge diagnostic");
    assert!(
        gouge["source_line"] == 7 || gouge["source_line"] == 8,
        "expected line 7 or 8, got {:?}",
        gouge["source_line"]
    );
}
