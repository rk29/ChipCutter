//! Measurement, tool-reach, Machinability Advisor, feeds/speeds calculator, material preset
//! workflow, and built-in post/machine read-only guard CLI actions.

use std::path::Path;

use chip_cad::{CadDocument, EdgeId, FaceId, MeasurementResult};
use chip_cam::{
    OperationKind, OperationStatus, ReachAnalysisResult, ReachHighlightEdge, ReachHighlightFace,
};
use chip_cli::CliRunOutput;
use chip_machines::MachineDefinition;
use chip_post::{PostError, PostProfile};
use chip_project::{AdvisorFixReportJson, ProjectDocument, ProjectMachinabilityReport};
use chip_tools::{ChipThinningHint, CutterGeometry, CuttingPreset, Tool};

use crate::{
    driver::{
        DriverAdvisorFixOutcome, DriverFeedsCalcRequest, DriverFeedsCalcResult,
        DriverGlobalToolCatalogView, DriverGlobalToolEntry, DriverMachineProfileAction,
        DriverPostProfileAction, TempWorkspacePool,
        cli::{
            CliDriver,
            json_dto::{
                MachineCliJson, MatchPresetCliJson, MeasureReportCliJson, PostProfileCliJson,
                ProjectSetPropsCliJson, ReachReportCliJson, ToolsAddPresetCliJson,
                ToolsCalcCliJson, ToolsListCliJson, ValidateReportCliJson,
                measure_payload_to_result, parse_reach_issue_kind, parse_reach_severity,
            },
            machine_cli_arg, parse_cli_json, reload_project, require_model_bytes,
            require_project_model_bytes, run_cli, run_cli_json, run_cli_ok, setup_id_at,
        },
    },
    registry::StepError,
};

fn op_kind_cli_strategy(kind: OperationKind) -> Result<&'static str, StepError> {
    match kind {
        OperationKind::Pocket2D => Ok("pocket-2d"),
        OperationKind::Adaptive3D => Ok("adaptive-2d"),
        OperationKind::Contour2D => Ok("contour-2d"),
        other => Err(StepError::Execution(format!(
            "unsupported CLI op strategy for {other:?}"
        ))),
    }
}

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
        require_project_model_bytes(project, model_bytes, None, "analyze_tool_reach")?;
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
            highlight_edges: parsed
                .edge_issues
                .into_iter()
                .map(|e| ReachHighlightEdge {
                    edge_id: e.edge_id.map(EdgeId),
                    kind: parse_reach_issue_kind(&e.kind),
                    severity: parse_reach_severity(&e.severity),
                    segments_world: Vec::new(),
                    measured_value_mm: e.measured_value_mm,
                    limit_value_mm: e.limit_value_mm,
                    detail: e.detail,
                })
                .collect(),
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
        let fix_rep: AdvisorFixReportJson = run_cli_json(&fix_args, "advisor fix --json")?;
        let after = fix_rep.after_report.ok_or_else(|| {
            StepError::Assertion("`advisor fix --json` missing `after_report`".to_string())
        })?;

        *project = reload_project(&fixed_path, "fixed project")?;

        Ok(DriverAdvisorFixOutcome {
            before,
            after,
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

    pub(super) fn run_post_profile_action_impl(
        &mut self,
        config_dir: &Path,
        action: DriverPostProfileAction<'_>,
    ) -> Result<Result<(), PostError>, StepError> {
        let cfg_arg = config_dir.to_string_lossy();
        let classify_ro = |out: &CliRunOutput, id: &str| -> Result<(), PostError> {
            if out.success() {
                return Ok(());
            }
            let txt = format!("{}\n{}", out.stdout, out.stderr).to_ascii_lowercase();
            if txt.contains("built-in") || txt.contains("read-only") || txt.contains("readonly") {
                Err(PostError::BuiltInReadOnly { id: id.to_string() })
            } else {
                Err(PostError::UnknownProfile { id_or_path: txt })
            }
        };
        let res = match action {
            DriverPostProfileAction::Clone {
                source,
                target_id,
                target_name,
            } => {
                let out = run_cli(&[
                    "posts",
                    "clone",
                    &source.id,
                    target_id,
                    "--name",
                    target_name,
                    "--config-dir",
                    &cfg_arg,
                    "--json",
                ]);
                classify_ro(&out, target_id)
            }
            DriverPostProfileAction::EditCoordDecimals {
                profile,
                coord_decimals,
            } => {
                let dec_arg = coord_decimals.to_string();
                let out = run_cli(&[
                    "posts",
                    "edit",
                    &profile.id,
                    "--coord-decimals",
                    &dec_arg,
                    "--config-dir",
                    &cfg_arg,
                    "--json",
                ]);
                classify_ro(&out, &profile.id)
            }
            DriverPostProfileAction::Delete { id } => {
                let out = run_cli(&["posts", "delete", id, "--config-dir", &cfg_arg, "--json"]);
                classify_ro(&out, id)
            }
            DriverPostProfileAction::Export { id, dest } => {
                let dest_arg = dest.to_string_lossy();
                let out = run_cli(&[
                    "posts",
                    "export",
                    id,
                    "--output",
                    &dest_arg,
                    "--config-dir",
                    &cfg_arg,
                    "--json",
                ]);
                classify_ro(&out, id)
            }
            DriverPostProfileAction::Import { src } => {
                let src_arg = src.to_string_lossy();
                let out = run_cli(&[
                    "posts",
                    "import",
                    &src_arg,
                    "--config-dir",
                    &cfg_arg,
                    "--json",
                ]);
                classify_ro(&out, &src_arg)
            }
        };
        Ok(res)
    }

    pub(super) fn list_post_profiles_impl(
        &mut self,
        config_dir: &Path,
    ) -> Result<Vec<PostProfile>, StepError> {
        let cfg_arg = config_dir.to_string_lossy();
        let profiles: Vec<PostProfileCliJson> = run_cli_json(
            &["posts", "list", "--config-dir", &cfg_arg, "--json"],
            "posts list --json",
        )?;
        Ok(profiles
            .into_iter()
            .map(|mut p| {
                p.profile.is_builtin = p.is_builtin;
                p.profile
            })
            .collect())
    }

    pub(super) fn run_machine_profile_action_impl(
        &mut self,
        config_dir: &Path,
        action: DriverMachineProfileAction<'_>,
    ) -> Result<Result<(), String>, StepError> {
        let cfg_arg = config_dir.to_string_lossy();
        let classify_ro = |out: &CliRunOutput, id: &str| -> Result<(), String> {
            if out.success() {
                return Ok(());
            }
            let txt = format!("{}\n{}", out.stdout, out.stderr);
            let low = txt.to_ascii_lowercase();
            if low.contains("built-in") || low.contains("read-only") || low.contains("readonly") {
                Err(format!("BuiltInReadOnly:{id}"))
            } else {
                Err(format!("Unexpected:{txt}"))
            }
        };
        let res = match action {
            DriverMachineProfileAction::Clone {
                source,
                target_id,
                target_name,
            } => {
                let out = run_cli(&[
                    "machines",
                    "clone",
                    &source.id,
                    target_id,
                    "--name",
                    target_name,
                    "--config-dir",
                    &cfg_arg,
                    "--json",
                ]);
                classify_ro(&out, target_id)
            }
            DriverMachineProfileAction::EditXTravel {
                machine,
                x_travel_mm,
            } => {
                let travel_arg = x_travel_mm.to_string();
                let out = run_cli(&[
                    "machines",
                    "edit",
                    &machine.id,
                    "--travel-x",
                    &travel_arg,
                    "--config-dir",
                    &cfg_arg,
                    "--json",
                ]);
                classify_ro(&out, &machine.id)
            }
            DriverMachineProfileAction::Delete { id } => {
                let out = run_cli(&["machines", "delete", id, "--config-dir", &cfg_arg, "--json"]);
                classify_ro(&out, id)
            }
            DriverMachineProfileAction::Export { id, dest } => {
                let dest_arg = dest.to_string_lossy();
                let out = run_cli(&[
                    "machines",
                    "export",
                    id,
                    "--output",
                    &dest_arg,
                    "--config-dir",
                    &cfg_arg,
                    "--json",
                ]);
                classify_ro(&out, id)
            }
            DriverMachineProfileAction::Import { src } => {
                let src_arg = src.to_string_lossy();
                let out = run_cli(&[
                    "machines",
                    "import",
                    &src_arg,
                    "--config-dir",
                    &cfg_arg,
                    "--json",
                ]);
                classify_ro(&out, &src_arg)
            }
        };
        Ok(res)
    }

    pub(super) fn list_machine_profiles_impl(
        &mut self,
        config_dir: &Path,
    ) -> Result<Vec<MachineDefinition>, StepError> {
        let cfg_arg = config_dir.to_string_lossy();
        let machines: Vec<MachineCliJson> = run_cli_json(
            &["machines", "list", "--config-dir", &cfg_arg, "--json"],
            "machines list --json",
        )?;
        Ok(machines
            .into_iter()
            .map(|mut m| {
                m.machine.is_builtin = m.is_builtin;
                m.machine
            })
            .collect())
    }

    pub(super) fn create_project_and_add_ops_for_material_impl(
        &mut self,
        machine_id: &str,
        material_id: &str,
        op_kinds: &[OperationKind],
    ) -> Result<ProjectDocument, StepError> {
        let dir = self.alloc_workspace("bdd_cli_mat_create")?;
        let proj_path = dir.join("job.chip.toml");
        let proj_arg = proj_path.to_string_lossy();

        run_cli_ok(
            &[
                "project",
                "new",
                &proj_arg,
                "--machine",
                machine_id,
                "--material",
                material_id,
                "--pure-2d",
                "--json",
            ],
            "project new",
        )?;
        for &kind in op_kinds {
            let strat = op_kind_cli_strategy(kind)?;
            run_cli_ok(
                &["op", "add", &proj_arg, "--strategy", strat, "--json"],
                &format!("op add --strategy {strat}"),
            )?;
        }
        reload_project(&proj_path, "created project with ops")
    }

    pub(super) fn apply_workpiece_material_presets_impl(
        &mut self,
        project: &mut ProjectDocument,
        material_id: &str,
        apply_matching_presets: bool,
    ) -> Result<usize, StepError> {
        let prior_presets: Vec<Vec<(Option<String>, OperationStatus)>> = project
            .setups
            .iter()
            .map(|s| {
                s.operations
                    .iter()
                    .map(|o| (o.preset_id.clone(), o.runtime_status.clone()))
                    .collect()
            })
            .collect();

        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_mat_props", project, None)?;
        let proj_arg = proj_path.to_string_lossy();
        let mut args = vec![
            "project",
            "set-properties",
            &proj_arg,
            "--material",
            material_id,
        ];
        if apply_matching_presets {
            args.push("--apply-presets");
        }
        args.push("--json");

        let resp: ProjectSetPropsCliJson =
            run_cli_json(&args, "project set-properties --material")?;
        let mut reloaded = reload_project(&proj_path, "after project set-properties")?;

        // Reconstruct `#[serde(skip)]` `runtime_status` based on whether each op's preset changed.
        for (s_idx, setup) in reloaded.setups.iter_mut().enumerate() {
            if let Some(prior_setup) = prior_presets.get(s_idx) {
                for (o_idx, op) in setup.operations.iter_mut().enumerate() {
                    if let Some((prior_preset, prior_status)) = prior_setup.get(o_idx) {
                        if &op.preset_id == prior_preset {
                            op.runtime_status = prior_status.clone();
                        } else {
                            op.runtime_status = OperationStatus::Dirty;
                        }
                    }
                }
            }
        }
        *project = reloaded;
        Ok(resp.presets_updated)
    }

    pub(super) fn undo_last_project_edit_impl(
        &mut self,
        project: &mut ProjectDocument,
        fallback_snapshot: &ProjectDocument,
    ) -> Result<bool, StepError> {
        let (dir, snap_path) =
            self.write_project_and_optional_model("bdd_cli_undo_snap", fallback_snapshot, None)?;
        let restored_path = dir.join("restored.chip.toml");
        let snap_arg = snap_path.to_string_lossy();
        let restored_arg = restored_path.to_string_lossy();
        run_cli_ok(
            &["project", "save", &snap_arg, "-o", &restored_arg, "--json"],
            "project save rollback",
        )?;
        *project = reload_project(&restored_path, "rolled-back project")?;
        Ok(true)
    }

    pub(super) fn check_machinability_advisor_impl(
        &mut self,
        project: &ProjectDocument,
        machine: &MachineDefinition,
    ) -> Result<ProjectMachinabilityReport, StepError> {
        let (dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_advisor_check", project, None)?;
        let machine_arg = machine_cli_arg(&dir, machine, "advisor check")?;
        let proj_arg = proj_path.to_string_lossy();
        run_cli_json(
            &[
                "advisor",
                "check",
                &proj_arg,
                "--machine",
                &machine_arg,
                "--json",
            ],
            "advisor check --json",
        )
    }

    pub(super) fn materialize_derived_preset_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        _machine_max_rpm: Option<f64>,
    ) -> Result<String, StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_materialize", project, None)?;
        let proj_arg = proj_path.to_string_lossy();
        let op = project
            .setups
            .get(setup_idx)
            .and_then(|s| s.operations.get(op_idx))
            .ok_or_else(|| StepError::MissingState(format!("op ({setup_idx}, {op_idx})")))?;
        let op_id = op.id.clone();
        let tool_id = op
            .tool_id
            .as_ref()
            .ok_or_else(|| StepError::MissingState("op.tool_id".to_string()))?
            .0
            .clone();
        let material_id = project.effective_workpiece_material().id.clone();

        let added: ToolsAddPresetCliJson = run_cli_json(
            &[
                "tools",
                "add-preset",
                "--project",
                &proj_arg,
                "--tool",
                &tool_id,
                "--material-id",
                &material_id,
                "--derive",
                "--json",
            ],
            "tools add-preset --material-id --derive",
        )?;
        let saved_preset_id = added.preset.id;
        run_cli_ok(
            &[
                "op",
                "set",
                &proj_arg,
                "--op",
                &op_id,
                "--preset",
                &saved_preset_id,
                "--json",
            ],
            "op set --preset",
        )?;
        *project = reload_project(&proj_path, "after materialize preset")?;
        Ok(saved_preset_id)
    }

    pub(super) fn register_and_list_global_tools_impl(
        &mut self,
        config_dir: &Path,
        custom_tool: &Tool,
        machine_ids: &[&str],
    ) -> Result<Vec<DriverGlobalToolCatalogView>, StepError> {
        let cfg_arg = config_dir.to_string_lossy();
        let (dia, flutes, flute_len) = match &custom_tool.geometry {
            CutterGeometry::FlatEndmill {
                diameter_mm,
                flutes,
                flute_length_mm,
                ..
            } => (*diameter_mm, *flutes, *flute_length_mm),
            other => {
                return Err(StepError::Execution(format!(
                    "expected FlatEndmill custom tool for CLI tools add, got {other:?}"
                )));
            }
        };
        let num_arg = custom_tool.tool_number.to_string();
        let dia_arg = dia.to_string();
        let flutes_arg = flutes.to_string();
        let flute_len_arg = flute_len.to_string();
        let stickout_arg = custom_tool.stickout_length_mm.to_string();

        run_cli_ok(
            &[
                "tools",
                "add",
                "--config-dir",
                &cfg_arg,
                "--id",
                &custom_tool.id.0,
                "--number",
                &num_arg,
                "--name",
                &custom_tool.name,
                "--type",
                "flat",
                "--diameter",
                &dia_arg,
                "--flutes",
                &flutes_arg,
                "--flute-length",
                &flute_len_arg,
                "--stickout",
                &stickout_arg,
                "--json",
            ],
            "tools add --config-dir",
        )?;

        let mut views = Vec::with_capacity(machine_ids.len());
        for &machine_id in machine_ids {
            let list: ToolsListCliJson = run_cli_json(
                &[
                    "tools",
                    "list",
                    "--machine",
                    machine_id,
                    "--config-dir",
                    &cfg_arg,
                    "--json",
                ],
                &format!("tools list --machine {machine_id}"),
            )?;
            let entries = list
                .tools
                .into_iter()
                .map(|t| DriverGlobalToolEntry {
                    id: t.id,
                    is_flat_endmill: t.kind.to_ascii_lowercase().contains("flat"),
                    is_user: t.origin == "user",
                    is_preferred: t.preferred,
                })
                .collect();
            views.push(DriverGlobalToolCatalogView {
                preferred_count: list.preferred_count,
                entries,
            });
        }
        Ok(views)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn assign_global_tool_to_new_op_impl(
        &mut self,
        project: &mut ProjectDocument,
        config_dir: &Path,
        _custom_tool: &Tool,
        switch_machine_id: Option<&str>,
        op_kind: OperationKind,
        op_id: &str,
        tool_id: &str,
    ) -> Result<Option<String>, StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_global_assign", project, None)?;
        let proj_arg = proj_path.to_string_lossy();
        let cfg_arg = config_dir.to_string_lossy();

        if let Some(target_id) = switch_machine_id {
            run_cli_ok(
                &[
                    "project",
                    "set-properties",
                    &proj_arg,
                    "--machine",
                    target_id,
                    "--config-dir",
                    &cfg_arg,
                    "--json",
                ],
                "project set-properties --machine",
            )?;
        }

        let strat = op_kind_cli_strategy(op_kind)?;
        run_cli_ok(
            &[
                "op",
                "add",
                &proj_arg,
                "--strategy",
                strat,
                "--id",
                op_id,
                "--tool",
                tool_id,
                "--config-dir",
                &cfg_arg,
                "--json",
            ],
            "op add global tool",
        )?;
        *project = reload_project(&proj_path, "after global tool op add")?;
        Ok(project.setups[0]
            .operations
            .iter()
            .find(|o| o.id == op_id)
            .and_then(|o| o.tool_id.as_ref())
            .map(|id| id.0.clone()))
    }
}
