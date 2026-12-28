#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use chip_cli::run_from_args;
use serde_json::Value;

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

fn fresh_temp_dir(label: &str) -> PathBuf {
    let n = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "chipcutter_m109_{label}_{}_{}",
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

fn seed_sample_3d_project(dir: &std::path::Path) -> PathBuf {
    let step_path = dir.join("plate.step");
    let proj_path = dir.join("job.chip.toml");
    run_ok(&[
        "generate-sample-step",
        step_path.to_str().unwrap(),
        "--project-out",
        proj_path.to_str().unwrap(),
    ]);
    proj_path
}

#[test]
fn m109_cli_composable_fixture_plate_pins_clamps_and_probed_pin_wcs() {
    let dir = fresh_temp_dir("composable_plate");
    let proj_path = seed_sample_3d_project(&dir);
    let p = proj_path.to_str().unwrap();

    // 1. Add SMW 20 mm modular fixture plate
    let added_plate = run_json(&[
        "workholding",
        "add-plate",
        p,
        "--preset",
        "smw-20mm",
        "--size",
        "300x200",
        "--thickness",
        "12.7",
        "--pattern",
        "checkerboard",
        "--z-ref",
        "stock-bottom",
        "--name",
        "SMW 20mm Plate",
        "--json",
    ]);
    let plate_id = added_plate["fixture_id"].as_str().unwrap().to_string();
    assert_eq!(added_plate["kind"], "Plate");
    assert!(added_plate["triangle_count"].as_u64().unwrap() >= 12);

    // 2. Reject dowel pin on threaded slot (0,0) when --snap is not provided
    let bad_pin = run_raw(&[
        "workholding",
        "add-pin",
        p,
        "--fixture",
        &plate_id,
        "--grid",
        "0,0",
        "--json",
    ]);
    assert_ne!(
        bad_pin.exit_code, 0,
        "placing dowel pin on threaded hole (0,0) without --snap must fail"
    );

    // 3. Add reference datum pin on valid reamed hole (-3, 0)
    let pin1 = run_json(&[
        "workholding",
        "add-pin",
        p,
        "--fixture",
        &plate_id,
        "--grid",
        "-3,0",
        "--diameter",
        "6.0",
        "--protrusion",
        "6.0",
        "--name",
        "Datum Pin 1",
        "--reference-datum",
        "--json",
    ]);
    let pin1_id = pin1["pin_id"].as_str().unwrap().to_string();
    assert_eq!(pin1["grid"], serde_json::json!([-3, 0]));
    assert_eq!(pin1["is_reference_datum"], true);
    assert!(pin1["slot_issues"].as_array().unwrap().is_empty());

    // 4. Add second pin with --snap from threaded slot (2, 0) -> snaps to valid reamed hole
    let pin2 = run_json(&[
        "workholding",
        "add-pin",
        p,
        "--fixture",
        &plate_id,
        "--grid",
        "2,0",
        "--name",
        "Pin 2",
        "--snap",
        "--json",
    ]);
    let p2_col = pin2["grid"][0].as_i64().unwrap();
    let p2_row = pin2["grid"][1].as_i64().unwrap();
    assert_eq!(
        (p2_col + p2_row).rem_euclid(2),
        1,
        "snapped pin must land on an odd (reamed dowel) checkerboard slot"
    );
    assert!(pin2["slot_issues"].as_array().unwrap().is_empty());

    // 5. Reject clamp on reamed hole (1, 0) without --snap
    let bad_clamp = run_raw(&[
        "workholding",
        "add-plate-clamp",
        p,
        "--fixture",
        &plate_id,
        "--grid",
        "1,0",
        "--json",
    ]);
    assert_ne!(
        bad_clamp.exit_code, 0,
        "placing bolt-down clamp on reamed dowel hole (1,0) without --snap must fail"
    );

    // 6. Add valid bolt-down clamp on threaded hole (-4, -2) (default stock-top + explicit z-offset)
    let clamp1 = run_json(&[
        "workholding",
        "add-plate-clamp",
        p,
        "--fixture",
        &plate_id,
        "--grid",
        "-4,-2",
        "--yaw",
        "0",
        "--z-ref",
        "stock-top",
        "--z-offset",
        "1.5",
        "--strap",
        "32x16x10",
        "--nose",
        "18",
        "--name",
        "Front-Left Clamp",
        "--json",
    ]);
    assert_eq!(clamp1["bolt_grid"], serde_json::json!([-4, -2]));
    assert_eq!(clamp1["z_reference"], "stock_top");
    assert!((clamp1["z_offset_mm"].as_f64().unwrap() - 1.5).abs() < 1e-6);
    assert!(clamp1["slot_issues"].as_array().unwrap().is_empty());

    // 7. workholding list --json exposes full fixture plate details including clamp Z reference & offset
    let listed = run_json(&["workholding", "list", p, "--json"]);
    let fix_entry = &listed["setups"][0]["fixtures"][0];
    assert_eq!(fix_entry["id"], plate_id);
    assert_eq!(fix_entry["plate"]["preset"], "smw_metric20mm");
    assert!((fix_entry["plate"]["grid_pitch_mm"].as_f64().unwrap() - 20.0).abs() < 1e-6);
    assert_eq!(fix_entry["plate"]["pins"].as_array().unwrap().len(), 2);
    assert_eq!(fix_entry["plate"]["clamps"].as_array().unwrap().len(), 1);
    assert_eq!(fix_entry["plate"]["clamps"][0]["z_reference"], "stock_top");
    assert!(
        (fix_entry["plate"]["clamps"][0]["z_offset_mm"]
            .as_f64()
            .unwrap()
            - 1.5)
            .abs()
            < 1e-6
    );
    assert!(
        fix_entry["plate"]["slot_issues"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    // 8. setup inspect --json before anchoring WCS still reports Reference Pin callout
    let inspect_ref = run_json(&["setup", "inspect", p, "--json"]);
    assert_eq!(inspect_ref["probed_pin_datum"]["pin_name"], "Datum Pin 1");
    assert_eq!(
        inspect_ref["probed_pin_datum"]["wcs_anchored_to_pin"],
        false
    );
    assert_eq!(inspect_ref["fixture_plates"].as_array().unwrap().len(), 1);

    // 9. setup set-wcs --origin fixture-pin anchors WCS to Pin 1 @ Plate Top + enables probe macro
    let set_wcs = run_json(&[
        "setup",
        "set-wcs",
        p,
        "--origin",
        "fixture-pin",
        "--fixture",
        &plate_id,
        "--pin",
        &pin1_id,
        "--z-datum",
        "plate-top",
        "--emit-probe-macro",
        "true",
        "--json",
    ]);
    let datum = &set_wcs["setup"]["probed_pin_datum"];
    assert_eq!(datum["wcs_anchored_to_pin"], true);
    assert_eq!(datum["z_datum"], "plate_top");
    assert_eq!(datum["pin_name"], "Datum Pin 1");
    assert!(datum["pin_xy_wcs_mm"][0].as_f64().unwrap().abs() < 1e-6);
    assert!(datum["pin_xy_wcs_mm"][1].as_f64().unwrap().abs() < 1e-6);
    assert!(
        datum["wcs_origin_from_pin_xy_mm"][0]
            .as_f64()
            .unwrap()
            .abs()
            < 1e-6
    );
    assert!(
        datum["wcs_origin_from_pin_xy_mm"][1]
            .as_f64()
            .unwrap()
            .abs()
            < 1e-6
    );
    assert_eq!(datum["secondary_pins"].as_array().unwrap().len(), 1);
    assert_eq!(set_wcs["setup"]["emit_probe_datum_macro"], true);

    // 10. setup inspect --json persists probed_pin_datum and fixture_plates cleanly
    let inspect_after = run_json(&["setup", "inspect", p, "--json"]);
    assert_eq!(
        inspect_after["probed_pin_datum"]["wcs_anchored_to_pin"],
        true
    );
    assert_eq!(inspect_after["emit_probe_datum_macro"], true);
    assert_eq!(inspect_after["probed_pin_datum"]["grid_coord"]["col"], -3);
    assert_eq!(inspect_after["probed_pin_datum"]["grid_coord"]["row"], 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn m109_cli_plate_flip_wizard_end_to_end_validate_generate_simulate_build() {
    let dir = fresh_temp_dir("plate_flip_wizard_e2e");
    let proj_path = seed_sample_3d_project(&dir);
    let p = proj_path.to_str().unwrap();

    // Give Setup 1 top & bottom stock allowances so localized facing and Setup 2 hat facing generate
    let _ = run_json(&[
        "setup",
        "set-stock",
        p,
        "--top-offset",
        "1.5",
        "--bottom-offset",
        "2.0",
        "--json",
    ]);

    // Clear default demo ops on Setup 1 so we cleanly validate the wizard-generated workflow
    let ops = run_json(&["op", "list", p, "--json"]);
    for op in ops.as_array().unwrap() {
        let op_id = op["id"].as_str().unwrap();
        let _ = run_json(&["op", "remove", p, "--op", op_id, "--json"]);
    }

    // Run Vise-to-Fixture-Plate Dowel Flip Wizard
    let wiz = run_json(&[
        "workholding",
        "plate-flip-wizard",
        p,
        "--preset",
        "smw-20mm",
        "--flip-axis",
        "x",
        "--pin-count",
        "2",
        "--pin-dia",
        "6.0",
        "--pin-protrusion",
        "6.0",
        "--pin-depth",
        "8.0",
        "--clamp-count",
        "2",
        "--include-vise-prep",
        "true",
        "--probed-pin-wcs",
        "true",
        "--z-datum",
        "plate-top",
        "--localized-facing",
        "true",
        "--perimeter-tabs",
        "true",
        "--emit-probe-macro",
        "--json",
    ]);

    assert_eq!(wiz["preset"], "smw_metric20mm");
    assert!((wiz["grid_pitch_mm"].as_f64().unwrap() - 20.0).abs() < 1e-6);
    let spacing = wiz["pin_spacing_mm"].as_f64().unwrap();
    assert!(
        spacing > 20.0 && ((spacing / 20.0) - (spacing / 20.0).round()).abs() < 1e-6,
        "pin spacing {spacing} must be an exact multiple of 20 mm"
    );
    assert!(
        wiz["max_flip_alignment_error_mm"].as_f64().unwrap() < 1e-9,
        "flip alignment error must be < 1e-9 mm"
    );
    assert_eq!(wiz["pin_grid_coords"].as_array().unwrap().len(), 2);
    assert_eq!(wiz["clamp_grid_coords"].as_array().unwrap().len(), 2);
    assert!(wiz["vise_prep_setup_id"].is_string());
    assert_eq!(wiz["probed_pin_wcs"], true);
    assert_eq!(wiz["emit_probe_macro"], true);

    // Validate project invariants
    let val = run_json(&["validate", p, "--json"]);
    assert_eq!(
        val["error_count"], 0,
        "plate-flip-wizard project must validate with 0 errors: {val}"
    );

    // Generate all setups' toolpaths
    let gen_rep = run_json(&["generate", p, "--json"]);
    assert!(
        gen_rep["generated_count"].as_u64().unwrap() >= 3,
        "expected >= 3 generated operations across Setup 0, Setup 1, and Setup 2: {gen_rep}"
    );

    // Simulate all setups with Tri-Dexel carryover
    let sim = run_json(&[
        "simulate",
        p,
        "--engine",
        "tri-dexel",
        "--resolution",
        "standard",
        "--json",
    ]);
    assert_eq!(
        sim["passed"], true,
        "plate-flip-wizard simulation must pass with zero critical collisions/gouges: {sim}"
    );
    assert_eq!(sim["setups"].as_array().unwrap().len(), 3);

    // Build GRBL G-code and verify probed-pin datum header comments are emitted!
    let gcode_dir = dir.join("gcode_out");
    let _ = run_ok(&[
        "build",
        p,
        "-o",
        gcode_dir.to_str().unwrap(),
        "--allow-warnings",
    ]);
    let nc_files: Vec<PathBuf> = std::fs::read_dir(&gcode_dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|path| {
            path.extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("nc") || ext.eq_ignore_ascii_case("ngc")
                })
        })
        .collect();
    assert!(
        !nc_files.is_empty(),
        "build must emit G-code files for wizard setups"
    );

    let mut found_datum_comment = false;
    let mut found_probe_macro = false;
    for path in &nc_files {
        let gcode = std::fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("failed reading {}: {e}", path.display()));
        if gcode.contains("DATUM PIN") || gcode.contains("Datum Pin") || gcode.contains("Pin 1") {
            found_datum_comment = true;
        }
        if gcode.contains("PROBE") || gcode.contains("G38.2") || gcode.contains("G10 L20") {
            found_probe_macro = true;
        }
    }
    assert!(
        found_datum_comment,
        "emitted GRBL G-code must include probed-pin datum header comments"
    );
    assert!(
        found_probe_macro,
        "emitted GRBL G-code must include opt-in probe macro comments when --emit-probe-macro is enabled"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn m128_cli_workholding_add_rotary_and_makera_z1_machine_alias() {
    let dir = fresh_temp_dir("m128_rotary_and_z1");
    let proj_path = seed_sample_3d_project(&dir);
    let p = proj_path.to_str().unwrap();

    // 1. Friendly machine alias "makera-z1" resolves to canonical "carvera-z1" named "Makera Z1"
    let z1 = run_json(&["machines", "inspect", "makera-z1", "--json"]);
    assert_eq!(z1["id"], "carvera-z1");
    assert_eq!(z1["name"], "Makera Z1");

    // 2. Add Carvera Air 4th-axis rotary module (default 4-jaw reverse + tailstock)
    let rot1 = run_json(&[
        "workholding",
        "add-rotary",
        p,
        "--preset",
        "carvera-air",
        "--json",
    ]);
    assert_eq!(rot1["kind"], "Rotary");
    assert!(rot1["triangle_count"].as_u64().unwrap() > 100);

    // 3. Add Makera Z1 4th-axis rotary module customized to 3-jaw forward, +end, no tailstock
    let rot2 = run_json(&[
        "workholding",
        "add-rotary",
        p,
        "--preset",
        "makera-z1",
        "--chuck",
        "3-jaw",
        "--jaws",
        "forward",
        "--axis",
        "y",
        "--chuck-end",
        "positive",
        "--no-tailstock",
        "--no-base-plate",
        "--clearance",
        "1.5",
        "--json",
    ]);
    assert_eq!(rot2["kind"], "Rotary");
    assert!(rot2["triangle_count"].as_u64().unwrap() > 50);

    // 4. workholding list --json reports both Rotary fixtures cleanly with valid bounds
    let listed = run_json(&["workholding", "list", p, "--json"]);
    let fixtures = listed["setups"][0]["fixtures"].as_array().unwrap();
    assert_eq!(fixtures.len(), 2);
    assert_eq!(fixtures[0]["kind"], "Rotary");
    assert_eq!(fixtures[1]["kind"], "Rotary");
    assert!((fixtures[1]["clearance_margin_mm"].as_f64().unwrap() - 1.5).abs() < 1e-6);

    let _ = std::fs::remove_dir_all(&dir);
}
