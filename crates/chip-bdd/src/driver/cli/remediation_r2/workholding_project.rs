//! `p45-r2` CLI driver implementations for `workholding`, `project`, and `keepout` subcommands
//! (`cli_setup_op_workholding_commands.feature` Scenario 8 &
//! `cli_project_pipeline_and_profiles.feature` Scenario 9).

use std::collections::{BTreeMap, BTreeSet};

use chip_cad::encode_binary_stl;
use chip_math::DVec3;
use chip_project::ProjectDocument;
use serde_json::Value;

use crate::{
    driver::{
        TempWorkspacePool,
        cli::{
            CliDriver, reload_project,
            remediation_r2::{expect_cli_err, is_human_text},
            run_cli_json, run_cli_ok,
        },
        remediation_r2_types::{
            CliR2KeepoutManagePart, CliR2ProjectManagePart, CliR2WorkholdingParametricPart,
            CliR2WorkholdingPlateWizardsPart,
        },
    },
    registry::StepError,
};

fn tiny_stl_bytes() -> Vec<u8> {
    let p = |x, y, z| DVec3::new(x, y, z);
    let tris = vec![
        [p(0.0, 0.0, 0.0), p(10.0, 10.0, 0.0), p(10.0, 0.0, 0.0)],
        [p(0.0, 0.0, 0.0), p(0.0, 10.0, 0.0), p(10.0, 10.0, 0.0)],
        [p(0.0, 0.0, 5.0), p(10.0, 0.0, 5.0), p(10.0, 10.0, 5.0)],
        [p(0.0, 0.0, 5.0), p(10.0, 10.0, 5.0), p(0.0, 10.0, 5.0)],
        [p(0.0, 0.0, 0.0), p(10.0, 0.0, 0.0), p(10.0, 0.0, 5.0)],
        [p(0.0, 0.0, 0.0), p(10.0, 0.0, 5.0), p(0.0, 0.0, 5.0)],
        [p(0.0, 10.0, 0.0), p(10.0, 10.0, 5.0), p(10.0, 10.0, 0.0)],
        [p(0.0, 10.0, 0.0), p(0.0, 10.0, 5.0), p(10.0, 10.0, 5.0)],
        [p(0.0, 0.0, 0.0), p(0.0, 0.0, 5.0), p(0.0, 10.0, 5.0)],
        [p(0.0, 0.0, 0.0), p(0.0, 10.0, 5.0), p(0.0, 10.0, 0.0)],
        [p(10.0, 0.0, 0.0), p(10.0, 10.0, 5.0), p(10.0, 0.0, 5.0)],
        [p(10.0, 0.0, 0.0), p(10.0, 10.0, 0.0), p(10.0, 10.0, 5.0)],
    ];
    encode_binary_stl("r2_tiny_fixture", &tris)
}

impl CliDriver {
    pub(super) fn r2_workholding_parametric(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2WorkholdingParametricPart, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_wh_param",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let mut kinds = BTreeSet::new();

        // Vise: generic with parallels + inception-low-profile with step-smooth-3mm & include-body
        let hv1 = run_cli_ok(
            &[
                "workholding",
                "add-vise",
                &p,
                "--setup",
                "0",
                "--preset",
                "generic",
                "--axis",
                "y",
                "--fixed-side",
                "positive",
                "--parallels",
                "--no-body",
                "--jaw-width",
                "100",
                "--jaw-thickness",
                "18",
                "--jaw-height",
                "36",
                "--grip-depth",
                "5",
            ],
            "workholding add-vise generic (human)",
        )?;
        let jv2: Value = run_cli_json(
            &[
                "workholding",
                "add-vise",
                &p,
                "--setup",
                "0",
                "--preset",
                "inception-low-profile",
                "--jaw-mode",
                "step-smooth-3mm",
                "--axis",
                "x",
                "--fixed-side",
                "negative",
                "--include-body",
                "true",
                "--step-depth",
                "3",
                "--step-height",
                "3",
                "--json",
            ],
            "workholding add-vise inception (json)",
        )?;
        kinds.insert("vise".to_string());

        // Clamp (human + json)
        let hc1 = run_cli_ok(
            &[
                "workholding",
                "add-clamp",
                &p,
                "--setup",
                "0",
                "--x",
                "35",
                "--y",
                "0",
                "--yaw",
                "0",
                "--z-ref",
                "stock_top",
                "--z-offset",
                "0",
            ],
            "workholding add-clamp (human)",
        )?;
        let _jc2: Value = run_cli_json(
            &[
                "workholding",
                "add-clamp",
                &p,
                "--setup",
                "0",
                "--x",
                "-35",
                "--y",
                "0",
                "--yaw",
                "180",
                "--z-ref",
                "wcs_origin",
                "--json",
            ],
            "workholding add-clamp (json)",
        )?;
        kinds.insert("clamp".to_string());

        // Spoilboard (human + json)
        let hsp = run_cli_ok(
            &[
                "workholding",
                "add-spoilboard",
                &p,
                "--setup",
                "0",
                "--z-ref",
                "stock_bottom",
                "--thickness",
                "18",
                "--margin-xy",
                "20",
                "--allowed-overcut",
                "0.5",
            ],
            "workholding add-spoilboard (human)",
        )?;
        kinds.insert("spoilboard".to_string());

        // V-block (round auto + square-diamond explicit-z pair + bridge-clamp)
        let hvb1 = run_cli_ok(
            &[
                "workholding",
                "add-vblock",
                &p,
                "--setup",
                "0",
                "--axis",
                "x",
                "--stock-profile",
                "round",
                "--seat-mode",
                "auto",
                "--bridge-clamp",
                "true",
            ],
            "workholding add-vblock round (human)",
        )?;
        let _jvb2: Value = run_cli_json(
            &[
                "workholding",
                "add-vblock",
                &p,
                "--setup",
                "0",
                "--axis",
                "y",
                "--stock-profile",
                "square-diamond",
                "--seat-mode",
                "explicit-z",
                "--pair-count",
                "2",
                "--pair-spacing",
                "40",
                "--no-bridge-clamp",
                "--json",
            ],
            "workholding add-vblock pair (json)",
        )?;
        kinds.insert("vblock".to_string());

        // Parallels (presets + explicit spacing)
        let hpar1 = run_cli_ok(
            &[
                "workholding",
                "add-parallels",
                &p,
                "--setup",
                "0",
                "--preset",
                "thin-eighth",
                "--axis",
                "y",
                "--width",
                "3.175",
                "--height",
                "25.4",
                "--length",
                "100",
            ],
            "workholding add-parallels thin-eighth (human)",
        )?;
        let _jpar2: Value = run_cli_json(
            &[
                "workholding",
                "add-parallels",
                &p,
                "--setup",
                "0",
                "--preset",
                "heavy-6mm",
                "--axis",
                "x",
                "--spacing",
                "60",
                "--json",
            ],
            "workholding add-parallels heavy-6mm explicit spacing (json)",
        )?;
        kinds.insert("parallels".to_string());

        // 1-2-3 setup blocks (imperial 1-up single, metric 2-up riser-pair, 3-up end-stop)
        let hb1 = run_cli_ok(
            &[
                "workholding",
                "add-block-123",
                &p,
                "--setup",
                "0",
                "--standard",
                "imperial",
                "--orientation",
                "1-up",
                "--layout",
                "single",
            ],
            "workholding add-block-123 imperial 1-up (human)",
        )?;
        let _jb2: Value = run_cli_json(
            &[
                "workholding",
                "add-block-123",
                &p,
                "--setup",
                "0",
                "--standard",
                "metric",
                "--orientation",
                "2-up",
                "--layout",
                "riser-pair",
                "--pair-spacing",
                "70",
                "--json",
            ],
            "workholding add-block-123 metric 2-up (json)",
        )?;
        let _hb3 = run_cli_ok(
            &[
                "workholding",
                "add-block-123",
                &p,
                "--setup",
                "0",
                "--standard",
                "metric",
                "--orientation",
                "3-up",
                "--layout",
                "end-stop",
            ],
            "workholding add-block-123 metric 3-up end-stop",
        )?;
        kinds.insert("block-123".to_string());

        // Rotary modules (carvera-air, makera-z1, custom + 3-jaw/4-jaw + forward/reverse + tailstock/base-plate)
        let hrot1 = run_cli_ok(
            &[
                "workholding",
                "add-rotary",
                &p,
                "--setup",
                "0",
                "--preset",
                "carvera-air",
                "--chuck",
                "3-jaw",
                "--jaws",
                "forward",
                "--axis",
                "x",
                "--chuck-end",
                "negative",
                "--tailstock",
                "--base-plate",
            ],
            "workholding add-rotary carvera-air (human)",
        )?;
        let _jrot2: Value = run_cli_json(
            &[
                "workholding",
                "add-rotary",
                &p,
                "--setup",
                "0",
                "--preset",
                "makera-z1",
                "--chuck",
                "4-jaw",
                "--jaws",
                "reverse",
                "--axis",
                "y",
                "--chuck-end",
                "positive",
                "--no-tailstock",
                "--no-base-plate",
                "--json",
            ],
            "workholding add-rotary makera-z1 (json)",
        )?;
        let _hrot3 = run_cli_ok(
            &[
                "workholding",
                "add-rotary",
                &p,
                "--setup",
                "0",
                "--preset",
                "custom",
                "--axis",
                "z",
            ],
            "workholding add-rotary custom z",
        )?;
        kinds.insert("rotary".to_string());

        // List human & json
        let h_list = run_cli_ok(
            &["workholding", "list", &p, "--setup", "0"],
            "workholding list (human)",
        )?;
        let j_list: Value = run_cli_json(
            &["workholding", "list", &p, "--setup", "0", "--json"],
            "workholding list (json)",
        )?;

        // Remove human & json
        let rm_id1 = jv2["fixture_id"].as_str().unwrap_or("vise_2").to_string();
        let h_rm = run_cli_ok(
            &["workholding", "remove", &p, "--setup", "0", "--id", &rm_id1],
            "workholding remove (human)",
        )?;
        let j_rm: Value = run_cli_json(
            &[
                "workholding",
                "remove",
                &p,
                "--setup",
                "0",
                "--id",
                "0",
                "--json",
            ],
            "workholding remove index 0 (json)",
        )?;

        // Invalid workholding input errors
        let errs: &[(&str, &[&str])] = &[
            (
                "bad vise preset",
                &["workholding", "add-vise", &p, "--preset", "bogus"],
            ),
            (
                "bad jaw mode",
                &["workholding", "add-vise", &p, "--jaw-mode", "bogus"],
            ),
            (
                "bad vise axis",
                &["workholding", "add-vise", &p, "--axis", "z"],
            ),
            (
                "bad fixed side",
                &["workholding", "add-vise", &p, "--fixed-side", "up"],
            ),
            (
                "bad z-ref",
                &["workholding", "add-spoilboard", &p, "--z-ref", "ceiling"],
            ),
            (
                "bad rotary preset",
                &["workholding", "add-rotary", &p, "--preset", "bogus"],
            ),
            (
                "bad rotary chuck",
                &["workholding", "add-rotary", &p, "--chuck", "7-jaw"],
            ),
            (
                "bad rotary jaws",
                &["workholding", "add-rotary", &p, "--jaws", "sideways"],
            ),
            (
                "bad vblock pair-count",
                &["workholding", "add-vblock", &p, "--pair-count", "3"],
            ),
            (
                "bad parallels preset",
                &["workholding", "add-parallels", &p, "--preset", "bogus"],
            ),
            (
                "bad block123 std",
                &["workholding", "add-block-123", &p, "--standard", "cubit"],
            ),
            (
                "bad block123 orient",
                &["workholding", "add-block-123", &p, "--orientation", "9-up"],
            ),
            (
                "bad block123 layout",
                &["workholding", "add-block-123", &p, "--layout", "stack"],
            ),
            (
                "remove missing fixture",
                &["workholding", "remove", &p, "--id", "no_such_fix"],
            ),
        ];
        let mut rejected = 0usize;
        for (lbl, argv) in errs {
            if expect_cli_err(argv, lbl)? {
                rejected += 1;
            }
        }

        let after = reload_project(&proj_path, "after r2 workholding parametric")?;
        *project = after;

        Ok(CliR2WorkholdingParametricPart {
            fixture_kinds_added: kinds,
            list_human_and_json_ok: is_human_text(&h_list.stdout)
                && is_human_text(&hv1.stdout)
                && is_human_text(&hc1.stdout)
                && is_human_text(&hsp.stdout)
                && is_human_text(&hvb1.stdout)
                && is_human_text(&hpar1.stdout)
                && is_human_text(&hb1.stdout)
                && is_human_text(&hrot1.stdout)
                && j_list["setups"][0]["fixtures"]
                    .as_array()
                    .is_some_and(|a| !a.is_empty()),
            remove_human_and_json_ok: is_human_text(&h_rm.stdout) && j_rm["removed_id"].is_string(),
            invalid_workholding_inputs_rejected: rejected,
        })
    }

    pub(super) fn r2_workholding_plate_wizards(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2WorkholdingPlateWizardsPart, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_wh_plate",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();

        // Exercise 5 plate presets + 5 grid patterns + pitch/size/thickness/origin-xy
        let mut presets_ok = 0usize;
        let plate_specs = [
            ("smw-20mm", "checkerboard", false),
            ("smw-carvera-air-20mm", "staggered-combined", true),
            ("smw-half-inch", "combined", false),
            ("smw-1in", "rows", true),
            ("smw-10mm", "staggered-rows", false),
        ];
        let mut last_plate_id = String::new();
        let mut human_ok = true;
        let mut json_ok = true;
        for (preset, pat, use_json) in plate_specs {
            let mut argv = vec![
                "workholding",
                "add-plate",
                &p,
                "--setup",
                "0",
                "--preset",
                preset,
                "--pattern",
                pat,
                "--pitch",
                "20",
                "--size",
                "220x180",
                "--thickness",
                "16",
                "--origin-xy",
                "0,0",
            ];
            if use_json {
                argv.push("--json");
                let v: Value = run_cli_json(&argv, preset)?;
                last_plate_id = v["fixture_id"].as_str().unwrap_or_default().to_string();
                json_ok &= !last_plate_id.is_empty();
            } else {
                let h = run_cli_ok(&argv, preset)?;
                human_ok &= is_human_text(&h.stdout);
            }
            presets_ok += 1;
        }
        let _h_custom_plate = run_cli_ok(
            &[
                "workholding",
                "add-plate",
                &p,
                "--setup",
                "0",
                "--preset",
                "custom",
                "--size",
                "200,150",
            ],
            "add-plate custom",
        )?;

        // Add snapped dowel pins & bolt-down clamps (human + json)
        let h_pin = run_cli_ok(
            &[
                "workholding",
                "add-pin",
                &p,
                "--setup",
                "0",
                "--fixture",
                &last_plate_id,
                "--grid",
                "1,1",
                "--diameter",
                "6",
                "--protrusion",
                "5",
                "--reference-datum",
                "--snap",
            ],
            "add-pin (human)",
        )?;
        let j_pin: Value = run_cli_json(
            &[
                "workholding",
                "add-pin",
                &p,
                "--setup",
                "0",
                "--fixture",
                &last_plate_id,
                "--grid",
                "-1,1",
                "--snap",
                "--json",
            ],
            "add-pin (json)",
        )?;
        let h_cl = run_cli_ok(
            &[
                "workholding",
                "add-plate-clamp",
                &p,
                "--setup",
                "0",
                "--fixture",
                &last_plate_id,
                "--grid",
                "2,0",
                "--yaw",
                "180",
                "--strap",
                "40x16x10",
                "--nose",
                "6",
                "--snap",
            ],
            "add-plate-clamp (human)",
        )?;
        let j_cl: Value = run_cli_json(
            &[
                "workholding",
                "add-plate-clamp",
                &p,
                "--setup",
                "0",
                "--fixture",
                &last_plate_id,
                "--grid",
                "-2,0",
                "--yaw",
                "0",
                "--snap",
                "--json",
            ],
            "add-plate-clamp (json)",
        )?;
        human_ok &= is_human_text(&h_pin.stdout) && is_human_text(&h_cl.stdout);
        json_ok &= j_pin["pin_id"].is_string() && j_cl["clamp_id"].is_string();

        // Separate clean copies for flip-jig, plate-flip-wizard, and soft-jaws (both human and json)
        let clean_fj = dir.join("clean_fj.chip.toml");
        let clean_pfw = dir.join("clean_pfw.chip.toml");
        let clean_sj = dir.join("clean_sj.chip.toml");
        let base_proj = project.clone();
        base_proj
            .save_to_path(&clean_fj)
            .map_err(|e| StepError::Execution(e.to_string()))?;
        base_proj
            .save_to_path(&clean_pfw)
            .map_err(|e| StepError::Execution(e.to_string()))?;
        base_proj
            .save_to_path(&clean_sj)
            .map_err(|e| StepError::Execution(e.to_string()))?;
        let fj_s = clean_fj.to_string_lossy().into_owned();
        let pfw_s = clean_pfw.to_string_lossy().into_owned();
        let sj_s = clean_sj.to_string_lossy().into_owned();

        let h_fj = run_cli_ok(
            &[
                "workholding",
                "flip-jig",
                &fj_s,
                "--setup",
                "0",
                "--axis",
                "x",
                "--count",
                "2",
                "--pin-dia",
                "6",
            ],
            "workholding flip-jig (human)",
        )?;
        let fj_out2 = dir.join("clean_fj_y.chip.toml");
        let fj_out2_s = fj_out2.to_string_lossy().into_owned();
        base_proj
            .save_to_path(&fj_out2)
            .map_err(|e| StepError::Execution(e.to_string()))?;
        let j_fj: Value = run_cli_json(
            &[
                "workholding",
                "flip-jig",
                &fj_out2_s,
                "--setup",
                "0",
                "--axis",
                "y",
                "--count",
                "4",
                "--no-spoilboard",
                "--json",
            ],
            "workholding flip-jig 4-pin y (json)",
        )?;

        let h_pfw = run_cli_ok(
            &[
                "workholding",
                "plate-flip-wizard",
                &pfw_s,
                "--setup",
                "0",
                "--preset",
                "smw-20mm",
                "--flip-axis",
                "x",
                "--pin-count",
                "2",
                "--clamp-count",
                "2",
                "--include-vise-prep",
                "true",
                "--probed-pin-wcs",
                "true",
                "--z-datum",
                "stock-top",
                "--localized-facing",
                "true",
                "--perimeter-tabs",
                "true",
                "--emit-probe-macro",
                "true",
            ],
            "workholding plate-flip-wizard (human)",
        )?;
        let pfw_out2 = dir.join("clean_pfw_y.chip.toml");
        let pfw_out2_s = pfw_out2.to_string_lossy().into_owned();
        base_proj
            .save_to_path(&pfw_out2)
            .map_err(|e| StepError::Execution(e.to_string()))?;
        let j_pfw: Value = run_cli_json(
            &[
                "workholding",
                "plate-flip-wizard",
                &pfw_out2_s,
                "--setup",
                "0",
                "--preset",
                "smw-carvera-air-20mm",
                "--flip-axis",
                "y",
                "--pin-count",
                "4",
                "--pin-dia",
                "6",
                "--pin-protrusion",
                "5",
                "--pin-depth",
                "8",
                "--clamp-count",
                "0",
                "--json",
            ],
            "workholding plate-flip-wizard 4-pin y (json)",
        )?;

        let stl_dir1 = dir.join("sj_stl_h");
        let stl_dir2 = dir.join("sj_stl_j");
        let sd1_s = stl_dir1.to_string_lossy().into_owned();
        let sd2_s = stl_dir2.to_string_lossy().into_owned();
        let h_sj = run_cli_ok(
            &[
                "workholding",
                "soft-jaws",
                &sj_s,
                "--setup",
                "0",
                "--bolt-pattern",
                "milo4",
                "--add-setup",
                "--export-stl-dir",
                &sd1_s,
            ],
            "workholding soft-jaws (human)",
        )?;
        let j_sj: Value = run_cli_json(
            &[
                "workholding",
                "soft-jaws",
                &sj_s,
                "--setup",
                "0",
                "--bolt-pattern",
                "kurt6",
                "--export-stl-dir",
                &sd2_s,
                "--json",
            ],
            "workholding soft-jaws (json)",
        )?;

        let errs: &[(&str, &[&str])] = &[
            (
                "bad plate preset",
                &["workholding", "add-plate", &p, "--preset", "bogus"],
            ),
            (
                "bad plate pattern",
                &["workholding", "add-plate", &p, "--pattern", "hex"],
            ),
            (
                "bad plate pitch",
                &["workholding", "add-plate", &p, "--pitch", "0"],
            ),
            (
                "bad plate size",
                &["workholding", "add-plate", &p, "--size", "100"],
            ),
            (
                "bad pin grid",
                &[
                    "workholding",
                    "add-pin",
                    &p,
                    "--fixture",
                    &last_plate_id,
                    "--grid",
                    "bad",
                ],
            ),
            (
                "bad pin dia",
                &[
                    "workholding",
                    "add-pin",
                    &p,
                    "--fixture",
                    &last_plate_id,
                    "--grid",
                    "0,0",
                    "--diameter",
                    "0",
                ],
            ),
            (
                "bad clamp strap",
                &[
                    "workholding",
                    "add-plate-clamp",
                    &p,
                    "--fixture",
                    &last_plate_id,
                    "--grid",
                    "0,0",
                    "--strap",
                    "10x10",
                ],
            ),
            (
                "soft-jaws neither mode",
                &["workholding", "soft-jaws", &sj_s, "--setup", "0"],
            ),
            (
                "bad bolt pattern",
                &[
                    "workholding",
                    "soft-jaws",
                    &sj_s,
                    "--add-setup",
                    "--bolt-pattern",
                    "bogus",
                ],
            ),
            (
                "bad flip-jig count",
                &["workholding", "flip-jig", &fj_s, "--count", "3"],
            ),
        ];
        let mut rejected = 0usize;
        for (lbl, argv) in errs {
            if expect_cli_err(argv, lbl)? {
                rejected += 1;
            }
        }

        human_ok &= is_human_text(&h_fj.stdout)
            && is_human_text(&h_pfw.stdout)
            && is_human_text(&h_sj.stdout);
        json_ok &= j_fj["pin_count"].as_u64() == Some(4)
            && j_pfw["setup2_id"].is_string()
            && j_sj["fixed_jaw_triangles"].as_u64().is_some_and(|n| n > 0);

        let after = reload_project(&proj_path, "after r2 plate/wizards")?;
        *project = after;

        Ok(CliR2WorkholdingPlateWizardsPart {
            plate_presets_verified: presets_ok,
            pin_and_clamp_snapped_ok: h_pin.success() && h_cl.success(),
            flip_jig_wizard_ok: h_fj.success() && j_fj["pin_count"].as_u64() == Some(4),
            plate_flip_wizard_ok: h_pfw.success() && j_pfw["setup2_id"].is_string(),
            soft_jaws_setup_and_stl_ok: stl_dir1.join("fixed_jaw.stl").exists()
                && stl_dir1.join("movable_jaw.stl").exists()
                && stl_dir2.join("fixed_jaw.stl").exists(),
            human_and_json_ok: human_ok && json_ok,
            invalid_plate_inputs_rejected: rejected,
        })
    }

    pub(super) fn r2_project_manage(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2ProjectManagePart, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_project",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();

        // project new (3D human + pure-2d json)
        let new_3d = dir.join("new_3d.chip.toml");
        let new_2d = dir.join("new_2d.chip.toml");
        let n3_s = new_3d.to_string_lossy().into_owned();
        let n2_s = new_2d.to_string_lossy().into_owned();
        let h_n3 = run_cli_ok(
            &[
                "project",
                "new",
                &n3_s,
                "--name",
                "Shop 3D Job",
                "--units",
                "mm",
                "--machine",
                "carvera-air",
                "--material",
                "aluminum-6061-t6",
                "--stock-x",
                "100",
                "--stock-y",
                "80",
                "--stock-z",
                "20",
            ],
            "project new 3D (human)",
        )?;
        let j_n2: Value = run_cli_json(
            &[
                "project",
                "new",
                &n2_s,
                "--pure-2d",
                "--units",
                "in",
                "--stock-x",
                "200",
                "--stock-y",
                "150",
                "--stock-z",
                "12",
                "--material",
                "Custom Hardwood",
                "--json",
            ],
            "project new pure-2d (json)",
        )?;

        // project info (human + json)
        let h_info = run_cli_ok(&["project", "info", &p], "project info (human)")?;
        let j_info: Value =
            run_cli_json(&["project", "info", &p, "--json"], "project info (json)")?;

        // project set-properties (human + json)
        let h_props = run_cli_ok(
            &[
                "project",
                "set-properties",
                &p,
                "--name",
                "Renamed Job",
                "--units",
                "in",
                "--machine",
                "generic",
                "--material",
                "brass-c360",
                "--apply-presets",
                "--sync-setups",
            ],
            "project set-properties (human)",
        )?;
        let j_props: Value = run_cli_json(
            &[
                "project",
                "set-properties",
                &p,
                "--units",
                "mm",
                "--material",
                "aluminum-6061-t6",
                "--json",
            ],
            "project set-properties (json)",
        )?;

        // project swap-machine (--dry-run human + applied human + applied json)
        let h_sw_dry = run_cli_ok(
            &[
                "project",
                "swap-machine",
                &p,
                "--machine",
                "carvera-air",
                "--dry-run",
            ],
            "project swap-machine dry-run (human)",
        )?;
        let h_sw_app = run_cli_ok(
            &[
                "project",
                "swap-machine",
                &p,
                "--machine",
                "carvera-air",
                "--prune-unused",
            ],
            "project swap-machine apply (human)",
        )?;
        let j_sw_app: Value = run_cli_json(
            &[
                "project",
                "swap-machine",
                &p,
                "--machine",
                "generic",
                "--json",
            ],
            "project swap-machine apply (json)",
        )?;

        // add-model (fixture human + part json), list-models (human + json), remove-model (human + json)
        let stl_path = TempWorkspacePool::write_file(&dir, "extra_part.stl", &tiny_stl_bytes())?;
        let stl_s = stl_path.to_string_lossy().into_owned();
        let h_am = run_cli_ok(
            &[
                "project",
                "add-model",
                &p,
                &stl_s,
                "--role",
                "fixture",
                "--id",
                "fix_m1",
            ],
            "project add-model fixture (human)",
        )?;
        let j_am: Value = run_cli_json(
            &[
                "project",
                "add-model",
                &p,
                &stl_s,
                "--role",
                "part",
                "--id",
                "part_m2",
                "--json",
            ],
            "project add-model part (json)",
        )?;
        let h_lm = run_cli_ok(
            &["project", "list-models", &p],
            "project list-models (human)",
        )?;
        let j_lm: Value = run_cli_json(
            &["project", "list-models", &p, "--json"],
            "project list-models (json)",
        )?;
        let h_rm = run_cli_ok(
            &["project", "remove-model", &p, "--id", "fix_m1"],
            "project remove-model (human)",
        )?;
        let j_rm: Value = run_cli_json(
            &["project", "remove-model", &p, "--id", "part_m2", "--json"],
            "project remove-model (json)",
        )?;

        // project save (human + json)
        let h_save = run_cli_ok(&["project", "save", &p], "project save (human)")?;
        let j_save: Value =
            run_cli_json(&["project", "save", &p, "--json"], "project save (json)")?;

        let errs: &[(&str, &[&str])] = &[
            (
                "new bad stock-z",
                &["project", "new", &n3_s, "--pure-2d", "--stock-z", "0"],
            ),
            (
                "new bad stock-xy",
                &[
                    "project",
                    "new",
                    &n3_s,
                    "--pure-2d",
                    "--stock-x",
                    "-1",
                    "--stock-y",
                    "10",
                ],
            ),
            (
                "set-props empty name",
                &["project", "set-properties", &p, "--name", "  "],
            ),
            (
                "add-model bad role",
                &["project", "add-model", &p, &stl_s, "--role", "alien"],
            ),
            (
                "remove missing model",
                &["project", "remove-model", &p, "--id", "no_such_m"],
            ),
        ];
        let mut rejected = 0usize;
        for (lbl, argv) in errs {
            if expect_cli_err(argv, lbl)? {
                rejected += 1;
            }
        }

        let after = reload_project(&proj_path, "after r2 project manage")?;
        *project = after;

        Ok(CliR2ProjectManagePart {
            created_3d_and_pure_2d_ok: is_human_text(&h_n3.stdout)
                && j_n2["info"]["pure_2d"].as_bool() == Some(true),
            info_human_and_json_ok: is_human_text(&h_info.stdout)
                && j_info["project_name"].is_string(),
            set_properties_ok: is_human_text(&h_props.stdout)
                && j_props["info"]["workpiece_material_id"].as_str() == Some("aluminum-6061-t6"),
            swap_machine_dry_run_and_apply_ok: is_human_text(&h_sw_dry.stdout)
                && is_human_text(&h_sw_app.stdout)
                && j_sw_app["target_machine_id"].as_str() == Some("generic"),
            model_add_list_remove_ok: is_human_text(&h_am.stdout)
                && j_am["id"].as_str() == Some("part_m2")
                && is_human_text(&h_lm.stdout)
                && j_lm["model_count"].as_u64().is_some_and(|n| n >= 3)
                && is_human_text(&h_rm.stdout)
                && j_rm["removed_id"].as_str() == Some("part_m2"),
            canonical_save_ok: is_human_text(&h_save.stdout)
                && j_save["schema_version"].as_u64().is_some_and(|v| v >= 1),
            invalid_project_inputs_rejected: rejected,
        })
    }

    pub(super) fn r2_keepout_manage(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2KeepoutManagePart, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_keepout",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let op_id = project.setups[0]
            .operations
            .first()
            .map(|o| o.id.clone())
            .unwrap_or_else(|| "op_1".to_string());

        // Add box keep-out (human) + geometry keep-out (json)
        let h_add = run_cli_ok(
            &[
                "keepout",
                "add",
                &p,
                "--id",
                "ko_box_1",
                "--name",
                "Clamp Zone",
                "--box",
                "10,10,5,12,12,8",
                "--yaw",
                "15",
                "--setup",
                "0",
                "--radial-clearance",
                "2.0",
                "--axial-clearance",
                "1.5",
                "--suppressed",
            ],
            "keepout add --box (human)",
        )?;
        let j_add: Value = run_cli_json(
            &[
                "keepout",
                "add",
                &p,
                "--id",
                "ko_face_2",
                "--faces",
                "0",
                "--radial-clearance",
                "1.0",
                "--json",
            ],
            "keepout add --faces (json)",
        )?;

        // Edit keepout (human + json, including clearing clearances with `none` & --clear-geometry)
        let h_ed = run_cli_ok(
            &[
                "keepout",
                "edit",
                &p,
                "--id",
                "ko_box_1",
                "--name",
                "Edited Clamp Zone",
                "--radial-clearance",
                "none",
                "--axial-clearance",
                "none",
                "--suppressed",
                "false",
            ],
            "keepout edit clear clearances (human)",
        )?;
        let j_ed: Value = run_cli_json(
            &[
                "keepout",
                "edit",
                &p,
                "--id",
                "ko_face_2",
                "--clear-geometry",
                "--faces",
                "0",
                "--radial-clearance",
                "1.5",
                "--json",
            ],
            "keepout edit clear-geometry (json)",
        )?;

        // Link, unlink, apply-to-setup (link + unlink + avoid-all-fixtures)
        let h_lnk = run_cli_ok(
            &["keepout", "link", &p, "--id", "ko_box_1", "--op", &op_id],
            "keepout link (human)",
        )?;
        let h_unl = run_cli_ok(
            &["keepout", "unlink", &p, "--id", "ko_box_1", "--op", &op_id],
            "keepout unlink (human)",
        )?;
        let h_app1 = run_cli_ok(
            &[
                "keepout",
                "apply-to-setup",
                &p,
                "--setup",
                "0",
                "--id",
                "ko_box_1",
                "--avoid-all-fixtures",
                "true",
            ],
            "keepout apply-to-setup link (human)",
        )?;
        let j_app2: Value = run_cli_json(
            &[
                "keepout",
                "apply-to-setup",
                &p,
                "--setup",
                "0",
                "--id",
                "ko_box_1",
                "--unlink",
                "--json",
            ],
            "keepout apply-to-setup unlink (json)",
        )?;

        // List & remove (human + json)
        let h_list = run_cli_ok(&["keepout", "list", &p], "keepout list (human)")?;
        let j_list: Value =
            run_cli_json(&["keepout", "list", &p, "--json"], "keepout list (json)")?;
        let h_rm = run_cli_ok(
            &["keepout", "remove", &p, "--id", "ko_box_1"],
            "keepout remove (human)",
        )?;
        let j_rm: Value = run_cli_json(
            &["keepout", "remove", &p, "--id", "ko_face_2", "--json"],
            "keepout remove (json)",
        )?;

        let errs: &[(&str, &[&str])] = &[
            ("bad box 3 vals", &["keepout", "add", &p, "--box", "1,2,3"]),
            (
                "bad box zero dim",
                &["keepout", "add", &p, "--box", "0,0,0,0,5,5"],
            ),
            ("empty id", &["keepout", "add", &p, "--id", " "]),
            (
                "missing keepout edit",
                &["keepout", "edit", &p, "--id", "no_such_ko", "--name", "X"],
            ),
            (
                "missing keepout remove",
                &["keepout", "remove", &p, "--id", "no_such_ko"],
            ),
        ];
        let mut rejected = 0usize;
        for (lbl, argv) in errs {
            if expect_cli_err(argv, lbl)? {
                rejected += 1;
            }
        }

        let after = reload_project(&proj_path, "after r2 keepout")?;
        *project = after;

        Ok(CliR2KeepoutManagePart {
            added_box_and_geom_keepouts: is_human_text(&h_add.stdout)
                && j_add["keepout"]["id"].as_str() == Some("ko_face_2"),
            edited_and_cleared_ok: is_human_text(&h_ed.stdout)
                && j_ed["keepout"]["id"].as_str() == Some("ko_face_2"),
            linked_unlinked_applied_ok: is_human_text(&h_lnk.stdout)
                && is_human_text(&h_unl.stdout)
                && is_human_text(&h_app1.stdout)
                && j_app2["setup_id"].is_string(),
            list_and_remove_human_json_ok: is_human_text(&h_list.stdout)
                && j_list.as_array().is_some_and(|a| a.len() >= 2)
                && is_human_text(&h_rm.stdout)
                && j_rm["removed_id"].as_str() == Some("ko_face_2"),
            invalid_keepout_inputs_rejected: rejected,
        })
    }
}
