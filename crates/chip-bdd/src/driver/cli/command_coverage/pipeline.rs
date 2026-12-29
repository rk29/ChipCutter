//! Focused CLI driver helpers for CAM pipeline verification commands:
//! `generate`, `inspect`, `advisor`, `reach`, `verify-gcode`, `validate`,
//! `simulate`, `build`, `reload-step`, and `bundle`
//! (`cli_project_pipeline_and_profiles.feature`).

use std::collections::BTreeMap;

use chip_cad::encode_binary_stl;
use chip_math::DVec3;
use chip_project::ProjectDocument;
use serde_json::Value;

use crate::{
    driver::{
        TempWorkspacePool,
        cli::{
            CliDriver,
            command_coverage::{is_human_text, run_reject_batch},
            reload_project, run_cli, run_cli_json, run_cli_ok,
        },
        cli_command_coverage_types::{
            CliR2AdvisorFixOutcome, CliR2BundleRoundTripOutcome, CliR2CarryoverBuildOutcome,
            CliR2FilteredGenerateOutcome, CliR2InspectFormatsOutcome, CliR2ReachOutcome,
            CliR2RejectBatchOutcome, CliR2ReloadStepOutcome, CliR2SimulateMetrologyOutcome,
            CliR2ValidatePassOutcome, CliR2VerifyGcodeCrashOutcome,
            CliR2VerifyGcodePositiveOutcome,
        },
    },
    registry::StepError,
};

fn tiny_mesh_stl() -> Vec<u8> {
    let p = |x, y, z| DVec3::new(x, y, z);
    let tris = vec![
        [p(0.0, 0.0, 0.0), p(20.0, 15.0, 0.0), p(20.0, 0.0, 0.0)],
        [p(0.0, 0.0, 0.0), p(0.0, 15.0, 0.0), p(20.0, 15.0, 0.0)],
        [p(0.0, 0.0, 8.0), p(20.0, 0.0, 8.0), p(20.0, 15.0, 8.0)],
        [p(0.0, 0.0, 8.0), p(20.0, 15.0, 8.0), p(0.0, 15.0, 8.0)],
        [p(0.0, 0.0, 0.0), p(20.0, 0.0, 0.0), p(20.0, 0.0, 8.0)],
        [p(0.0, 0.0, 0.0), p(20.0, 0.0, 8.0), p(0.0, 0.0, 8.0)],
        [p(0.0, 15.0, 0.0), p(20.0, 15.0, 8.0), p(20.0, 15.0, 0.0)],
        [p(0.0, 15.0, 0.0), p(0.0, 15.0, 8.0), p(20.0, 15.0, 8.0)],
        [p(0.0, 0.0, 0.0), p(0.0, 0.0, 8.0), p(0.0, 15.0, 8.0)],
        [p(0.0, 0.0, 0.0), p(0.0, 15.0, 8.0), p(0.0, 15.0, 0.0)],
        [p(20.0, 0.0, 0.0), p(20.0, 15.0, 8.0), p(20.0, 0.0, 8.0)],
        [p(20.0, 0.0, 0.0), p(20.0, 15.0, 0.0), p(20.0, 15.0, 8.0)],
    ];
    encode_binary_stl("r2_inspect_mesh", &tris)
}

impl CliDriver {
    pub(super) fn r2_pipeline_filtered_generate_cl(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2FilteredGenerateOutcome, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_gen_cl",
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
        let cl_path = dir.join("cl_out").join("toolpaths.cl.json");
        let cl_s = cl_path.to_string_lossy().into_owned();

        let j_gen: Value = run_cli_json(
            &[
                "generate",
                &p,
                "--setup",
                "0",
                "--op",
                &op_id,
                "--emit-cl",
                &cl_s,
                "--json",
            ],
            "generate filtered + emit-cl (json)",
        )?;
        let cl_text = std::fs::read_to_string(&cl_path)
            .map_err(|e| StepError::Assertion(format!("read emitted CL bundle: {e}")))?;
        let cl_val: Value = serde_json::from_str(&cl_text)
            .map_err(|e| StepError::Assertion(format!("parse emitted CL JSON: {e}")))?;

        Ok(CliR2FilteredGenerateOutcome {
            passed: j_gen["passed"].as_bool() == Some(true),
            cl_schema_version: cl_val["schema_version"].as_u64().unwrap_or(0),
            cl_operation_count: cl_val["operations"].as_object().map_or(0, |m| m.len()),
        })
    }

    pub(super) fn r2_pipeline_inspect_format(
        &mut self,
        format: crate::steps::params::CliInspectFormatKind,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2InspectFormatsOutcome, StepError> {
        use crate::steps::params::CliInspectFormatKind;
        let (dir, _proj_path) = self.write_project_and_models(
            "bdd_r2_inspect",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        match format {
            CliInspectFormatKind::Step => {
                let step_rel = project
                    .primary_part_model()
                    .map(|m| m.path.clone())
                    .unwrap_or_else(|| "part.step".to_string());
                let step_s = dir.join(&step_rel).to_string_lossy().into_owned();
                let h_in = run_cli_ok(&["inspect", &step_s, "--units", "in"], "inspect step in")?;
                let j_step: Value =
                    run_cli_json(&["inspect", &step_s, "--json"], "inspect step json")?;
                let kind = j_step["kind"].as_str().unwrap_or_default().to_string();
                Ok(CliR2InspectFormatsOutcome {
                    inspected_kind: kind.clone(),
                    step_kind: kind,
                    imperial_human_non_empty: is_human_text(&h_in.stdout),
                    ..Default::default()
                })
            }
            CliInspectFormatKind::Mesh => {
                let mesh_path = TempWorkspacePool::write_file(&dir, "insp.stl", &tiny_mesh_stl())?;
                let mesh_s = mesh_path.to_string_lossy().into_owned();
                let j_mesh: Value =
                    run_cli_json(&["inspect", &mesh_s, "--json"], "inspect stl json")?;
                let kind = j_mesh["kind"].as_str().unwrap_or_default().to_string();
                Ok(CliR2InspectFormatsOutcome {
                    inspected_kind: kind.clone(),
                    mesh_kind: kind,
                    imperial_human_non_empty: true,
                    ..Default::default()
                })
            }
            CliInspectFormatKind::Vector2d => {
                let svg_bytes = b"<svg xmlns='http://www.w3.org/2000/svg' width='50mm' height='30mm' viewBox='0 0 50 30'><rect x='2' y='2' width='40' height='20'/></svg>";
                let svg_path = TempWorkspacePool::write_file(&dir, "insp.svg", svg_bytes)?;
                let svg_s = svg_path.to_string_lossy().into_owned();
                let j_svg: Value =
                    run_cli_json(&["inspect", &svg_s, "--json"], "inspect svg json")?;
                let kind = j_svg["kind"].as_str().unwrap_or_default().to_string();
                Ok(CliR2InspectFormatsOutcome {
                    inspected_kind: kind.clone(),
                    vector_kind: kind,
                    imperial_human_non_empty: true,
                    ..Default::default()
                })
            }
        }
    }

    pub(super) fn r2_pipeline_advisor_strict_check(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2AdvisorFixOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_adv_chk",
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
        let adv_strict = run_cli(&[
            "advisor",
            "check",
            &p,
            "--machine",
            "carvera-air",
            "--setup",
            "0",
            "--op",
            &op_id,
            "--strict",
        ]);
        Ok(CliR2AdvisorFixOutcome {
            strict_check_failed: !adv_strict.success(),
            strict_human_non_empty: is_human_text(&adv_strict.stdout),
            applied_fix_count: 0,
        })
    }

    pub(super) fn r2_pipeline_advisor_auto_fix(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2AdvisorFixOutcome, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_adv_fix",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let fix_out = dir.join("fixed.chip.toml").to_string_lossy().into_owned();
        let j_fix: Value = run_cli_json(
            &[
                "advisor",
                "fix",
                &p,
                "--machine",
                "carvera-air",
                "--all",
                "-o",
                &fix_out,
                "--json",
            ],
            "advisor fix (json)",
        )?;
        Ok(CliR2AdvisorFixOutcome {
            strict_check_failed: false,
            strict_human_non_empty: false,
            applied_fix_count: j_fix["applied_count"].as_u64().unwrap_or(0) as usize,
        })
    }

    pub(super) fn r2_pipeline_reach_analysis(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2ReachOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_reach",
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

        let _big_t = run_cli_ok(
            &[
                "tools",
                "add",
                "--project",
                &p,
                "--type",
                "flat",
                "--id",
                "t_huge_short",
                "--diameter",
                "25",
                "--flute-length",
                "4",
                "--overall-length",
                "30",
                "--stickout",
                "6",
            ],
            "add oversized short tool for reach",
        )?;
        let h_reach = run_cli_ok(
            &["reach", &p, "--setup", "0", "--tool", "t_huge_short"],
            "reach --tool (human)",
        )?;
        let j_reach: Value = run_cli_json(
            &["reach", &p, "--setup", "0", "--op", &op_id, "--json"],
            "reach --op (json)",
        )?;

        Ok(CliR2ReachOutcome {
            setup_id: j_reach["setup_id"].as_str().unwrap_or_default().to_string(),
            tool_diameter_mm: j_reach["tool_diameter_mm"].as_f64().unwrap_or(0.0),
            oversized_tool_human_non_empty: is_human_text(&h_reach.stdout),
        })
    }

    pub(super) fn r2_pipeline_verify_gcode_options(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2VerifyGcodePositiveOutcome, StepError> {
        let (dir, _proj_path) = self.write_project_and_models(
            "bdd_r2_vg_pos",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let valid_nc = "G21 G90 G17\nT1 M6\nS12000 M3\nG0 X0 Y0 Z15\nG0 X-15 Y0 Z5\nG1 Z-1 F300\nG1 X15 Y0 F900\nG0 Z15\nM5\nM30\n";
        let rotary_nc = "G21 G90 G17\nT1 M6\nS12000 M3\nG0 X0 Y0 Z25 A0\nG1 Z18 F300\nG1 X10 A90 F600\nG0 Z25\nM5\nM30\n";
        let ncv_s = TempWorkspacePool::write_file(&dir, "vg_valid.nc", valid_nc.as_bytes())?
            .to_string_lossy()
            .into_owned();
        let ncr_s = TempWorkspacePool::write_file(&dir, "vg_rot.nc", rotary_nc.as_bytes())?
            .to_string_lossy()
            .into_owned();
        let stl_export = dir.join("vg_out.stl");
        let stl_s = stl_export.to_string_lossy().into_owned();

        let h_box = run_cli_ok(
            &[
                "verify-gcode",
                &ncv_s,
                "--stock-box",
                "60,60,15,0",
                "--tool",
                "T1=ball:6:flute=15:stickout=25:shank=6:cr=0.5",
                "--export-stock-stl",
                &stl_s,
                "--backend",
                "cpu",
            ],
            "verify-gcode stock-box + tool + stl",
        )?;
        let j_bounds: Value = run_cli_json(
            &[
                "verify-gcode",
                &ncv_s,
                "--stock-bounds",
                "-30,-30,-15,30,30,0",
                "--tool",
                "T1=flat:6",
                "--backend",
                "cpu",
                "--json",
            ],
            "verify-gcode stock-bounds (json)",
        )?;
        let h_cyl = run_cli_ok(
            &[
                "verify-gcode",
                &ncr_s,
                "--stock-cyl",
                "40,80,x",
                "--tool",
                "T1=flat:6",
                "--backend",
                "cpu",
            ],
            "verify-gcode stock-cyl",
        )?;

        Ok(CliR2VerifyGcodePositiveOutcome {
            bounds_passed: j_bounds["passed"].as_bool() == Some(true),
            cyl_passed: h_cyl.success(),
            stl_exported: h_box.stdout.contains("Exported final stock STL") && stl_export.exists(),
        })
    }

    pub(super) fn r2_pipeline_verify_gcode_strict_crash(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2VerifyGcodeCrashOutcome, StepError> {
        let (dir, _proj_path) = self.write_project_and_models(
            "bdd_r2_vg_crash",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let crash_nc =
            "G21 G90 G17\nT1 M6\nS12000 M3\nG0 X0 Y0 Z10\nG0 X0 Y0 Z-4\nG0 Z10\nM5\nM30\n";
        let ncc_s = TempWorkspacePool::write_file(&dir, "vg_crash.nc", crash_nc.as_bytes())?
            .to_string_lossy()
            .into_owned();
        let out = run_cli(&[
            "verify-gcode",
            &ncc_s,
            "--stock-box",
            "40,40,10,0",
            "--tool",
            "T1=flat:6",
            "--strict",
            "--backend",
            "cpu",
        ]);
        Ok(CliR2VerifyGcodeCrashOutcome {
            exited_nonzero: !out.success(),
            human_output_non_empty: is_human_text(&out.stdout),
        })
    }

    pub(super) fn r2_pipeline_validate_physics_pass(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2ValidatePassOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_val_pass",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();

        let h_val = run_cli_ok(
            &[
                "validate",
                &p,
                "--generate",
                "--physics",
                "--machine",
                "generic",
            ],
            "validate --generate --physics",
        )?;
        let j_val: Value = run_cli_json(
            &["validate", &p, "--physics", "--json"],
            "validate --physics --json",
        )?;

        Ok(CliR2ValidatePassOutcome {
            human_passed_banner: h_val.stdout.contains("Validation PASSED"),
            human_physics_section: h_val.stdout.contains("Machinability & Cutting Physics"),
            json_passed: j_val["passed"].as_bool() == Some(true),
            json_physics_present: j_val["physics"].is_object(),
        })
    }

    pub(super) fn r2_pipeline_validate_reject_missing_tool(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2RejectBatchOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_val_miss",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        run_reject_batch(&[("dangling tool validate", &["validate", &p])])
    }

    pub(super) fn r2_pipeline_validate_reject_strict_physics(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2RejectBatchOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_val_phys",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        run_reject_batch(&[(
            "strict-physics aggressive",
            &[
                "validate",
                &p,
                "--physics",
                "--strict-physics",
                "--machine",
                "carvera-air",
            ],
        )])
    }

    pub(super) fn r2_pipeline_simulate_tridexel(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2SimulateMetrologyOutcome, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_sim_td",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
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
                "--surface-finish",
                "--smooth-preview",
                "--probe-ray",
                "0,0,20,0,0,-1",
                "--export-stock-stl",
                &stl_s,
                "--report",
                &rep_s,
            ],
            "simulate tri-dexel metrology",
        )?;
        let rep_text = std::fs::read_to_string(&rep_out)
            .map_err(|e| StepError::Execution(format!("read sim report: {e}")))?;
        let rep_json: Value = serde_json::from_str(&rep_text)
            .map_err(|e| StepError::Execution(format!("parse sim report: {e}")))?;
        let td_hits = rep_json["setups"][0]["ray_probes"]
            .as_array()
            .map_or(0, |a| {
                a.iter()
                    .filter(|r| r["hit"].as_bool() == Some(true))
                    .count()
            });

        Ok(CliR2SimulateMetrologyOutcome {
            tridexel_ray_hits: td_hits,
            heightmap_ray_hits: 0,
            smooth_preview_present: h_td.stdout.contains("Smooth Preview:"),
            surface_finish_present: h_td.stdout.contains("Surface Speed & Finish"),
            stock_stl_exists: stl_out.exists(),
        })
    }

    pub(super) fn r2_pipeline_simulate_heightmap(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2SimulateMetrologyOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_sim_hm",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();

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
                "--smooth-preview",
                "--probe-ray",
                "0,0,20,0,0,-1",
                "--json",
            ],
            "simulate heightmap metrology (json)",
        )?;
        let hm_hits = j_hm["setups"][0]["ray_probes"].as_array().map_or(0, |a| {
            a.iter()
                .filter(|r| r["hit"].as_bool() == Some(true))
                .count()
        });

        Ok(CliR2SimulateMetrologyOutcome {
            tridexel_ray_hits: 0,
            heightmap_ray_hits: hm_hits,
            smooth_preview_present: j_hm["setups"][0]["smooth_preview"].is_object(),
            surface_finish_present: false,
            stock_stl_exists: false,
        })
    }

    pub(super) fn r2_pipeline_build_carryover(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2CarryoverBuildOutcome, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_build_carry",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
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
            "setup duplicate for carryover build",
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
            "setup set-stock carryover-from",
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
        let out_carry = dir.join("build_carryover");
        let oc_s = out_carry.to_string_lossy().into_owned();
        let h_build = run_cli_ok(
            &["build", &p, "--output-dir", &oc_s, "--allow-warnings"],
            "build multi-setup carryover",
        )?;
        let summary_text = std::fs::read_to_string(out_carry.join("build_summary.json"))
            .map_err(|e| StepError::Execution(format!("read build summary: {e}")))?;
        let summary: Value = serde_json::from_str(&summary_text)
            .map_err(|e| StepError::Execution(format!("parse build summary: {e}")))?;
        *project = reload_project(&proj_path, "after r2 carryover build")?;

        Ok(CliR2CarryoverBuildOutcome {
            build_succeeded_banner: h_build.stdout.contains("Build SUCCEEDED"),
            summary_file_count: summary["files"].as_array().map_or(0, Vec::len),
        })
    }

    pub(super) fn r2_pipeline_reload_step(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2ReloadStepOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "bdd_r2_reload_step",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();

        let h_rel = run_cli_ok(&["reload-step", &p], "reload-step in-place (human)")?;
        let j_rel: Value = run_cli_json(
            &["reload-step", &p, "--json"],
            "reload-step in-place (json)",
        )?;
        *project = reload_project(&proj_path, "after r2 reload-step")?;

        Ok(CliR2ReloadStepOutcome {
            human_banner_present: is_human_text(&h_rel.stdout)
                && h_rel.stdout.contains("Associative STEP Reload"),
            json_passed: j_rel["passed"].as_bool() == Some(true),
        })
    }

    pub(super) fn r2_pipeline_bundle_seed_packed(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<(), StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_bun_seed",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let chipz_s = dir.join("r2_bundle.chipz").to_string_lossy().into_owned();
        let _ = run_cli_ok(
            &["bundle", "pack", &p, "--output", &chipz_s],
            "seed bundle pack",
        )?;
        self.r2_seed_dir = Some(dir);
        Ok(())
    }

    pub(super) fn r2_pipeline_bundle_pack(
        &mut self,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2BundleRoundTripOutcome, StepError> {
        let (dir, proj_path) = self.write_project_and_models(
            "bdd_r2_bun_pack",
            project,
            model_bytes,
            Some(extra_model_files),
        )?;
        let p = proj_path.to_string_lossy().into_owned();
        let chipz_path = dir.join("r2_bundle.chipz");
        let chipz_s = chipz_path.to_string_lossy().into_owned();
        let h_pack = run_cli_ok(&["bundle", "pack", &p, "--output", &chipz_s], "bundle pack")?;
        Ok(CliR2BundleRoundTripOutcome {
            pack_banner_present: h_pack.stdout.contains("Packed portable bundle")
                && chipz_path.is_file(),
            expected_setup_count: project.setups.len(),
            ..Default::default()
        })
    }

    pub(super) fn r2_pipeline_bundle_unpack(
        &mut self,
        project: &ProjectDocument,
    ) -> Result<CliR2BundleRoundTripOutcome, StepError> {
        let dir = self
            .r2_seed_dir
            .clone()
            .ok_or_else(|| StepError::MissingState("seeded bundle dir".to_string()))?;
        let chipz_s = dir.join("r2_bundle.chipz").to_string_lossy().into_owned();
        let unpack_dir = dir.join("r2_unpacked");
        let unpack_s = unpack_dir.to_string_lossy().into_owned();
        let h_unpack = run_cli_ok(
            &["bundle", "unpack", &chipz_s, "--output-dir", &unpack_s],
            "bundle unpack",
        )?;
        let unpacked = reload_project(
            &unpack_dir.join("project.chip.toml"),
            "reload unpacked project",
        )?;
        Ok(CliR2BundleRoundTripOutcome {
            unpack_banner_present: h_unpack.stdout.contains("Unpacked"),
            unpacked_setup_count: unpacked.setups.len(),
            expected_setup_count: project.setups.len(),
            ..Default::default()
        })
    }
}
