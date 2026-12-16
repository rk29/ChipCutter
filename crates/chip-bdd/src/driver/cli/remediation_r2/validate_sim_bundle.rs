//! Real CLI subcommand drivers for `validate`, `simulate`, `build`, `reload-step`, and `bundle`
//! (`pack` / `unpack`) covering oblique & axis ray probes, smooth preview, surface finish,
//! benchmark output, tolerance recomputation, `--initial-stock-from-part`, cumulative `--all-setups`
//! carryover, filtered & carryover G-code builds, associative in-place STEP reloads, and `.chipz`
//! archive round-trips.

use std::collections::BTreeMap;

use chip_project::ProjectDocument;
use serde_json::Value;

use crate::{
    driver::{
        cli::{
            CliDriver, reload_project,
            remediation_r2::{expect_cli_err, is_human_text},
            run_cli, run_cli_json, run_cli_ok,
        },
        remediation_r2_types::{CliR2SimBuildReloadBundlePart, CliR2ValidatePhysicsPart},
    },
    registry::StepError,
};

impl CliDriver {
    pub(super) fn r2_pipeline_validate_physics(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2ValidatePhysicsPart, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_validate_phys",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();

        // 1. Clean human-readable `validate --generate --physics --machine generic`
        let h_val = run_cli_ok(
            &[
                "validate",
                &p,
                "--generate",
                "--physics",
                "--machine",
                "generic",
            ],
            "validate --generate --physics --machine (human)",
        )?;

        // 2. Structured JSON `validate --physics --json`
        let j_val: Value = run_cli_json(
            &["validate", &p, "--physics", "--json"],
            "validate --physics --json",
        )?;

        // 3. Aggressive cutting copy to trigger Critical machinability finding & `--strict-physics`
        let agg_path = dir.join("agg_validate.chip.toml");
        project
            .save_to_path(&agg_path)
            .map_err(|e| StepError::Execution(e.to_string()))?;
        let agg_s = agg_path.to_string_lossy().into_owned();
        let op0_id = project.setups[0].operations[0].id.clone();
        let _agg_edit = run_cli_ok(
            &[
                "op",
                "edit",
                &agg_s,
                "--op",
                &op0_id,
                "--rpm",
                "45000",
                "--feed",
                "6000",
                "--stepdown",
                "10",
            ],
            "make op aggressive for validate --strict-physics",
        )?;
        let agg_out = run_cli(&[
            "validate",
            &agg_s,
            "--physics",
            "--strict-physics",
            "--machine",
            "carvera-air",
        ]);
        let strict_rejected = !agg_out.success()
            && (agg_out.stderr.contains("strict-physics")
                || agg_out.stdout.contains("Machinability"));

        // 4. Invalid project (dangling tool reference) to exercise validation error output
        let mut broken = project.clone();
        if let Some(op) = broken
            .setups
            .first_mut()
            .and_then(|s| s.operations.first_mut())
        {
            op.tool_id = Some(chip_tools::ToolId("missing_tool_r2".to_string()));
        }
        let broken_path = dir.join("broken_validate.chip.toml");
        broken
            .save_to_path(&broken_path)
            .map_err(|e| StepError::Execution(e.to_string()))?;
        let broken_s = broken_path.to_string_lossy().into_owned();
        let broken_out = run_cli(&["validate", &broken_s]);
        let invalid_failed = !broken_out.success()
            && broken_out.stdout.contains("[ERROR]")
            && broken_out.stderr.contains("Validation FAILED");

        Ok(CliR2ValidatePhysicsPart {
            human_generate_physics_ok: is_human_text(&h_val.stdout)
                && h_val.stdout.contains("Toolpath Generation Summary")
                && h_val.stdout.contains("Machinability & Cutting Physics")
                && h_val.stdout.contains("Validation PASSED"),
            json_physics_ok: j_val["passed"].as_bool() == Some(true)
                && j_val["physics"].is_object(),
            strict_physics_rejected_aggressive: strict_rejected,
            invalid_project_validation_failed: invalid_failed,
        })
    }

    pub(super) fn r2_pipeline_sim_build_reload_bundle(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2SimBuildReloadBundlePart, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_sim_build_bundle",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();

        // 1. Human-readable Tri-Dexel simulation with oblique & axis ray probes, benchmark,
        //    surface finish, smooth preview, custom tolerance, stock STL export, & JSON report file
        let stl_out = dir.join("sim_stock_td.stl");
        let rep_out = dir.join("sim_reports").join("td_report.json");
        let stl_s = stl_out.to_string_lossy().into_owned();
        let rep_s = rep_out.to_string_lossy().into_owned();
        let h_td = run_cli_ok(
            &[
                "simulate",
                &p,
                "--engine",
                "tri-dexel",
                "--backend",
                "cpu",
                "--resolution",
                "standard",
                "--tolerance",
                "0.1",
                "--benchmark",
                "--surface-finish",
                "--smooth-preview",
                "--probe-ray",
                "0,0,20,0.3,0.4,-1",
                "--probe-ray",
                "0,0,20,0,0,-1",
                "--probe-ray",
                "-80,0,-5,1,0,0",
                "--export-stock-stl",
                &stl_s,
                "--report",
                &rep_s,
            ],
            "simulate tri-dexel oblique/axis rays + benchmark/finish/smooth/stl/report (human)",
        )?;
        let td_report_text = std::fs::read_to_string(&rep_out)
            .map_err(|e| StepError::Execution(format!("read sim report: {e}")))?;
        let td_report_json: Value = serde_json::from_str(&td_report_text)
            .map_err(|e| StepError::Execution(format!("parse sim report JSON: {e}")))?;
        let td_ray_probes_ok = td_report_json["setups"][0]["ray_probes"]
            .as_array()
            .is_some_and(|arr| {
                arr.len() == 3 && arr.iter().any(|r| r["hit"].as_bool() == Some(true))
            });
        let tridexel_ok = is_human_text(&h_td.stdout)
            && h_td.stdout.contains("Benchmark:")
            && h_td.stdout.contains("Surface Speed & Finish")
            && h_td.stdout.contains("Smooth Preview:")
            && h_td.stdout.contains("Ray Probe #1:")
            && h_td.stdout.contains("Exported stock STL")
            && h_td.stdout.contains("Wrote JSON simulation report")
            && stl_out.exists()
            && td_ray_probes_ok;

        // 2. Heightmap simulation with oblique & vertical ray probes + smooth preview + surface finish (JSON)
        let j_hm: Value = run_cli_json(
            &[
                "simulate",
                &p,
                "--engine",
                "heightmap",
                "--backend",
                "cpu",
                "--resolution",
                "standard",
                "--tolerance",
                "0.08",
                "--benchmark",
                "--surface-finish",
                "--smooth-preview",
                "--probe-ray",
                "0,0,20,0.3,0.4,-1",
                "--probe-ray",
                "0,0,20,0,0,-1",
                "--json",
            ],
            "simulate heightmap oblique/vertical rays (json)",
        )?;
        let heightmap_ok = j_hm["passed"].as_bool() == Some(true)
            && j_hm["setups"][0]["ray_probes"]
                .as_array()
                .is_some_and(|arr| {
                    arr.len() == 2 && arr.iter().any(|r| r["hit"].as_bool() == Some(true))
                })
            && j_hm["setups"][0]["smooth_preview"].is_object();

        // 3. `--setup 0 --initial-stock-from-part` (exercises `simulate_setup_from_part_solid`)
        let h_from_part = run_cli_ok(
            &[
                "simulate",
                &p,
                "--setup",
                "0",
                "--initial-stock-from-part",
                "--engine",
                "tri-dexel",
                "--backend",
                "cpu",
                "--surface-finish",
            ],
            "simulate --setup 0 --initial-stock-from-part (human)",
        )?;
        let from_part_ok =
            is_human_text(&h_from_part.stdout) && h_from_part.stdout.contains("Simulation PASSED");

        // 4. Duplicate setup, enable volumetric stock carryover from setup 0 -> setup 1,
        //    leave 0.5 mm axial finish allowance in setup 0, and skim-finish it in setup 1
        let setup0_id = project.setups[0].id.clone();
        let op0_id = project.setups[0].operations[0].id.clone();
        let _dup = run_cli_ok(
            &[
                "setup",
                "duplicate",
                &p,
                "--setup",
                "0",
                "--name",
                "Op 2 Carryover",
            ],
            "setup duplicate for carryover",
        )?;
        let _carry = run_cli_ok(
            &[
                "setup",
                "set-stock",
                &p,
                "--setup",
                "1",
                "--carryover-from",
                &setup0_id,
            ],
            "setup set-stock --carryover-from",
        )?;
        let op1_id = reload_project(&proj_path, "read op1 id")?.setups[1].operations[0]
            .id
            .clone();
        let _leave0 = run_cli_ok(
            &[
                "op",
                "edit",
                &p,
                "--setup",
                "0",
                "--op",
                &op0_id,
                "--stock-axial",
                "0.5",
            ],
            "op0 leave 0.5mm axial stock",
        )?;
        let _finish1 = run_cli_ok(
            &[
                "op",
                "edit",
                &p,
                "--setup",
                "1",
                "--op",
                &op1_id,
                "--top",
                "model_top+1.0",
                "--bottom",
                "model_top",
                "--stepdown",
                "0.5",
                "--stock-axial",
                "0.0",
            ],
            "op1 skim finish carried-over allowance",
        )?;

        // 5. Cumulative multi-setup `--all-setups` human-readable simulation
        let h_all = run_cli_ok(
            &[
                "simulate",
                &p,
                "--engine",
                "tri-dexel",
                "--backend",
                "cpu",
                "--all-setups",
            ],
            "simulate --all-setups cumulative carryover (human)",
        )?;
        let all_setups_ok = is_human_text(&h_all.stdout)
            && h_all.stdout.contains("Cumulative Multi-Setup Metrology")
            && h_all.stdout.contains("carried over from");

        // 6. Filtered `build --setup <id> --post grbl --allow-warnings` + full 2-setup carryover `build`
        let out_filtered = dir.join("build_filtered");
        let out_carry = dir.join("build_carryover");
        let of_s = out_filtered.to_string_lossy().into_owned();
        let oc_s = out_carry.to_string_lossy().into_owned();
        let h_build_f = run_cli_ok(
            &[
                "build",
                &p,
                "--output-dir",
                &of_s,
                "--setup",
                &setup0_id,
                "--post",
                "grbl",
                "--allow-warnings",
            ],
            "build --setup --post --allow-warnings",
        )?;
        let h_build_c = run_cli_ok(
            &["build", &p, "--output-dir", &oc_s, "--allow-warnings"],
            "build multi-setup carryover",
        )?;
        let carry_summary_text = std::fs::read_to_string(out_carry.join("build_summary.json"))
            .map_err(|e| StepError::Execution(format!("read carryover build summary: {e}")))?;
        let carry_summary: Value = serde_json::from_str(&carry_summary_text)
            .map_err(|e| StepError::Execution(format!("parse carryover build summary: {e}")))?;
        let builds_ok = h_build_f.stdout.contains("Build SUCCEEDED")
            && out_filtered.join("build_summary.json").exists()
            && h_build_c.stdout.contains("Build SUCCEEDED")
            && carry_summary["files"]
                .as_array()
                .is_some_and(|arr| arr.len() >= 2);

        // 7. Negative error cases for `simulate` and `build`
        let mut broken = reload_project(&proj_path, "clone for invalid sim/build")?;
        if let Some(op) = broken
            .setups
            .first_mut()
            .and_then(|s| s.operations.first_mut())
        {
            op.tool_id = Some(chip_tools::ToolId("missing_tool_sim_r2".to_string()));
        }
        let broken_path = dir.join("broken_sim_build.chip.toml");
        broken
            .save_to_path(&broken_path)
            .map_err(|e| StepError::Execution(e.to_string()))?;
        let broken_s = broken_path.to_string_lossy().into_owned();
        let bad_out_dir = dir.join("build_bad_out").to_string_lossy().into_owned();
        let errs: &[(&str, &[&str])] = &[
            (
                "simulate bad probe-ray count",
                &["simulate", &p, "--probe-ray", "1,2,3"],
            ),
            (
                "simulate zero probe-ray dir",
                &["simulate", &p, "--probe-ray", "0,0,10,0,0,0"],
            ),
            (
                "simulate bad rotary-u-zone",
                &["simulate", &p, "--rotary-u-zone", "10,-5"],
            ),
            (
                "simulate nonexistent setup filter",
                &["simulate", &p, "--setup", "no_such_setup_r2"],
            ),
            (
                "simulate invalid project",
                &["simulate", &broken_s, "--backend", "cpu"],
            ),
            (
                "build nonexistent setup filter",
                &[
                    "build",
                    &p,
                    "--output-dir",
                    &bad_out_dir,
                    "--setup",
                    "no_such_setup_r2",
                ],
            ),
            (
                "build invalid project",
                &["build", &broken_s, "--output-dir", &bad_out_dir],
            ),
        ];
        let mut rejected = 0usize;
        for (lbl, argv) in errs {
            if expect_cli_err(argv, lbl)? {
                rejected += 1;
            }
        }

        // 8. Suppress Op 2's operation so `reload-step` exercises in-place reload (no `--step`)
        //    and prints both Rebound/Skipped outcomes in human and JSON modes
        let op2_id = reload_project(&proj_path, "read op2 id")?.setups[1].operations[0]
            .id
            .clone();
        let _sup = run_cli_ok(
            &["op", "suppress", &p, "--setup", "1", "--op", &op2_id],
            "suppress op2 before reload-step",
        )?;
        let h_reload = run_cli_ok(&["reload-step", &p], "reload-step in-place (human)")?;
        let j_reload: Value = run_cli_json(
            &["reload-step", &p, "--json"],
            "reload-step in-place (json)",
        )?;
        let reload_ok = is_human_text(&h_reload.stdout)
            && h_reload.stdout.contains("Associative STEP Reload")
            && h_reload.stdout.contains("[SKIPPED ]")
            && j_reload["passed"].as_bool() == Some(true);

        // 9. Portable `.chipz` bundle `pack` and `unpack` round-trip
        let chipz_path = dir.join("r2_bundle.chipz");
        let unpack_dir = dir.join("r2_unpacked");
        let chipz_s = chipz_path.to_string_lossy().into_owned();
        let unpack_s = unpack_dir.to_string_lossy().into_owned();
        let h_pack = run_cli_ok(&["bundle", "pack", &p, "--output", &chipz_s], "bundle pack")?;
        let h_unpack = run_cli_ok(
            &["bundle", "unpack", &chipz_s, "--output-dir", &unpack_s],
            "bundle unpack",
        )?;
        let unpacked_proj = reload_project(
            &unpack_dir.join("project.chip.toml"),
            "reload unpacked project",
        )?;
        let bundle_ok = h_pack.stdout.contains("Packed portable bundle")
            && chipz_path.exists()
            && h_unpack.stdout.contains("Unpacked")
            && unpacked_proj.setups.len() == 2;

        let after = reload_project(&proj_path, "after r2 sim/build/reload/bundle")?;
        *project = after;

        Ok(CliR2SimBuildReloadBundlePart {
            tridexel_oblique_probe_and_human_metrics_ok: tridexel_ok,
            heightmap_oblique_probe_and_json_ok: heightmap_ok,
            initial_stock_from_part_ok: from_part_ok,
            all_setups_carryover_human_ok: all_setups_ok,
            filtered_and_carryover_builds_ok: builds_ok,
            reload_step_inplace_human_and_json_ok: reload_ok,
            bundle_pack_and_unpack_ok: bundle_ok,
            invalid_sim_and_build_inputs_rejected: rejected,
        })
    }
}
