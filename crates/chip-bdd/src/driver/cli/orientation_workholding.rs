//! CLI driver implementations for orientation & workholding exercising real `chipcutter` subcommands
//! (`workholding add-rotary`, `workholding add-fixture-plate`, `workholding fixture-plate-flip`,
//! `machines inspect makera-z1`, `setup set-model-pose`, `setup set-stock`, `setup inspect`,
//! `generate`, and `simulate`).

use chip_cam::{FixtureKind, RotaryChuckKind, RotaryFixturePreset, RotaryJawOrientation};
use chip_project::FlipAxis;
use chip_sim::SimDiagnosticCounts;

use crate::{
    driver::{
        DriverOrientedStockOutcome, DriverOrientedStockRequest, DriverPerSetupModelPoseOutcome,
        DriverPerSetupModelPoseRequest, DriverRotaryFixtureOutcome, DriverRotaryFixtureRequest,
        DriverSmwAliasClampsOutcome, DriverSmwAliasClampsRequest,
        cli::{
            CliDriver,
            json_dto::{
                GenerateReportCliJson, MachineCliJson, ProjectSimReportCliJson, SetupInspectCliJson,
            },
            parse_cli_json, reload_project, run_cli, run_cli_json, run_cli_ok,
        },
        orientation_workholding_shared::{
            build_oriented_stock_project, build_rotary_fixture_project,
            build_smw_plate_flip_project, build_two_setup_model_pose_project,
            inspect_plate_opposing_clamps, inspect_rotary_fixture_geometry,
        },
    },
    registry::StepError,
};

fn rotary_preset_cli_arg(preset: RotaryFixturePreset) -> &'static str {
    match preset {
        RotaryFixturePreset::CarveraAir4thAxis => "carvera-air",
        RotaryFixturePreset::MakeraZ14thAxis => "makera-z1",
        RotaryFixturePreset::Custom => "custom",
    }
}

fn rotary_chuck_cli_arg(chuck: RotaryChuckKind) -> &'static str {
    match chuck {
        RotaryChuckKind::ThreeJaw => "3-jaw",
        RotaryChuckKind::FourJaw => "4-jaw",
    }
}

fn rotary_jaws_cli_arg(jaws: RotaryJawOrientation) -> &'static str {
    match jaws {
        RotaryJawOrientation::Forward => "forward",
        RotaryJawOrientation::Reverse => "reverse",
    }
}

impl CliDriver {
    pub(super) fn exercise_rotary_module_fixture_impl(
        &mut self,
        req: &DriverRotaryFixtureRequest,
    ) -> Result<DriverRotaryFixtureOutcome, StepError> {
        let preset_arg = rotary_preset_cli_arg(req.preset);
        let chuck_arg = rotary_chuck_cli_arg(req.chuck_kind);
        let jaws_arg = rotary_jaws_cli_arg(req.jaw_orientation);
        let tail_flag = if req.include_tailstock {
            "--tailstock"
        } else {
            "--no-tailstock"
        };

        // 1. Default preset check (without --chuck override) verifies Carvera Air & Makera Z1 default to 4-jaw.
        let (default_proj, cad_doc, stl_bytes) = build_rotary_fixture_project(req, true)?;
        let (_, default_proj_path) = self.write_project_and_optional_model(
            "bdd_cli_rotary_default",
            &default_proj,
            Some(("shaft.stl", &stl_bytes)),
        )?;
        let def_arg = default_proj_path.to_string_lossy().into_owned();
        let _ = run_cli_ok(
            &[
                "workholding",
                "add-rotary",
                &def_arg,
                "--preset",
                preset_arg,
                "--json",
            ],
            "workholding add-rotary (default)",
        )?;
        let reloaded_def = reload_project(&default_proj_path, "rotary default")?;
        let default_chuck_is_four_jaw = reloaded_def.setups[0].fixtures.iter().any(|f| {
            matches!(
                &f.kind,
                FixtureKind::RotaryModule(rot) if rot.chuck_kind == RotaryChuckKind::FourJaw
            )
        });

        // 2. Encroaching setup: add rotary fixture with requested chuck/jaws/tailstock, simulate via CLI.
        let (enc_proj, _, _) = build_rotary_fixture_project(req, true)?;
        let (_, enc_proj_path) = self.write_project_and_optional_model(
            "bdd_cli_rotary_encroach",
            &enc_proj,
            Some(("shaft.stl", &stl_bytes)),
        )?;
        let enc_arg = enc_proj_path.to_string_lossy().into_owned();
        let _ = run_cli_ok(
            &[
                "workholding",
                "add-rotary",
                &enc_arg,
                "--preset",
                preset_arg,
                "--chuck",
                chuck_arg,
                "--jaws",
                jaws_arg,
                tail_flag,
                "--json",
            ],
            "workholding add-rotary (encroach)",
        )?;
        let reloaded_enc = reload_project(&enc_proj_path, "rotary encroach")?;
        let (applied_chuck_kind, applied_jaw_orientation, has_tailstock) = reloaded_enc.setups[0]
            .fixtures
            .iter()
            .find_map(|f| match &f.kind {
                FixtureKind::RotaryModule(rot) => {
                    Some((rot.chuck_kind, rot.jaw_orientation, rot.include_tailstock))
                }
                _ => None,
            })
            .ok_or_else(|| {
                StepError::Assertion(
                    "CLI add-rotary did not persist RotaryModule fixture".to_string(),
                )
            })?;
        let (resolved_triangle_count, resolved_span_u_mm) = inspect_rotary_fixture_geometry(
            &reloaded_enc.setups[0],
            &cad_doc,
            reloaded_enc.display_units,
        )?;
        let enc_sim_out = run_cli(&[
            "simulate",
            &enc_arg,
            "--backend",
            "cpu",
            "--resolution",
            "standard",
            "--json",
        ]);
        let enc_report: ProjectSimReportCliJson =
            parse_cli_json(&enc_sim_out, "simulate (encroaching rotary)")?;
        let encroaching_fixture_collisions = enc_report
            .setups
            .iter()
            .map(|s| SimDiagnosticCounts::from_diagnostics(&s.diagnostics))
            .sum::<SimDiagnosticCounts>()
            .fixture_collision;

        // 3. Safe-clearance setup: same rotary fixture, safe facing pass over middle of bar.
        let (safe_proj, _, _) = build_rotary_fixture_project(req, false)?;
        let (_, safe_proj_path) = self.write_project_and_optional_model(
            "bdd_cli_rotary_safe",
            &safe_proj,
            Some(("shaft.stl", &stl_bytes)),
        )?;
        let safe_arg = safe_proj_path.to_string_lossy().into_owned();
        let _ = run_cli_ok(
            &[
                "workholding",
                "add-rotary",
                &safe_arg,
                "--preset",
                preset_arg,
                "--chuck",
                chuck_arg,
                "--jaws",
                jaws_arg,
                tail_flag,
                "--json",
            ],
            "workholding add-rotary (safe)",
        )?;
        let safe_report: ProjectSimReportCliJson = run_cli_json(
            &[
                "simulate",
                &safe_arg,
                "--backend",
                "cpu",
                "--resolution",
                "coarse",
                "--json",
            ],
            "simulate (safe rotary)",
        )?;
        let safe_fixture_collisions = safe_report
            .setups
            .iter()
            .map(|s| SimDiagnosticCounts::from_diagnostics(&s.diagnostics))
            .sum::<SimDiagnosticCounts>()
            .fixture_collision;

        Ok(DriverRotaryFixtureOutcome {
            default_chuck_is_four_jaw,
            applied_chuck_kind,
            applied_jaw_orientation,
            has_tailstock,
            resolved_triangle_count,
            resolved_span_u_mm,
            encroaching_fixture_collisions,
            safe_fixture_collisions,
        })
    }

    pub(super) fn exercise_smw_plate_alias_and_opposing_clamps_impl(
        &mut self,
        req: &DriverSmwAliasClampsRequest,
    ) -> Result<DriverSmwAliasClampsOutcome, StepError> {
        let cfg_dir = self.alloc_workspace("bdd_cli_makera_cfg")?;
        let cfg_arg = cfg_dir.to_string_lossy().into_owned();

        // 1. Resolve "makera-z1" alias via real `chipcutter machines inspect makera-z1 --json`.
        let machine_json: MachineCliJson = run_cli_json(
            &[
                "machines",
                "inspect",
                "makera-z1",
                "--config-dir",
                &cfg_arg,
                "--json",
            ],
            "machines inspect makera-z1",
        )?;

        // 2. Verify `workholding add-fixture-plate --preset smw-20mm` defaults to StaggeredCombined.
        let (plate_proj, _, step_text, _) =
            build_smw_plate_flip_project(req.part_size_xyz_mm, req.flip_axis)?;
        let (_, plate_proj_path) = self.write_project_and_optional_model(
            "bdd_cli_smw_default",
            &plate_proj,
            Some(("part.step", step_text.as_bytes())),
        )?;
        let plate_arg = plate_proj_path.to_string_lossy().into_owned();
        let _ = run_cli_ok(
            &[
                "workholding",
                "add-plate",
                &plate_arg,
                "--preset",
                "smw-20mm",
                "--json",
            ],
            "workholding add-plate smw-20mm",
        )?;
        let reloaded_plate = reload_project(&plate_proj_path, "smw plate")?;
        let smw_default_pattern = reloaded_plate.setups[0]
            .fixtures
            .iter()
            .find_map(|f| match &f.kind {
                FixtureKind::FixturePlate { hole_pattern, .. } => Some(*hole_pattern),
                _ => None,
            })
            .ok_or_else(|| {
                StepError::Assertion(
                    "CLI add-fixture-plate did not persist FixturePlate".to_string(),
                )
            })?;

        // 3. Run `workholding fixture-plate-flip --preset smw-20mm --clamps 2` & simulate all setups.
        let (flip_proj, _, _, _) =
            build_smw_plate_flip_project(req.part_size_xyz_mm, req.flip_axis)?;
        let (_, flip_proj_path) = self.write_project_and_optional_model(
            "bdd_cli_smw_flip",
            &flip_proj,
            Some(("part.step", step_text.as_bytes())),
        )?;
        let flip_arg = flip_proj_path.to_string_lossy().into_owned();
        let flip_axis_arg = match req.flip_axis {
            FlipAxis::XAxis => "x",
            FlipAxis::YAxis => "y",
        };
        let _ = run_cli_ok(
            &[
                "workholding",
                "plate-flip-wizard",
                &flip_arg,
                "--preset",
                "smw-20mm",
                "--flip-axis",
                flip_axis_arg,
                "--pin-count",
                "2",
                "--clamp-count",
                "2",
                "--json",
            ],
            "workholding plate-flip-wizard",
        )?;
        let reloaded_flip = reload_project(&flip_proj_path, "smw flip")?;
        let setup1_idx = reloaded_flip
            .setups
            .iter()
            .position(|s| {
                s.fixtures
                    .iter()
                    .any(|f| matches!(f.kind, FixtureKind::FixturePlate { .. }))
            })
            .ok_or_else(|| {
                StepError::Assertion("no setup with FixturePlate after CLI wizard".to_string())
            })?;
        let (clamp_count, clamp_inward_dot) =
            inspect_plate_opposing_clamps(&reloaded_flip.setups[setup1_idx])?;

        let sim_report: ProjectSimReportCliJson = run_cli_json(
            &[
                "simulate",
                &flip_arg,
                "--backend",
                "cpu",
                "--resolution",
                "coarse",
                "--json",
            ],
            "simulate (SMW flip)",
        )?;
        let sim_counts: SimDiagnosticCounts = sim_report
            .setups
            .iter()
            .map(|s| SimDiagnosticCounts::from_diagnostics(&s.diagnostics))
            .sum();
        let sim_fixture_collisions = sim_counts.fixture_collision;
        let sim_rapid_crashes = sim_counts.rapid_into_stock;

        Ok(DriverSmwAliasClampsOutcome {
            smw_default_pattern,
            alias_resolved_id: machine_json.machine.id,
            alias_resolved_name: machine_json.machine.name,
            clamp_count,
            clamp_inward_dot,
            sim_fixture_collisions,
            sim_rapid_crashes,
        })
    }

    pub(super) fn exercise_per_setup_model_pose_carryover_and_undo_impl(
        &mut self,
        req: &DriverPerSetupModelPoseRequest,
    ) -> Result<DriverPerSetupModelPoseOutcome, StepError> {
        let (project, _, step_text) = build_two_setup_model_pose_project(req)?;
        let (_, proj_path) = self.write_project_and_optional_model(
            "bdd_cli_setup_model_pose",
            &project,
            Some(("part.step", step_text.as_bytes())),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();

        // 1. Orient Setup 1 via arbitrary axis + angle + XYZ placement.
        let s1_axis = format!(
            "{},{},{}",
            req.setup1_axis[0], req.setup1_axis[1], req.setup1_axis[2]
        );
        let s1_angle = format!("{}", req.setup1_angle_deg);
        let s1_mx = format!("{}", req.setup1_translate_mm[0]);
        let s1_my = format!("{}", req.setup1_translate_mm[1]);
        let s1_mz = format!("{}", req.setup1_translate_mm[2]);
        let _ = run_cli_ok(
            &[
                "setup",
                "set-model-pose",
                &proj_arg,
                "--setup",
                "setup_1",
                "--rot-axis",
                &s1_axis,
                "--rot-angle",
                &s1_angle,
                "--move-x",
                &s1_mx,
                "--move-y",
                &s1_my,
                "--move-z",
                &s1_mz,
                "--json",
            ],
            "setup set-model-pose (setup_1)",
        )?;
        let after_s1 = reload_project(&proj_path, "after setup 1 pose")?;
        let setup1_pose_before_s2 = after_s1.setups[0].model_transform;

        // 2. Orient Setup 2 independently via direct Euler Rx/Ry/Rz + XYZ placement.
        let s2_rx = format!("{}", req.setup2_euler_deg[0]);
        let s2_ry = format!("{}", req.setup2_euler_deg[1]);
        let s2_rz = format!("{}", req.setup2_euler_deg[2]);
        let s2_mx = format!("{}", req.setup2_translate_mm[0]);
        let s2_my = format!("{}", req.setup2_translate_mm[1]);
        let s2_mz = format!("{}", req.setup2_translate_mm[2]);
        let _ = run_cli_ok(
            &[
                "setup",
                "set-model-pose",
                &proj_arg,
                "--setup",
                "setup_2",
                "--rot-x",
                &s2_rx,
                "--rot-y",
                &s2_ry,
                "--rot-z",
                &s2_rz,
                "--move-x",
                &s2_mx,
                "--move-y",
                &s2_my,
                "--move-z",
                &s2_mz,
                "--json",
            ],
            "setup set-model-pose (setup_2)",
        )?;
        let after_s2 = reload_project(&proj_path, "after setup 2 pose")?;
        let setup1_pose_applied = after_s2.setups[0].model_transform;
        let setup2_pose_applied = after_s2.setups[1].model_transform;
        let setup1_pose_unchanged_after_setup2_edit = setup1_pose_applied == setup1_pose_before_s2;

        // 3. Inspect both Setups via CLI JSON.
        let insp1: SetupInspectCliJson = run_cli_json(
            &[
                "setup", "inspect", &proj_arg, "--setup", "setup_1", "--json",
            ],
            "setup inspect (setup_1)",
        )?;
        let insp2: SetupInspectCliJson = run_cli_json(
            &[
                "setup", "inspect", &proj_arg, "--setup", "setup_2", "--json",
            ],
            "setup inspect (setup_2)",
        )?;
        let size_of = |a: &crate::driver::cli::json_dto::AabbCliJson| {
            [
                a.max[0] - a.min[0],
                a.max[1] - a.min[1],
                a.max[2] - a.min[2],
            ]
        };

        // 4. Run full two-setup carryover simulation via CLI.
        let sim_report: ProjectSimReportCliJson = run_cli_json(
            &[
                "simulate",
                &proj_arg,
                "--engine",
                "tri-dexel",
                "--backend",
                "cpu",
                "--resolution",
                "standard",
                "--json",
            ],
            "simulate (two-setup posed carryover)",
        )?;
        if sim_report.setups.len() < 2 {
            return Err(StepError::Assertion(
                "expected 2 setups in CLI simulation report".to_string(),
            ));
        }
        let sim1 = &sim_report.setups[0];
        let sim2 = &sim_report.setups[1];
        let total_critical_errors = sim1.critical_error_count + sim2.critical_error_count;
        let setup2_starting_volume_mm3 = sim2
            .starting_stock_volume_mm3
            .unwrap_or(sim2.initial_stock_volume_mm3);

        // 5. Reset Setup 2 pose via CLI `--reset` (CLI equivalent of reverting prior pose edit).
        let _ = run_cli_ok(
            &[
                "setup",
                "set-model-pose",
                &proj_arg,
                "--setup",
                "setup_2",
                "--reset",
                "--json",
            ],
            "setup set-model-pose --reset (setup_2)",
        )?;
        let after_reset = reload_project(&proj_path, "after setup 2 pose reset")?;
        let pose_restored_after_undo = after_reset.setups[1].model_transform.is_identity()
            && after_reset.setups[0].model_transform == setup1_pose_applied;

        Ok(DriverPerSetupModelPoseOutcome {
            setup1_model_aabb_size: size_of(&insp1.model_aabb_wcs),
            setup2_model_aabb_size: size_of(&insp2.model_aabb_wcs),
            setup1_pose_unchanged_after_setup2_edit,
            setup1_pose_applied,
            setup2_pose_applied,
            carryover_from_setup1: sim2.carried_over_from_setup.clone(),
            setup1_removed_volume_mm3: sim1.removed_volume_mm3,
            setup2_starting_volume_mm3,
            setup2_initial_volume_mm3: sim2.initial_stock_volume_mm3,
            total_critical_errors,
            pose_restored_after_undo,
        })
    }

    pub(super) fn exercise_oriented_stock_volumetric_sim_and_roundtrip_impl(
        &mut self,
        req: &DriverOrientedStockRequest,
    ) -> Result<DriverOrientedStockOutcome, StepError> {
        let (project, _, step_text, _) = build_oriented_stock_project(req)?;
        let (_, proj_path) = self.write_project_and_optional_model(
            "bdd_cli_oriented_stock",
            &project,
            Some(("part.step", step_text.as_bytes())),
        )?;
        let proj_arg = proj_path.to_string_lossy().into_owned();

        let rx = format!("{}", req.tilt_rx_deg);
        let ry = format!("{}", req.tilt_ry_deg);
        let rz = format!("{}", req.yaw_rz_deg);
        let mx = format!("{}", req.translate_mm[0]);
        let my = format!("{}", req.translate_mm[1]);
        let mz = format!("{}", req.translate_mm[2]);
        let _ = run_cli_ok(
            &[
                "setup",
                "set-stock",
                &proj_arg,
                "--rot-x",
                &rx,
                "--rot-y",
                &ry,
                "--rot-z",
                &rz,
                "--move-x",
                &mx,
                "--move-y",
                &my,
                "--move-z",
                &mz,
                "--json",
            ],
            "setup set-stock (tilted)",
        )?;

        let reloaded = reload_project(&proj_path, "oriented stock")?;
        let requires_volumetric_sim = reloaded.setups[0].requires_volumetric_sim(&reloaded.tools);
        let reloaded_stock_transform = reloaded.setups[0].stock_transform;

        let gen_report: GenerateReportCliJson = run_cli_json(
            &["generate", &proj_arg, "--json"],
            "generate (oriented stock)",
        )?;
        let facing_and_roughing_generated = gen_report.passed && gen_report.errors.is_empty();

        // Omit `--engine tri-dexel` so CLI proves automatic volumetric promotion on tilted stock.
        let sim_report: ProjectSimReportCliJson = run_cli_json(
            &[
                "simulate",
                &proj_arg,
                "--backend",
                "cpu",
                "--resolution",
                "standard",
                "--json",
            ],
            "simulate (oriented stock)",
        )?;
        let sim0 = sim_report.setups.first().ok_or_else(|| {
            StepError::Assertion("expected setup 0 in oriented stock CLI sim report".to_string())
        })?;

        Ok(DriverOrientedStockOutcome {
            requires_volumetric_sim,
            sim_stock_kind: sim0.stock_kind.clone(),
            facing_and_roughing_generated,
            removed_volume_mm3: sim0.removed_volume_mm3,
            critical_error_count: sim0.critical_error_count,
            reloaded_stock_transform,
        })
    }
}
