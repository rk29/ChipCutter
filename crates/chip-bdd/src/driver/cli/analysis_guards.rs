//! Measurement, tool-reach, Machinability Advisor, feeds/speeds calculator, material preset
//! workflow, and built-in post/machine read-only guard CLI actions.

use chip_cad::{CadDocument, FaceId, MeasurementResult};
use chip_cam::{
    Operation, OperationKind, OperationStatus, ReachAnalysisResult, ReachHighlightFace,
};
use chip_cli::CliRunOutput;
use chip_machines::{CARVERA_MACHINE_ID, MachineDefinition, builtin_carvera_machine};
use chip_post::{PostError, PostProfile};
use chip_project::{ProjectDocument, ProjectMachinabilityReport};
use chip_tools::{
    ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, ChipThinningHint, CuttingPreset,
    ProjectMaterialSelection, Tool,
};

use crate::{
    driver::{
        DriverAdvisorFixOutcome, DriverFeedsCalcRequest, DriverFeedsCalcResult,
        DriverMachineGuardOutcome, DriverMaterialWorkflowOutcome, DriverPostGuardOutcome,
        TempWorkspacePool,
        cli::{
            CliDriver,
            json_dto::{
                AdvisorFixReportCliJson, MachineCliJson, MatchPresetCliJson, MeasureReportCliJson,
                PostProfileCliJson, ProjectSetPropsCliJson, ReachReportCliJson, ToolsCalcCliJson,
                ValidateReportCliJson, measure_payload_to_result, parse_reach_issue_kind,
                parse_reach_severity,
            },
            machine_cli_arg, parse_cli_json, reload_project, require_model_bytes,
            require_project_model_bytes, run_cli, run_cli_json, run_cli_ok, setup_id_at,
        },
    },
    registry::StepError,
};

impl CliDriver {
    fn run_measure_cli(
        &mut self,
        prefix: &str,
        action: &str,
        model_bytes: Option<(&str, &[u8])>,
        flag: &str,
        value: &str,
    ) -> Result<MeasurementResult, StepError> {
        let (name, bytes) = require_model_bytes(model_bytes, action)?;
        let dir = self.alloc_workspace(prefix)?;
        let model_path = TempWorkspacePool::write_file(&dir, name, bytes)?;
        let model_arg = model_path.to_string_lossy();
        let parsed: MeasureReportCliJson = run_cli_json(
            &["measure", &model_arg, flag, value, "--json"],
            &format!("measure {flag} --json"),
        )?;
        Ok(measure_payload_to_result(parsed.measurement))
    }

    pub(super) fn measure_single_bore_impl(
        &mut self,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_id: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        self.run_measure_cli(
            "bdd_cli_measure_bore",
            "measure_single_bore",
            model_bytes,
            "--bore",
            &face_id.0.to_string(),
        )
    }

    pub(super) fn measure_bore_pair_impl(
        &mut self,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_a: FaceId,
        face_b: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        self.run_measure_cli(
            "bdd_cli_measure_bores",
            "measure_bore_pair",
            model_bytes,
            "--bores",
            &format!("{},{}", face_a.0, face_b.0),
        )
    }

    pub(super) fn measure_face_pair_impl(
        &mut self,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_a: FaceId,
        face_b: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        self.run_measure_cli(
            "bdd_cli_measure_faces",
            "measure_face_pair",
            model_bytes,
            "--faces",
            &format!("{},{}", face_a.0, face_b.0),
        )
    }

    pub(super) fn analyze_tool_reach_impl(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        tool: &Tool,
    ) -> Result<ReachAnalysisResult, StepError> {
        require_project_model_bytes(project, model_bytes, "analyze_tool_reach")?;
        let mut proj_copy = project.clone();
        proj_copy.ensure_tool_embedded(tool);
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_reach", &proj_copy, model_bytes)?;
        let setup_id = setup_id_at(&proj_copy, setup_idx)?;
        let proj_arg = proj_path.to_string_lossy();

        let parsed: ReachReportCliJson = run_cli_json(
            &[
                "reach", &proj_arg, "--setup", &setup_id, "--tool", &tool.id.0, "--json",
            ],
            "reach --json",
        )?;
        Ok(ReachAnalysisResult {
            tool_name: parsed.tool_name,
            tool_diameter_mm: parsed.tool_diameter_mm,
            tool_flute_length_mm: parsed.tool_flute_length_mm,
            tool_effective_reach_mm: parsed.tool_effective_reach_mm,
            tool_stickout_length_mm: parsed.tool_stickout_length_mm,
            min_internal_radius_mm: parsed.min_internal_radius_mm,
            has_sharp_internal_corners: parsed.has_sharp_internal_corners,
            max_feature_depth_mm: parsed.max_feature_depth_mm,
            amber_count: parsed.amber_count,
            crimson_count: parsed.crimson_count,
            tight_corner_count: parsed.tight_corner_count,
            narrow_slot_count: parsed.narrow_slot_count,
            flute_exceeded_count: parsed.flute_exceeded_count,
            stickout_exceeded_count: parsed.stickout_exceeded_count,
            highlight_faces: parsed
                .face_issues
                .into_iter()
                .map(|f| ReachHighlightFace {
                    face_id: f.face_id.map(FaceId),
                    kind: parse_reach_issue_kind(&f.kind),
                    severity: parse_reach_severity(&f.severity),
                    triangles_world: Vec::new(),
                    measured_value_mm: f.measured_value_mm,
                    limit_value_mm: f.limit_value_mm,
                    detail: f.detail,
                })
                .collect(),
            highlight_edges: Vec::new(),
        })
    }

    pub(super) fn analyze_machinability_impl(
        &mut self,
        project: &ProjectDocument,
        machine: &MachineDefinition,
        _cad_doc: Option<&CadDocument>,
    ) -> Result<ProjectMachinabilityReport, StepError> {
        let (dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_physics", project, None)?;
        let machine_arg = machine_cli_arg(&dir, machine, "physics")?;
        let proj_arg = proj_path.to_string_lossy();

        // 1. Exercise human-readable `--physics` (must exit 0 when project structure is valid).
        let phys_out = run_cli(&[
            "validate",
            &proj_arg,
            "--machine",
            &machine_arg,
            "--physics",
        ]);
        if !phys_out.success() || !phys_out.stdout.contains("Machinability & Cutting Physics") {
            return Err(StepError::Assertion(format!(
                "`chipcutter validate --physics` failed or omitted physics header (exit {}):\nstdout:\n{}\nstderr:\n{}",
                phys_out.exit_code, phys_out.stdout, phys_out.stderr
            )));
        }

        // 2. Exercise `--strict-physics --json` and verify exit code matches critical findings.
        let strict_out = run_cli(&[
            "validate",
            &proj_arg,
            "--machine",
            &machine_arg,
            "--strict-physics",
            "--json",
        ]);
        let parsed: ValidateReportCliJson =
            parse_cli_json(&strict_out, "validate --strict-physics --json")?;
        if strict_out.success() != parsed.passed {
            return Err(StepError::Assertion(format!(
                "`validate --strict-physics --json` exit_code={} disagrees with passed={}",
                strict_out.exit_code, parsed.passed
            )));
        }
        let physics = parsed.physics.ok_or_else(|| {
            StepError::Assertion(
                "`validate --strict-physics --json` omitted `physics` payload".to_string(),
            )
        })?;
        let expect_strict_pass = physics.critical_count == 0;
        if strict_out.success() != expect_strict_pass {
            return Err(StepError::Assertion(format!(
                "`validate --strict-physics` exit_code={} inconsistent with critical_count={}",
                strict_out.exit_code, physics.critical_count
            )));
        }
        Ok(physics)
    }

    pub(super) fn apply_machinability_fixes_impl(
        &mut self,
        project: &mut ProjectDocument,
        machine: &MachineDefinition,
        _cad_doc: Option<&CadDocument>,
        model_bytes: Option<(&str, &[u8])>,
        apply_all: bool,
    ) -> Result<DriverAdvisorFixOutcome, StepError> {
        let (dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_advisor_fix", project, model_bytes)?;
        let fixed_path = dir.join("advisor_fixed.chip.toml");
        let machine_arg = machine_cli_arg(&dir, machine, "advisor fix")?;
        let proj_arg = proj_path.to_string_lossy();
        let fixed_arg = fixed_path.to_string_lossy();

        // 1. Run `chipcutter advisor check --json`
        let before: ProjectMachinabilityReport = run_cli_json(
            &[
                "advisor",
                "check",
                &proj_arg,
                "--machine",
                &machine_arg,
                "--json",
            ],
            "advisor check --json",
        )?;

        // 2. Run `chipcutter advisor fix [--all] -o fixed.chip.toml --json`
        let mut fix_args = vec![
            "advisor",
            "fix",
            proj_arg.as_ref(),
            "--machine",
            &machine_arg,
            "-o",
            fixed_arg.as_ref(),
            "--json",
        ];
        if apply_all {
            fix_args.push("--all");
        }
        let fix_rep: AdvisorFixReportCliJson = run_cli_json(&fix_args, "advisor fix --json")?;

        *project = reload_project(&fixed_path, "fixed project")?;

        Ok(DriverAdvisorFixOutcome {
            before,
            after: fix_rep.after_report,
            applied_count: fix_rep.applied_count,
        })
    }

    pub(super) fn calculate_feeds_and_speeds_impl(
        &mut self,
        req: &DriverFeedsCalcRequest,
    ) -> Result<DriverFeedsCalcResult, StepError> {
        let dia_arg = req.diameter_mm.to_string();
        let flutes_arg = req.flutes.to_string();
        let run_calc = |extra: &[(&str, String)]| -> Result<ToolsCalcCliJson, StepError> {
            let mut args = vec![
                "tools",
                "calc",
                "--diameter",
                &dia_arg,
                "--flutes",
                &flutes_arg,
                "--json",
            ];
            for (k, v) in extra {
                args.push(k);
                args.push(v.as_str());
            }
            run_cli_json(&args, "tools calc --json")
        };

        let to_preset = |c: &ToolsCalcCliJson| CuttingPreset {
            id: "cli_calc".to_string(),
            name: "CLI Calc".to_string(),
            material: "Aluminum 6061".to_string(),
            material_id: None,
            spindle_rpm: c.spindle_rpm,
            surface_speed_m_min: c.surface_speed_m_min,
            chipload_mm_tooth: c.chipload_mm_tooth,
            cutting_feed_mm_min: c.cutting_feed_mm_min,
            lead_feed_mm_min: c.lead_feed_mm_min,
            ramp_feed_mm_min: c.ramp_feed_mm_min,
            plunge_feed_mm_min: c.plunge_feed_mm_min,
            default_stepdown_mm: req.diameter_mm * 0.5,
            default_stepover_mm: req.stepover_mm,
            optimal_load_mm: None,
            coolant_override: None,
        };

        let base = run_calc(&[
            ("--sfm", req.vc_initial_m_min.to_string()),
            ("--chipload", req.fz_initial_mm_tooth.to_string()),
            ("--ae", req.stepover_mm.to_string()),
            ("--max-thinning-mult", "2.5".to_string()),
        ])?;
        let no_thin = run_calc(&[
            ("--sfm", req.vc_initial_m_min.to_string()),
            ("--chipload", req.fz_initial_mm_tooth.to_string()),
            ("--ae", (req.diameter_mm * 0.55).to_string()),
            ("--max-thinning-mult", "2.5".to_string()),
        ])?;
        let vc_lock = run_calc(&[
            ("--sfm", req.vc_updated_m_min.to_string()),
            ("--chipload", req.fz_initial_mm_tooth.to_string()),
        ])?;
        let vc_unlock = run_calc(&[
            ("--sfm", req.vc_updated_m_min.to_string()),
            ("--feed", base.cutting_feed_mm_min.to_string()),
        ])?;
        let rpm_upd = run_calc(&[
            ("--rpm", req.rpm_updated.to_string()),
            ("--chipload", req.fz_initial_mm_tooth.to_string()),
        ])?;
        let fz_upd = run_calc(&[
            ("--sfm", req.vc_initial_m_min.to_string()),
            ("--chipload", req.fz_updated_mm_tooth.to_string()),
        ])?;
        let vf_upd = run_calc(&[
            ("--sfm", req.vc_initial_m_min.to_string()),
            ("--feed", req.vf_updated_mm_min.to_string()),
        ])?;

        let to_thinning_hint = |c: &ToolsCalcCliJson| {
            c.radial_thinning.as_ref().and_then(|rt| {
                rt.thinning_active.then_some(ChipThinningHint {
                    thickness_ratio: rt.thickness_ratio,
                    actual_hex_mm: rt.actual_hex_mm,
                    compensated_feed_mm_min: rt.uncapped_hint_feed_mm_min,
                })
            })
        };
        let adaptive_feed = base
            .radial_thinning
            .as_ref()
            .map_or(base.cutting_feed_mm_min, |rt| rt.compensated_feed_mm_min);

        Ok(DriverFeedsCalcResult {
            preset_after_vc_lock: to_preset(&vc_lock),
            preset_after_vc_unlock: to_preset(&vc_unlock),
            preset_after_rpm: to_preset(&rpm_upd),
            preset_after_fz: to_preset(&fz_upd),
            preset_after_vf: to_preset(&vf_upd),
            thinning_hint: to_thinning_hint(&base),
            no_thinning_hint: to_thinning_hint(&no_thin),
            adaptive_feed,
        })
    }

    pub(super) fn match_material_preset_impl(
        &mut self,
        tool: &Tool,
        material_id: &str,
    ) -> Result<Option<String>, StepError> {
        let mut proj = ProjectDocument::new("Preset Match Temp");
        proj.ensure_tool_embedded(tool);
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_match_preset", &proj, None)?;
        let proj_arg = proj_path.to_string_lossy();

        let parsed: MatchPresetCliJson = run_cli_json(
            &[
                "tools",
                "match-preset",
                "--tool",
                &tool.id.0,
                "--project",
                &proj_arg,
                "--material",
                material_id,
                "--json",
            ],
            "tools match-preset --json",
        )?;
        Ok(parsed.matched_preset.map(|p| p.id))
    }

    pub(super) fn exercise_material_preset_workflow_impl(
        &mut self,
        manual_rpm_override: f64,
        expected_doc_rpm: f64,
        expected_doc_feed: f64,
    ) -> Result<DriverMaterialWorkflowOutcome, StepError> {
        let dir = self.alloc_workspace("bdd_cli_mat_workflow")?;
        let proj_path = dir.join("atc_mat.chip.toml");
        let switched_path = dir.join("atc_mat_switched.chip.toml");
        let proj_arg = proj_path.to_string_lossy();
        let switched_arg = switched_path.to_string_lossy();

        // 1. `chipcutter project new --machine carvera --material aluminum-6063-t5 --pure-2d`
        run_cli_ok(
            &[
                "project",
                "new",
                &proj_arg,
                "--machine",
                CARVERA_MACHINE_ID,
                "--material",
                ALUMINUM_6063_T5_ID,
                "--pure-2d",
                "--json",
            ],
            "project new",
        )?;
        let initial_doc = reload_project(&proj_path, "created ATC project")?;
        let effective_initial_material_id = initial_doc.effective_workpiece_material().id.clone();

        // 2. `chipcutter op add --strategy pocket-2d` & `adaptive-2d`
        for strat in ["pocket-2d", "adaptive-2d"] {
            run_cli_ok(
                &["op", "add", &proj_arg, "--strategy", strat, "--json"],
                &format!("op add --strategy {strat}"),
            )?;
        }
        let after_add = reload_project(&proj_path, "after op add")?;
        let op0_id = after_add.setups[0].operations[0].id.clone();
        let op0_initial_preset = after_add.setups[0].operations[0].preset_id.clone();
        let op1_initial_preset = after_add.setups[0].operations[1].preset_id.clone();

        // 3. Apply manual spindle RPM override via `chipcutter op edit`
        let rpm_arg = manual_rpm_override.to_string();
        run_cli_ok(
            &[
                "op", "edit", &proj_arg, "--op", &op0_id, "--rpm", &rpm_arg, "--json",
            ],
            "op edit --rpm",
        )?;

        // 4. Switch material to 6061-T6 and apply matching presets (`-o switched_path` keeps pre-switch snapshot for undo).
        run_cli_ok(
            &[
                "project",
                "set-properties",
                &proj_arg,
                "--material",
                ALUMINUM_6061_T6_ID,
                "--apply-presets",
                "-o",
                &switched_arg,
                "--json",
            ],
            "project set-properties --apply-presets",
        )?;
        let after_sw = reload_project(&switched_path, "switched project")?;
        let op0_preset_after_apply = after_sw.setups[0].operations[0].preset_id.clone();
        let op0_rpm_after_apply = after_sw.setups[0].operations[0].feed_overrides.spindle_rpm;

        // 5. Rollback to prior material presets via `project set-properties --material aluminum-6063-t5 --apply-presets`
        run_cli_ok(
            &[
                "project",
                "set-properties",
                &switched_arg,
                "--material",
                ALUMINUM_6063_T5_ID,
                "--apply-presets",
                "--json",
            ],
            "project set-properties rollback",
        )?;
        let after_rb = reload_project(&switched_path, "rolled-back project")?;
        let op0_preset_after_undo = after_rb.setups[0].operations[0].preset_id.clone();

        // 6. Document-level 2-op test (1 unmatched with overrides + 1 already matched) via CLI
        let mut doc = ProjectDocument::new("6063 Extrusion Bracket");
        doc.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6063_T5_ID));
        let carvera = builtin_carvera_machine();
        let t1 = carvera
            .tools
            .iter()
            .find(|t| t.tool_number == 1)
            .ok_or_else(|| StepError::Execution("carvera T1 missing".to_string()))?;
        let t2 = carvera
            .tools
            .iter()
            .find(|t| t.tool_number == 2)
            .ok_or_else(|| StepError::Execution("carvera T2 missing".to_string()))?;
        doc.ensure_tool_embedded(t1);
        doc.ensure_tool_embedded(t2);

        let mut dop1 = Operation::new("op1", "Pocket 1", OperationKind::Pocket2D);
        dop1.tool_id = Some(t1.id.clone());
        dop1.preset_id = Some("carvera_atc_al6061".to_string());
        dop1.feed_overrides.spindle_rpm = Some(expected_doc_rpm);
        dop1.feed_overrides.cutting_feed_mm_min = Some(expected_doc_feed);
        let mut dop2 = Operation::new("op2", "Contour 1", OperationKind::Contour2D);
        dop2.tool_id = Some(t2.id.clone());
        dop2.preset_id = Some("carvera_atc_al6063_deep".to_string());
        doc.setups[0].operations = vec![dop1, dop2];

        let doc_unmatched_before = doc.count_operations_needing_preset_match();
        let doc_path = dir.join("doc_presets.chip.toml");
        doc.save_to_path(&doc_path)
            .map_err(|e| StepError::Execution(format!("save doc_presets: {e}")))?;
        let doc_arg = doc_path.to_string_lossy();

        let doc_json: ProjectSetPropsCliJson = run_cli_json(
            &[
                "project",
                "set-properties",
                &doc_arg,
                "--material",
                ALUMINUM_6063_T5_ID,
                "--apply-presets",
                "--json",
            ],
            "project set-properties --json",
        )?;
        let reloaded_doc = reload_project(&doc_path, "doc_presets")?;
        let doc_unmatched_after = reloaded_doc.count_operations_needing_preset_match();
        let doc_op0 = &reloaded_doc.setups[0].operations[0];
        let doc_op1 = &reloaded_doc.setups[0].operations[1];
        let op0_changed = doc_op0.preset_id.as_deref() != Some("carvera_atc_al6061");
        let op1_unchanged = doc_op1.preset_id.as_deref() == Some("carvera_atc_al6063_deep");

        Ok(DriverMaterialWorkflowOutcome {
            effective_initial_material_id,
            op0_initial_preset,
            op1_initial_preset,
            op0_preset_after_apply,
            op0_rpm_after_apply,
            op0_preset_after_undo,
            doc_unmatched_before,
            doc_updated_count: doc_json.presets_updated,
            doc_op0_preset_after: doc_op0.preset_id.clone(),
            doc_op0_rpm_after: doc_op0.feed_overrides.spindle_rpm,
            doc_op0_feed_after: doc_op0.feed_overrides.cutting_feed_mm_min,
            doc_op0_status_after: if op0_changed {
                OperationStatus::Dirty
            } else {
                OperationStatus::Clean
            },
            doc_op1_status_after: if op1_unchanged {
                OperationStatus::Clean
            } else {
                OperationStatus::Dirty
            },
            doc_unmatched_after,
        })
    }

    pub(super) fn exercise_post_profile_guards_and_clone_impl(
        &mut self,
        builtin: &PostProfile,
        custom_id: &str,
        custom_name: &str,
        custom_decimals: usize,
    ) -> Result<DriverPostGuardOutcome, StepError> {
        let cfg_dir = self.alloc_workspace("bdd_cli_post_guard")?;
        let cfg_arg = cfg_dir.to_string_lossy();
        let dec_arg = custom_decimals.to_string();

        let classify_ro = |out: &CliRunOutput, id: &str| -> Option<PostError> {
            if out.success() {
                return None;
            }
            let txt = format!("{}\n{}", out.stdout, out.stderr).to_ascii_lowercase();
            if txt.contains("built-in") || txt.contains("read-only") || txt.contains("readonly") {
                Some(PostError::BuiltInReadOnly { id: id.to_string() })
            } else {
                Some(PostError::UnknownProfile { id_or_path: txt })
            }
        };

        // 1. Attempt edit, delete, and shadow-clone of built-in profile -> all must fail read-only.
        let edit_bi = run_cli(&[
            "posts",
            "edit",
            &builtin.id,
            "--coord-decimals",
            &dec_arg,
            "--config-dir",
            &cfg_arg,
        ]);
        let del_bi = run_cli(&["posts", "delete", &builtin.id, "--config-dir", &cfg_arg]);
        let shadow_bi = run_cli(&[
            "posts",
            "clone",
            &builtin.id,
            &builtin.id,
            "--name",
            "Shadow Builtin",
            "--config-dir",
            &cfg_arg,
        ]);

        // 2. Clone built-in -> custom_id, edit coord_decimals, verify via `posts list --json`.
        run_cli_ok(
            &[
                "posts",
                "clone",
                &builtin.id,
                custom_id,
                "--name",
                custom_name,
                "--config-dir",
                &cfg_arg,
                "--json",
            ],
            "posts clone",
        )?;
        run_cli_ok(
            &[
                "posts",
                "edit",
                custom_id,
                "--coord-decimals",
                &dec_arg,
                "--config-dir",
                &cfg_arg,
                "--json",
            ],
            "posts edit",
        )?;
        let profiles_before: Vec<PostProfileCliJson> = run_cli_json(
            &["posts", "list", "--config-dir", &cfg_arg, "--json"],
            "posts list --json",
        )?;
        let reloaded_custom = profiles_before
            .into_iter()
            .find(|p| p.profile.id == custom_id)
            .map(|mut p| {
                p.profile.is_builtin = p.is_builtin;
                p.profile
            });

        // 3. Delete custom profile and confirm it disappears from `posts list --json`.
        run_cli_ok(
            &[
                "posts",
                "delete",
                custom_id,
                "--config-dir",
                &cfg_arg,
                "--json",
            ],
            "posts delete",
        )?;
        let profiles_after: Vec<PostProfileCliJson> = run_cli_json(
            &["posts", "list", "--config-dir", &cfg_arg, "--json"],
            "posts list --json (after delete)",
        )?;
        let custom_deleted = !profiles_after.iter().any(|p| p.profile.id == custom_id);

        Ok(DriverPostGuardOutcome {
            save_builtin_err: classify_ro(&edit_bi, &builtin.id),
            delete_builtin_err: classify_ro(&del_bi, &builtin.id),
            shadow_clone_err: classify_ro(&shadow_bi, &builtin.id),
            reloaded_custom,
            custom_deleted,
        })
    }

    pub(super) fn exercise_machine_profile_guards_and_clone_impl(
        &mut self,
        builtin: &MachineDefinition,
        custom_id: &str,
        custom_name: &str,
        new_x_travel_mm: f64,
    ) -> Result<DriverMachineGuardOutcome, StepError> {
        let cfg_dir = self.alloc_workspace("bdd_cli_machine_guard")?;
        let cfg_arg = cfg_dir.to_string_lossy();
        let travel_arg = new_x_travel_mm.to_string();

        let classify_ro = |out: &CliRunOutput, id: &str| -> Option<String> {
            if out.success() {
                return None;
            }
            let txt = format!("{}\n{}", out.stdout, out.stderr);
            let low = txt.to_ascii_lowercase();
            if low.contains("built-in") || low.contains("read-only") || low.contains("readonly") {
                Some(format!("BuiltInReadOnly:{id}"))
            } else {
                Some(format!("Unexpected:{txt}"))
            }
        };

        let edit_bi = run_cli(&[
            "machines",
            "edit",
            &builtin.id,
            "--travel-x",
            &travel_arg,
            "--config-dir",
            &cfg_arg,
        ]);
        let del_bi = run_cli(&["machines", "delete", &builtin.id, "--config-dir", &cfg_arg]);
        let shadow_bi = run_cli(&[
            "machines",
            "clone",
            &builtin.id,
            &builtin.id,
            "--name",
            "Shadow Machine",
            "--config-dir",
            &cfg_arg,
        ]);

        run_cli_ok(
            &[
                "machines",
                "clone",
                &builtin.id,
                custom_id,
                "--name",
                custom_name,
                "--config-dir",
                &cfg_arg,
                "--json",
            ],
            "machines clone",
        )?;
        run_cli_ok(
            &[
                "machines",
                "edit",
                custom_id,
                "--travel-x",
                &travel_arg,
                "--config-dir",
                &cfg_arg,
                "--json",
            ],
            "machines edit",
        )?;
        let machines: Vec<MachineCliJson> = run_cli_json(
            &["machines", "list", "--config-dir", &cfg_arg, "--json"],
            "machines list --json",
        )?;
        let builtin_still_readonly = machines
            .iter()
            .any(|m| m.machine.id == builtin.id && m.is_builtin);
        let reloaded_custom = machines
            .into_iter()
            .find(|m| m.machine.id == custom_id)
            .map(|mut m| {
                m.machine.is_builtin = m.is_builtin;
                m.machine
            });

        Ok(DriverMachineGuardOutcome {
            save_builtin_err: classify_ro(&edit_bi, &builtin.id),
            delete_builtin_err: classify_ro(&del_bi, &builtin.id),
            shadow_clone_err: classify_ro(&shadow_bi, &builtin.id),
            reloaded_custom,
            builtin_still_readonly,
        })
    }
}
