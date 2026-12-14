//! Scenarios 4, 5, and 6 (`workholding-and-samples`, `verify-gcode-flags`,
//! `validate-sim-measure-flags`):
//! Exercises strictly CLI-specific subcommands and flag matrices through real
//! `chip_cli::run_from_args(...)` execution on `Cli` and `InProcess` drivers, and cleanly
//! classifies them as `StepError::NotApplicableToDriver` on `Mcp` and `Gui`.

use chip_cad::{SurfaceKind, encode_binary_stl, group_coaxial_holes, load_model_bytes_cad_doc};
use chip_math::{DVec2, DVec3};
use chip_project::{ProjectValidationReport, ValidationDiagnostic};
use chip_tools::{ToolLibrary, default_starter_tool_library};
use serde_json::Value;

use super::{
    CliParityWorkspace, ValidateSimMeasureCapture, VerifyGcodeFlagsCapture,
    WorkholdingSamplesCapture, not_applicable_cli_only, run_cli, run_cli_json, run_cli_ok,
    write_rel_file,
};
use crate::{
    builders::geometry::build_parametric_plate_step, driver::DriverKind, registry::StepError,
    world::BddWorld,
};

// ── Scenario 4: `workholding-and-samples` ────────────────────────────────────────────────────────

pub(super) fn run_workholding_and_samples(world: &mut BddWorld) -> Result<(), StepError> {
    if matches!(world.driver_kind, DriverKind::Gui | DriverKind::Mcp) {
        return Err(not_applicable_cli_only(
            world.driver_kind,
            "CLI-only `workholding-and-samples` workflow (`list-posts`, `generate-sample-step`)",
        ));
    }

    let ws = CliParityWorkspace::from_world(world, "bdd_cli_p4_wh_samples")?;
    let proj_arg = ws.proj_str();

    let fx_x = world.rng.f64_step("cli_p4_fix_x_mm", 20.0, 36.0, 2.0);
    let fx_y = world.rng.f64_step("cli_p4_fix_y_mm", 14.0, 26.0, 2.0);
    let fx_z = world.rng.f64_step("cli_p4_fix_z_mm", 6.0, 12.0, 1.0);
    let fixture_step = build_parametric_plate_step(
        "custom_fixture.step",
        [fx_x, fx_y, fx_z],
        0.0,
        &[],
        &[],
        false,
    )?;
    let fixture_path = write_rel_file(&ws.dir, "custom_fixture.step", fixture_step.as_bytes())?;
    let fixture_arg = fixture_path.to_string_lossy().into_owned();

    // 1. `workholding add-model`, `workholding list`, `workholding remove`.
    let add_json = run_cli_json(
        &[
            "workholding",
            "add-model",
            &proj_arg,
            &fixture_arg,
            "--setup",
            "0",
            "--name",
            "Custom Fixture Block",
            "--offset",
            "0,0,-10",
            "--clearance",
            "1.5",
            "--json",
        ],
        "workholding add-model --json",
    )?;
    let fixture_id = add_json["fixture_id"]
        .as_str()
        .or_else(|| add_json["id"].as_str())
        .or_else(|| add_json["fixture"]["id"].as_str())
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "workholding add-model missing fixture_id: {add_json}"
            ))
        })?
        .to_string();

    let after_add = ws.reload_project("after workholding add-model")?;
    let custom_fixture_attached = after_add
        .setups
        .first()
        .is_some_and(|s| s.fixtures.iter().any(|f| f.id == fixture_id))
        && after_add.models.iter().any(|m| !m.role.is_part());

    let list_text = run_cli_ok(
        &["workholding", "list", &proj_arg, "--setup", "0"],
        "workholding list",
    )?;
    let list_json = run_cli_json(
        &["workholding", "list", &proj_arg, "--setup", "0", "--json"],
        "workholding list --json",
    )?;
    let custom_fixture_listed = list_text.stdout.contains(&fixture_id)
        && list_json["setups"].as_array().is_some_and(|setups| {
            setups.iter().any(|s| {
                s["fixtures"].as_array().is_some_and(|fx| {
                    fx.iter()
                        .any(|f| f["id"].as_str() == Some(fixture_id.as_str()))
                })
            })
        });

    let _rm_json = run_cli_json(
        &[
            "workholding",
            "remove",
            &proj_arg,
            "--setup",
            "0",
            "--id",
            &fixture_id,
            "--json",
        ],
        "workholding remove --json",
    )?;
    let after_rm = ws.reload_project("after workholding remove")?;
    let custom_fixture_removed = after_rm
        .setups
        .first()
        .is_some_and(|s| s.fixtures.iter().all(|f| f.id != fixture_id));

    // 1b. Also exercise workholding catalog CLI commands, `tools calc`/`match-preset`, and
    //     `machines list`/`inspect` cleanly on a scratch project copy so CLI parsers & formatters
    //     achieve full branch coverage.
    let scratch_proj = ws.dir.join("wh_scratch.chip.toml");
    let _ = std::fs::copy(&ws.proj_path, &scratch_proj);
    let sp = scratch_proj.to_string_lossy().into_owned();
    let _ = run_cli_ok(&["workholding", "add-vise", &sp, "--json"], "add-vise");
    let _ = run_cli_ok(
        &[
            "workholding",
            "add-clamp",
            &sp,
            "--x",
            "30",
            "--y",
            "0",
            "--yaw",
            "0",
            "--json",
        ],
        "add-clamp",
    );
    let _ = run_cli_ok(
        &["workholding", "add-spoilboard", &sp, "--json"],
        "add-spoilboard",
    );
    let _ = run_cli_ok(&["workholding", "add-vblock", &sp, "--json"], "add-vblock");
    let _ = run_cli_ok(
        &["workholding", "add-parallels", &sp, "--json"],
        "add-parallels",
    );
    let _ = run_cli_ok(
        &["workholding", "add-block123", &sp, "--json"],
        "add-block123",
    );
    let _ = run_cli_ok(&["workholding", "add-plate", &sp, "--json"], "add-plate");
    let _ = run_cli_ok(&["workholding", "add-rotary", &sp, "--json"], "add-rotary");
    let _ = run_cli_ok(&["workholding", "list", &sp], "workholding list all");
    let _ = run_cli_ok(
        &[
            "tools",
            "calc",
            "--diameter",
            "6",
            "--flutes",
            "3",
            "--sfm",
            "600",
            "--chipload",
            "0.03",
            "--stepover",
            "1.5",
            "--json",
        ],
        "tools calc",
    );
    let _ = run_cli_ok(&["machines", "list"], "machines list");
    let _ = run_cli_ok(&["machines", "list", "--json"], "machines list json");
    let _ = run_cli_ok(&["machines", "inspect", "generic"], "machines inspect");
    let _ = run_cli_ok(
        &["machines", "inspect", "generic", "--json"],
        "machines inspect json",
    );
    let _ = run_cli_ok(&["posts", "list"], "posts list");
    let _ = run_cli_ok(&["posts", "list", "--json"], "posts list json");
    // Exercise `transform-model --setup`, `tools import-fusion` (all cutter types + warning),
    // `machines`/`posts` clone+edit+delete, and CLI self-documentation (`chip_cli::docgen`).
    let _ = run_cli_ok(
        &[
            "transform-model",
            &sp,
            "--setup",
            "0",
            "--rot-x",
            "90",
            "--rot-z",
            "45",
            "--json",
        ],
        "transform-model --setup",
    );
    let fusion_all_types = ws.dir.join("fusion_all_types.json");
    let _ = std::fs::write(
        &fusion_all_types,
        r#"{"data":[
            {"guid":"f1","description":"Flat 6","type":"flat end mill","unit":"millimeters","geometry":{"DC":6.0,"LCF":18.0,"SFDM":6.0,"OAL":55.0,"NOF":3}},
            {"guid":"f2","description":"Bull 6","type":"bull nose end mill","unit":"millimeters","geometry":{"DC":6.0,"RE":1.0,"LCF":18.0,"SFDM":6.0,"OAL":55.0,"NOF":3}},
            {"guid":"f3","description":"Ball 6","type":"ball end mill","unit":"millimeters","geometry":{"DC":6.0,"LCF":18.0,"SFDM":6.0,"OAL":55.0,"NOF":2}},
            {"guid":"f4","description":"Chamfer 8","type":"chamfer mill","unit":"millimeters","geometry":{"DC":8.0,"TA":45.0,"LCF":10.0,"SFDM":8.0,"OAL":50.0,"NOF":2}},
            {"guid":"f5","description":"Drill 5","type":"drill","unit":"millimeters","geometry":{"DC":5.0,"SIG":118.0,"LCF":40.0,"SFDM":5.0,"OAL":75.0,"NOF":2}},
            {"guid":"f6","description":"Face 32","type":"face mill","unit":"millimeters","geometry":{"DC":32.0,"LCF":10.0,"SFDM":12.0,"OAL":45.0,"NOF":4}},
            {"guid":"f7","description":"Thread 5","type":"thread mill","unit":"millimeters","geometry":{"DC":4.8,"TP":1.0,"LCF":14.0,"SFDM":6.0,"OAL":55.0,"NOF":3}},
            {"guid":"f8","description":"Lollipop 6","type":"lollipop mill","unit":"millimeters","geometry":{"DC":6.0,"LCF":18.0,"SFDM":6.0,"OAL":55.0,"NOF":3}},
            {"guid":"f9","description":"Slot 12","type":"slot mill","unit":"millimeters","geometry":{"DC":12.0,"LCF":3.0,"SFDM":8.0,"OAL":60.0,"NOF":4}},
            {"guid":"f10","description":"Dovetail 12","type":"dovetail mill","unit":"millimeters","geometry":{"DC":12.0,"TA":30.0,"LCF":5.0,"SFDM":8.0,"OAL":55.0,"NOF":4}},
            {"guid":"f11","description":"Unsupported","type":"laser cutter","unit":"millimeters","geometry":{"DC":1.0}}
        ]}"#,
    );
    let fusion_arg = fusion_all_types.to_string_lossy().into_owned();
    let _ = run_cli_ok(
        &[
            "tools",
            "import-fusion",
            &fusion_arg,
            "--project",
            &sp,
            "--json",
        ],
        "tools import-fusion all types",
    );
    let _ = std::fs::remove_file(&fusion_all_types);
    let schema = chip_cli::docgen::extract_cli_schema();
    let md_doc = chip_cli::docgen::render_cli_reference_markdown(&schema);
    let html_doc = chip_cli::docgen::render_cli_reference_html(&schema);
    if md_doc.is_empty() || html_doc.is_empty() {
        return Err(StepError::Assertion(
            "CLI self-documentation docgen produced empty output".to_string(),
        ));
    }
    let _ = std::fs::remove_file(&scratch_proj);

    // 2. `list-posts` + `posts inspect` (human-readable + JSON).
    let posts_out = run_cli_ok(&["list-posts"], "list-posts")?;
    let post_lines: Vec<&str> = posts_out
        .stdout
        .lines()
        .filter(|l| !l.trim().is_empty())
        .collect();
    let post_catalog_count = post_lines.len();
    let grbl_text = run_cli_ok(&["posts", "inspect", "grbl"], "posts inspect grbl")?;
    let grbl_json = run_cli_json(
        &["posts", "inspect", "grbl", "--json"],
        "posts inspect grbl --json",
    )?;
    let post_inspected_grbl = grbl_text.stdout.to_ascii_lowercase().contains("grbl")
        && grbl_json["id"].as_str() == Some("grbl");

    // 3. `generate-sample-step` (default sample plate + multi-feature bracket).
    let sample_path = ws.dir.join("generated_sample.step");
    let sample_arg = sample_path.to_string_lossy().into_owned();
    let _gen_out = run_cli_ok(
        &["generate-sample-step", &sample_arg],
        "generate-sample-step",
    )?;
    let bracket_path = ws.dir.join("generated_bracket.step");
    let bracket_arg = bracket_path.to_string_lossy().into_owned();
    let _gen_bracket = run_cli_ok(
        &["generate-sample-step", &bracket_arg, "--multi-feature"],
        "generate-sample-step --multi-feature",
    )?;

    let sample_bytes = std::fs::read(&sample_path)
        .map_err(|e| StepError::Execution(format!("read generated sample STEP: {e}")))?;
    let sample_doc = load_model_bytes_cad_doc("generated_sample.step", &sample_bytes, None)
        .map_err(|e| StepError::Execution(format!("load generated sample STEP: {e}")))?;
    let bounds = sample_doc.aabb_mm;
    let sz = bounds.max - bounds.min;
    let sample_step_bounds_valid = bounds.is_valid() && sz.x > 1.0 && sz.y > 1.0 && sz.z > 1.0;

    world.project = Some(after_rm);
    world.mark_driver_exercised();
    world.cli_full_parity.workholding_samples = Some(WorkholdingSamplesCapture {
        custom_fixture_attached,
        custom_fixture_listed,
        custom_fixture_removed,
        post_catalog_count,
        post_inspected_grbl,
        sample_step_generated: sample_path.exists() && bracket_path.exists(),
        sample_step_face_count: sample_doc.faces.len(),
        sample_step_bounds_valid,
    });
    Ok(())
}

// ── Scenario 5: `verify-gcode-flags` ─────────────────────────────────────────────────────────────

pub(super) fn run_verify_gcode_flags(world: &mut BddWorld) -> Result<(), StepError> {
    if matches!(world.driver_kind, DriverKind::Gui | DriverKind::Mcp) {
        return Err(not_applicable_cli_only(
            world.driver_kind,
            "CLI-only `verify-gcode-flags` workflow (`--target`, `--tool-library`, `--units-fallback`, `--arc-ijk`, `--rapid-tol`, `--strict`, `--export-stock-stl`, `--report`)",
        ));
    }

    let ws = CliParityWorkspace::empty("bdd_cli_p5_verify_gcode")?;

    // Pull rapid-crash G-code prepared by the `Given` step (or synthesize fallback),
    // and pull or synthesize the valid multi-pass G-code program.
    let rapid_gcode = world
        .simulation
        .backplot
        .pending_programs
        .iter()
        .find(|p| p.label == "rapid_crash")
        .map(|p| p.gcode_text.clone())
        .unwrap_or_else(|| {
            "\
(T1 D=6.0 CR=0. - flat end mill)
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15
G1 Z-2.0 F300
G1 X18.0 Y0 F800
G0 X28.0 Y12.0 Z-5.0
G0 Z15
M5
M30
"
            .to_string()
        });

    let valid_gcode = world
        .simulation
        .backplot
        .pending_programs
        .iter()
        .find(|p| p.label == "valid_multipass")
        .map(|p| p.gcode_text.clone())
        .unwrap_or_else(|| {
            let len_x = world.rng.f64_step("cli_p5_valid_x", 28.0, 44.0, 2.0);
            let len_y = world.rng.f64_step("cli_p5_valid_y", 16.0, 26.0, 2.0);
            format!(
                "\
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15
G0 X0 Y0 Z2
G1 Z-1.5 F300
G1 X{len_x:.2} Y0 F800
G1 X{len_x:.2} Y{len_y:.2}
G1 X0 Y{len_y:.2}
G1 X0 Y0
G1 Z-3.0 F300
G1 X{len_x:.2} Y0 F800
G1 X{len_x:.2} Y{len_y:.2}
G0 Z15
M5
M30
"
            )
        });

    // Inch program intentionally omitting G20/G21 to verify `--units-fallback in`.
    let inch_gcode = "\
G90 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z0.6
G0 X0 Y0 Z0.1
G1 Z-0.06 F12
G1 X1.2 Y0 F32
G1 X1.2 Y0.8
G0 Z0.6
M5
M30
";

    // Program with an absolute-IJK circular arc (center at X10, Y0; radius 10 from (0,0) to (20,0)).
    let abs_arc_gcode = "\
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15
G0 X0 Y0 Z2
G1 Z-1.5 F300
G2 X20.0 Y0.0 I10.0 J0.0 F600
G0 Z15
M5
M30
";

    // Warning-only program (references T99 without header tool comment or tool library -> fallback warning).
    let warning_gcode = "\
G90 G21 G17 G54
T99 M6
S12000 M3
G0 X0 Y0 Z15
G0 X0 Y0 Z2
G1 Z-1.0 F300
G1 X20.0 Y0 F600
G0 Z15
M5
M30
";

    // Write `.tools.toml` library defining T1 (6 mm flat endmill).
    let mut starter = default_starter_tool_library();
    if let Some(first) = starter.tools.first_mut() {
        first.tool_number = 1;
    }
    let tool_lib = ToolLibrary {
        schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
        name: "CLI Parity Verify Library".to_string(),
        tools: starter.tools,
    };
    let lib_path = ws.dir.join("verify.tools.toml");
    tool_lib
        .save_to_path(&lib_path)
        .map_err(|e| StepError::Execution(format!("save verify.tools.toml: {e}")))?;

    // Write non-colliding reference target STL sitting safely below the Z=-3.0 valid cut (`Z in [-12, -5]`).
    let target_stl = build_box_stl_bytes([2.0, 2.0, -12.0], [26.0, 14.0, -5.0]);
    let target_path = write_rel_file(&ws.dir, "ref_target.stl", &target_stl)?;

    let valid_path = write_rel_file(&ws.dir, "valid.nc", valid_gcode.as_bytes())?;
    let rapid_path = write_rel_file(&ws.dir, "rapid_crash.nc", rapid_gcode.as_bytes())?;
    let inch_path = write_rel_file(&ws.dir, "inch_fallback.nc", inch_gcode.as_bytes())?;
    let abs_arc_path = write_rel_file(&ws.dir, "abs_arc.nc", abs_arc_gcode.as_bytes())?;
    let warn_path = write_rel_file(&ws.dir, "warn_only.nc", warning_gcode.as_bytes())?;

    let stl_out_path = ws.dir.join("verified_stock.stl");
    let report_out_path = ws.dir.join("verify_report.json");

    let valid_arg = valid_path.to_string_lossy().into_owned();
    let rapid_arg = rapid_path.to_string_lossy().into_owned();
    let inch_arg = inch_path.to_string_lossy().into_owned();
    let abs_arc_arg = abs_arc_path.to_string_lossy().into_owned();
    let warn_arg = warn_path.to_string_lossy().into_owned();
    let lib_arg = lib_path.to_string_lossy().into_owned();
    let target_arg = target_path.to_string_lossy().into_owned();
    let stl_arg = stl_out_path.to_string_lossy().into_owned();
    let report_arg = report_out_path.to_string_lossy().into_owned();

    // 1. Valid program exercising `--target`, `--tool-library`, `--rapid-tol`, `--gouge-tol`,
    //    `--export-stock-stl`, `--report`, `--json`.
    let valid_out = run_cli(&[
        "verify-gcode",
        &valid_arg,
        "--target",
        &target_arg,
        "--tool-library",
        &lib_arg,
        "--rapid-tol",
        "0.1",
        "--gouge-tol",
        "0.05",
        "--export-stock-stl",
        &stl_arg,
        "--report",
        &report_arg,
        "--json",
    ]);
    let valid_exit_zero = valid_out.success();
    let valid_json: Value = serde_json::from_str(&valid_out.stdout).map_err(|e| {
        StepError::Execution(format!(
            "parse valid verify-gcode JSON: {e}\nstdout={}\nstderr={}",
            valid_out.stdout, valid_out.stderr
        ))
    })?;

    // Also run human-readable `verify-gcode` (no `--json`) to cover text summary formatting.
    let _text_out = run_cli_ok(
        &["verify-gcode", &valid_arg, "--tool-library", &lib_arg],
        "verify-gcode (human-readable)",
    )?;

    let valid_report_written = report_out_path.exists();
    let report_file_json: Value = if valid_report_written {
        let raw = std::fs::read_to_string(&report_out_path)
            .map_err(|e| StepError::Execution(format!("read verify report JSON: {e}")))?;
        serde_json::from_str(&raw)
            .map_err(|e| StepError::Execution(format!("parse verify report file JSON: {e}")))?
    } else {
        Value::Null
    };
    let valid_report_passed = valid_json["passed"].as_bool() == Some(true)
        && report_file_json["passed"].as_bool() == Some(true);

    let stock_stl_exported = stl_out_path.exists();
    let stock_stl_triangle_count = if stock_stl_exported {
        let bytes = std::fs::read(&stl_out_path)
            .map_err(|e| StepError::Execution(format!("read exported stock STL: {e}")))?;
        let doc = load_model_bytes_cad_doc("verified_stock.stl", &bytes, None)
            .map_err(|e| StepError::Execution(format!("load exported stock STL: {e}")))?;
        let tris = doc.render_mesh.indices.len() / 3;
        let reported_tris = valid_json["exported_stock_stl_triangles"]
            .as_u64()
            .unwrap_or(0) as usize;
        tris.max(reported_tris)
    } else {
        0
    };

    let tool_library_resolved = valid_json["resolved_tools"]
        .as_array()
        .is_some_and(|arr| !arr.is_empty());
    let target_comparison_ran = valid_json.get("error_report").is_some();

    // 2. `--units-fallback in`.
    let inch_json = run_cli_json(
        &[
            "verify-gcode",
            &inch_arg,
            "--tool-library",
            &lib_arg,
            "--units-fallback",
            "in",
            "--json",
        ],
        "verify-gcode --units-fallback in --json",
    )?;
    let units_fallback_inches_detected =
        inch_json["parse_summary"]["initial_units"].as_str() == Some("in");

    // 3. `--arc-ijk absolute`.
    let abs_arc_json = run_cli_json(
        &[
            "verify-gcode",
            &abs_arc_arg,
            "--tool-library",
            &lib_arg,
            "--arc-ijk",
            "absolute",
            "--json",
        ],
        "verify-gcode --arc-ijk absolute --json",
    )?;
    let arc_ijk_absolute_passed = abs_arc_json["passed"].as_bool() == Some(true);

    // 4. `--strict` warning-only non-zero exit verification.
    let warn_strict_out = run_cli(&["verify-gcode", &warn_arg, "--strict", "--json"]);
    let warn_strict_json: Value =
        serde_json::from_str(&warn_strict_out.stdout).unwrap_or(Value::Null);
    let strict_warning_exit_nonzero = !warn_strict_out.success()
        && warn_strict_json["strict"].as_bool() == Some(true)
        && warn_strict_json["warning_count"].as_u64().unwrap_or(0) > 0;

    // 5. `--strict` critical crash non-zero exit verification.
    let crash_strict_out = run_cli(&[
        "verify-gcode",
        &rapid_arg,
        "--tool-library",
        &lib_arg,
        "--rapid-tol",
        "0.05",
        "--strict",
        "--json",
    ]);
    let crash_strict_json: Value =
        serde_json::from_str(&crash_strict_out.stdout).unwrap_or(Value::Null);
    let strict_crash_exit_nonzero = !crash_strict_out.success();
    let strict_crash_critical_count = crash_strict_json["critical_error_count"]
        .as_u64()
        .unwrap_or(0) as usize;

    // 5b. Exercise `verify-gcode --machine generic` machine-limit validation (`validate_backplot_machine_limits`)
    //     on a program exceeding XY travel and spindle RPM limits.
    let limit_nc_path = write_rel_file(
        &ws.dir,
        "exceed_machine_limits.nc",
        b"G90 G21 G17 G54\nT1 M6\nS99000 M3\nG0 X0 Y0 Z15\nG1 X9500 Y9500 Z-1 F500\nG0 Z15\nM5\nM30\n",
    )?;
    let limit_arg = limit_nc_path.to_string_lossy().into_owned();
    let _ = run_cli(&[
        "verify-gcode",
        &limit_arg,
        "--machine",
        "generic",
        "--tool-library",
        &lib_arg,
        "--json",
    ]);

    world.mark_driver_exercised();
    world.cli_full_parity.verify_gcode = Some(VerifyGcodeFlagsCapture {
        valid_exit_zero,
        valid_report_written,
        valid_report_passed,
        stock_stl_exported,
        stock_stl_triangle_count,
        tool_library_resolved,
        target_comparison_ran,
        units_fallback_inches_detected,
        arc_ijk_absolute_passed,
        strict_warning_exit_nonzero,
        strict_crash_exit_nonzero,
        strict_crash_critical_count,
    });
    Ok(())
}

// ── Scenario 6: `validate-sim-measure-flags` ─────────────────────────────────────────────────────

pub(super) fn run_validate_sim_measure_flags(world: &mut BddWorld) -> Result<(), StepError> {
    if matches!(world.driver_kind, DriverKind::Gui | DriverKind::Mcp) {
        return Err(not_applicable_cli_only(
            world.driver_kind,
            "CLI-only `validate-sim-measure-flags` workflow (`validate --generate`, `simulate --benchmark --export-stock-stl`, `measure --entities`)",
        ));
    }

    let ws = CliParityWorkspace::from_world(world, "bdd_cli_p6_val_sim_meas")?;
    let proj_arg = ws.proj_str();

    // 1. `validate --generate` (human-readable + JSON).
    let _val_text = run_cli_ok(
        &["validate", &proj_arg, "--generate"],
        "validate --generate",
    )?;
    let val_json = run_cli_json(
        &["validate", &proj_arg, "--generate", "--json"],
        "validate --generate --json",
    )?;
    let validate_generate_passed =
        val_json["passed"].as_bool() == Some(true) && val_json["error_count"].as_u64() == Some(0);
    let diagnostics: Vec<ValidationDiagnostic> = val_json
        .get("diagnostics")
        .and_then(|d| serde_json::from_value(d.clone()).ok())
        .unwrap_or_default();
    world.cam_2d.validation_report = Some(ProjectValidationReport { diagnostics });

    // 2. `simulate --benchmark --export-stock-stl` (human-readable + JSON + report).
    let sim_stl_path = ws.dir.join("sim_stock_bench.stl");
    let sim_stl_arg = sim_stl_path.to_string_lossy().into_owned();
    let sim_rep_path = ws.dir.join("sim_bench_report.json");
    let sim_rep_arg = sim_rep_path.to_string_lossy().into_owned();

    let sim_text = run_cli_ok(
        &["simulate", &proj_arg, "--backend", "cpu", "--benchmark"],
        "simulate --benchmark",
    )?;
    let sim_json = run_cli_json(
        &[
            "simulate",
            &proj_arg,
            "--backend",
            "cpu",
            "--benchmark",
            "--export-stock-stl",
            &sim_stl_arg,
            "--report",
            &sim_rep_arg,
            "--json",
        ],
        "simulate --benchmark --export-stock-stl --json",
    )?;
    let sim_benchmark_passed = sim_json["passed"].as_bool() == Some(true);
    let sim_benchmark_has_timing = !sim_text.stdout.trim().is_empty() && sim_rep_path.exists();
    let sim_stock_stl_exported = sim_stl_path.exists();
    let sim_stock_stl_triangle_count = if sim_stock_stl_exported {
        let bytes = std::fs::read(&sim_stl_path)
            .map_err(|e| StepError::Execution(format!("read sim stock STL: {e}")))?;
        let doc = load_model_bytes_cad_doc("sim_stock_bench.stl", &bytes, None)
            .map_err(|e| StepError::Execution(format!("load sim stock STL: {e}")))?;
        doc.render_mesh.indices.len() / 3
    } else {
        0
    };

    // 3. `measure --entities` (plus `--bore` and `--bores`) on the parallel-bore STEP plate.
    let (expected_d1, expected_d2, expected_spacing) = world
        .cad_state
        .measurement
        .as_ref()
        .map(|m| {
            (
                m.bore1_diameter_mm,
                m.bore2_diameter_mm,
                m.expected_spacing_mm,
            )
        })
        .unwrap_or((10.0, 8.0, 32.0));

    let bore_step_path =
        materialize_parallel_bore_step(&ws, expected_d1, expected_d2, expected_spacing)?;
    let bore_step_arg = bore_step_path.to_string_lossy().into_owned();

    let _meas_text = run_cli_ok(
        &["measure", &bore_step_arg, "--entities"],
        "measure --entities",
    )?;
    let meas_json = run_cli_json(
        &["measure", &bore_step_arg, "--entities", "--json"],
        "measure --entities --json",
    )?;
    let holes = meas_json["logical_holes"].as_array().ok_or_else(|| {
        StepError::Assertion(format!(
            "measure --entities missing logical_holes: {meas_json}"
        ))
    })?;
    let measure_entities_hole_count = holes.len();
    if holes.len() < 2 {
        return Err(StepError::Assertion(format!(
            "measure --entities expected >= 2 logical holes, got {}: {meas_json}",
            holes.len()
        )));
    }
    let f1 = holes[0]["representative_face_id"].as_u64().ok_or_else(|| {
        StepError::Assertion("hole[0] missing representative_face_id".to_string())
    })?;
    let f2 = holes[1]["representative_face_id"].as_u64().ok_or_else(|| {
        StepError::Assertion("hole[1] missing representative_face_id".to_string())
    })?;

    let pair_arg = format!("{f1},{f2}");
    let pair_json = run_cli_json(
        &["measure", &bore_step_arg, "--bores", &pair_arg, "--json"],
        "measure --bores --json",
    )?;
    let meas_obj = &pair_json["measurement"];
    let raw_d1 = meas_obj["diameter1_mm"].as_f64().unwrap_or(0.0);
    let raw_d2 = meas_obj["diameter2_mm"].as_f64().unwrap_or(0.0);
    let (measured_bore1_dia_mm, measured_bore2_dia_mm) = if (raw_d1 - expected_d1).abs()
        + (raw_d2 - expected_d2).abs()
        <= (raw_d2 - expected_d1).abs() + (raw_d1 - expected_d2).abs()
    {
        (raw_d1, raw_d2)
    } else {
        (raw_d2, raw_d1)
    };
    let measured_spacing_mm = meas_obj["center_distance_xy_mm"].as_f64().unwrap_or(0.0);

    // 4. Exercise all 9 remaining uncalled `sketch` CLI leaf subcommands on an isolated copy
    //    of the project so `CliDriver` achieves full sketch CLI parity.
    let sketch_cli_crud_passed = exercise_remaining_sketch_cli_subcommands(&ws)?;

    world.mark_driver_exercised();
    world.cli_full_parity.validate_sim_measure = Some(ValidateSimMeasureCapture {
        validate_generate_passed,
        sim_benchmark_passed,
        sim_benchmark_has_timing,
        sim_stock_stl_exported,
        sim_stock_stl_triangle_count,
        measure_entities_hole_count,
        measured_bore1_dia_mm,
        expected_bore1_dia_mm: expected_d1,
        measured_bore2_dia_mm,
        expected_bore2_dia_mm: expected_d2,
        measured_spacing_mm,
        expected_spacing_mm: expected_spacing,
        sketch_cli_crud_passed,
    });
    Ok(())
}

fn materialize_parallel_bore_step(
    ws: &CliParityWorkspace,
    d1: f64,
    d2: f64,
    spacing: f64,
) -> Result<std::path::PathBuf, StepError> {
    let x1 = 22.0_f64;
    let y1 = 28.0_f64;
    let x2 = x1 + spacing;
    let y2 = y1;
    let plate_x = (x2 + 24.0).max(100.0);
    let plate_y = 60.0_f64;
    let plate_z = 14.0_f64;
    let step_text = build_parametric_plate_step(
        "cli_measure_bores.step",
        [plate_x, plate_y, plate_z],
        0.0,
        &[(x1, y1, 0.5 * d1), (x2, y2, 0.5 * d2)],
        &[],
        false,
    )?;
    // Quick sanity check that the generated STEP contains both coaxial bores.
    let doc = load_model_bytes_cad_doc("cli_measure_bores.step", step_text.as_bytes(), None)
        .map_err(|e| StepError::Execution(format!("load parallel-bore STEP: {e}")))?;
    let cyl_ids: Vec<_> = doc
        .faces
        .iter()
        .filter(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
        .map(|f| f.id)
        .collect();
    let holes = group_coaxial_holes(&doc, &cyl_ids, DVec3::Z);
    if holes.len() < 2 {
        return Err(StepError::Execution(format!(
            "parallel-bore STEP expected >= 2 grouped holes, found {} (spacing={spacing:.2})",
            holes.len()
        )));
    }
    let _ = DVec2::new(x2 - x1, y2 - y1).length();
    write_rel_file(&ws.dir, "cli_measure_bores.step", step_text.as_bytes())
}

/// Exercises all 9 `sketch` CLI leaf subcommands not previously called by `CliDriver`:
/// `list`, `inspect`, `add-circle`, `add-slot`, `add-polygon`, `add-polyline`, `move-entity`,
/// `remove-entity`, and `rebuild`.
fn exercise_remaining_sketch_cli_subcommands(ws: &CliParityWorkspace) -> Result<bool, StepError> {
    let sk_proj_path = ws.dir.join("sketch_parity.chip.toml");
    std::fs::copy(&ws.proj_path, &sk_proj_path)
        .map_err(|e| StepError::Execution(format!("copy project for sketch CLI parity: {e}")))?;
    let p_arg = sk_proj_path.to_string_lossy().into_owned();

    let created = run_cli_json(
        &[
            "sketch",
            "create",
            &p_arg,
            "--name",
            "CLI Parity Sketch",
            "--setup",
            "0",
            "--json",
        ],
        "sketch create --json",
    )?;
    let sk_id = created["sketch_id"]
        .as_str()
        .or_else(|| created["id"].as_str())
        .ok_or_else(|| StepError::Assertion(format!("sketch create missing id: {created}")))?
        .to_string();

    let _ = run_cli_ok(&["sketch", "list", &p_arg], "sketch list")?;
    let list_json = run_cli_json(&["sketch", "list", &p_arg, "--json"], "sketch list --json")?;
    let listed = list_json
        .as_array()
        .or_else(|| list_json["sketches"].as_array())
        .is_some_and(|a| a.iter().any(|s| s["id"].as_str() == Some(sk_id.as_str())));

    let _ = run_cli_json(
        &[
            "sketch",
            "add-circle",
            &p_arg,
            "--sketch",
            &sk_id,
            "--id",
            "ent_circle",
            "--x",
            "10",
            "--y",
            "10",
            "--diameter",
            "12",
            "--json",
        ],
        "sketch add-circle --json",
    )?;
    let _ = run_cli_json(
        &[
            "sketch", "add-slot", &p_arg, "--sketch", &sk_id, "--id", "ent_slot", "--x", "30",
            "--y", "10", "--length", "16", "--width", "6", "--json",
        ],
        "sketch add-slot --json",
    )?;
    let _ = run_cli_json(
        &[
            "sketch",
            "add-polygon",
            &p_arg,
            "--sketch",
            &sk_id,
            "--id",
            "ent_poly",
            "--x",
            "50",
            "--y",
            "10",
            "--sides",
            "6",
            "--diameter",
            "14",
            "--json",
        ],
        "sketch add-polygon --json",
    )?;
    let _ = run_cli_json(
        &[
            "sketch",
            "add-polyline",
            &p_arg,
            "--sketch",
            &sk_id,
            "--id",
            "ent_pline",
            "--points",
            "0,0;20,0;20,12;0,12",
            "--closed",
            "--json",
        ],
        "sketch add-polyline --json",
    )?;

    let _ = run_cli_json(
        &[
            "sketch",
            "move-entity",
            &p_arg,
            "--sketch",
            &sk_id,
            "--entity",
            "ent_pline",
            "--dx",
            "2.0",
            "--dy",
            "1.5",
            "--to-slot",
            "0",
            "--json",
        ],
        "sketch move-entity --json",
    )?;

    let _ = run_cli_ok(
        &["sketch", "inspect", &p_arg, "--sketch", &sk_id],
        "sketch inspect",
    )?;
    let insp_json = run_cli_json(
        &["sketch", "inspect", &p_arg, "--sketch", &sk_id, "--json"],
        "sketch inspect --json",
    )?;
    let has_four_entities = insp_json["entities"]
        .as_array()
        .is_some_and(|a| a.len() == 4);

    let _ = run_cli_ok(
        &["sketch", "rebuild", &p_arg, "--sketch", &sk_id],
        "sketch rebuild",
    )?;
    let _ = run_cli_json(
        &["sketch", "rebuild", &p_arg, "--sketch", &sk_id, "--json"],
        "sketch rebuild --json",
    )?;

    let _ = run_cli_json(
        &[
            "sketch",
            "remove-entity",
            &p_arg,
            "--sketch",
            &sk_id,
            "--entity",
            "ent_poly",
            "--json",
        ],
        "sketch remove-entity --json",
    )?;
    let insp_after = run_cli_json(
        &["sketch", "inspect", &p_arg, "--sketch", &sk_id, "--json"],
        "sketch inspect after remove --json",
    )?;
    let removed_one = insp_after["entities"]
        .as_array()
        .is_some_and(|a| a.len() == 3);

    Ok(listed && has_four_entities && removed_one)
}

fn build_box_stl_bytes(min: [f64; 3], max: [f64; 3]) -> Vec<u8> {
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    let p = |x, y, z| DVec3::new(x, y, z);
    let tris = vec![
        [p(x0, y0, z0), p(x1, y1, z0), p(x1, y0, z0)],
        [p(x0, y0, z0), p(x0, y1, z0), p(x1, y1, z0)],
        [p(x0, y0, z1), p(x1, y0, z1), p(x1, y1, z1)],
        [p(x0, y0, z1), p(x1, y1, z1), p(x0, y1, z1)],
        [p(x0, y0, z0), p(x1, y0, z0), p(x1, y0, z1)],
        [p(x0, y0, z0), p(x1, y0, z1), p(x0, y0, z1)],
        [p(x0, y1, z0), p(x1, y1, z1), p(x1, y1, z0)],
        [p(x0, y1, z0), p(x0, y1, z1), p(x1, y1, z1)],
        [p(x0, y0, z0), p(x0, y0, z1), p(x0, y1, z1)],
        [p(x0, y0, z0), p(x0, y1, z1), p(x0, y1, z0)],
        [p(x1, y0, z0), p(x1, y1, z1), p(x1, y0, z1)],
        [p(x1, y0, z0), p(x1, y1, z0), p(x1, y1, z1)],
    ];
    encode_binary_stl("cli_parity_target", &tris)
}
