//! `CliDriver` implementations for tool preset CRUD/errors, operation suppression and edit flags,
//! `inspect --expand`, specialty cutter creation, `machines edit`/`posts edit` `--from-file`,
//! workholding geometry flags, keepout clear/unlink, and sketch face-anchor/polyline/text options.

use chip_cam::{
    FixtureKind, MachiningBoundaryMode, RestMachiningMode, ToolContainmentMode, WcsOrientationMode,
};
use chip_sketch::{FaceSketchOriginMode, SketchAnchor, SketchEntity};
use chip_tools::CutterGeometry;
use serde_json::Value;

use crate::{
    driver::{
        cli::{CliDriver, reload_project, run_cli, run_cli_json, run_cli_ok},
        cli_mcp_authoring_types::{
            CliInspectExpandObs, CliKeepoutFlagObs, CliMachineEditObs, CliOpEditFlagsObs,
            CliOpSuppressedObs, CliPostEditObs, CliPresetFaultObs, CliPresetMutationObs,
            CliSetupWcsEditObs, CliSketchOptionObs, CliSpecialtyCutterObs, CliSpecialtyEditObs,
            CliWorkholdingFlagObs, SurfaceProjectEnv,
        },
    },
    registry::StepError,
    steps::params::{
        CliInspectExpandMode, CliInvalidPresetFault, CliOpEditFlagKind, CliPresetLibraryScope,
        CliSketchCreationOption, CliSpecialtyCutterKind, CliSpecialtyEditKind,
        CliWorkholdingFlagOption,
    },
};

const BDD_PRESET_TOOL_ID: &str = "bdd_preset_tool";
const BDD_REMOVABLE_PRESET_ID: &str = "bdd_removable_preset";
const BDD_ADDED_PRESET_ID: &str = "bdd_cli_added_preset";

fn seed_global_tool_if_needed(cfg_arg: &str, with_removable_preset: bool) -> Result<(), StepError> {
    let _ = run_cli_ok(
        &cli_args!(
            "tools" "add" "--config-dir" cfg_arg
            "--id" BDD_PRESET_TOOL_ID "--number" "77" "--type" "flat"
            "--diameter" "6" "--flutes" "3" "--name" "Global Preset Test Tool"
        ),
        "seed global tool for preset test",
    )?;
    if with_removable_preset {
        let _ = run_cli_ok(
            &cli_args!(
                "tools" "preset" "add" "--config-dir" cfg_arg
                "--tool" BDD_PRESET_TOOL_ID "--id" BDD_REMOVABLE_PRESET_ID
                "--name" "Removable Global Preset" "--material-id" "aluminum-6061-t6" "--derive"
            ),
            "seed removable global preset",
        )?;
    }
    Ok(())
}

fn check_global_preset_present(cfg_arg: &str, preset_id: &str) -> Result<bool, StepError> {
    let val: Value = run_cli_json(
        &cli_args!("tools" "inspect" BDD_PRESET_TOOL_ID "--config-dir" cfg_arg "--json"),
        "tools inspect global tool --json",
    )?;
    let present = val["presets"]
        .as_array()
        .is_some_and(|arr| arr.iter().any(|p| p["id"].as_str() == Some(preset_id)));
    Ok(present)
}

fn specialty_cutter_args(proj_arg: &str, cutter: CliSpecialtyCutterKind) -> Vec<String> {
    let id = format!("spec_{}", cutter.as_str().replace('-', "_"));
    let name = format!("Specialty {}", cutter.as_str());
    match cutter {
        CliSpecialtyCutterKind::Ball => cli_args!(
            "tools" "add" "--project" proj_arg "--id" id "--name" name
            "--type" "ball" "--diameter" "6" "--flutes" "2" "--flute-length" "18"
        ),
        CliSpecialtyCutterKind::BullNose => cli_args!(
            "tools" "add" "--project" proj_arg "--id" id "--name" name
            "--type" "bull-nose" "--diameter" "8" "--corner-radius" "1.0" "--flutes" "4"
        ),
        CliSpecialtyCutterKind::Chamfer => cli_args!(
            "tools" "add" "--project" proj_arg "--id" id "--name" name
            "--type" "chamfer" "--diameter" "10" "--tip-diameter" "1.0" "--included-angle" "90" "--flutes" "2"
        ),
        CliSpecialtyCutterKind::Lollipop => cli_args!(
            "tools" "add" "--project" proj_arg "--id" id "--name" name
            "--type" "lollipop" "--diameter" "6" "--neck-diameter" "3.5" "--neck-length" "18" "--flutes" "4"
        ),
        CliSpecialtyCutterKind::Dovetail => cli_args!(
            "tools" "add" "--project" proj_arg "--id" id "--name" name
            "--type" "dovetail" "--diameter" "12" "--side-angle" "60" "--cutting-height" "6"
            "--neck-diameter" "4.5" "--neck-length" "16" "--flutes" "4"
        ),
        CliSpecialtyCutterKind::SlotMill => cli_args!(
            "tools" "add" "--project" proj_arg "--id" id "--name" name
            "--type" "slot-mill" "--diameter" "16" "--cutting-thickness" "3" "--corner-radius" "0.2"
            "--neck-diameter" "8" "--neck-length" "20" "--flutes" "4"
        ),
        CliSpecialtyCutterKind::ThreadMill => cli_args!(
            "tools" "add" "--project" proj_arg "--id" id "--name" name
            "--type" "thread-mill" "--diameter" "6" "--pitch" "1.0" "--teeth-count" "3"
            "--thread-angle" "60" "--neck-diameter" "4" "--neck-length" "16" "--flutes" "3"
        ),
        CliSpecialtyCutterKind::TaperedBall => cli_args!(
            "tools" "add" "--project" proj_arg "--id" id "--name" name
            "--type" "tapered-ball" "--tip-diameter" "1.5" "--taper-angle" "5.0"
            "--flute-length" "25" "--shank-diameter" "6" "--flutes" "2"
        ),
    }
}

fn cutter_geometry_matches(geom: &CutterGeometry, cutter: CliSpecialtyCutterKind) -> bool {
    matches!(
        (geom, cutter),
        (
            CutterGeometry::BallEndmill { .. },
            CliSpecialtyCutterKind::Ball
        ) | (
            CutterGeometry::BullNoseEndmill { .. },
            CliSpecialtyCutterKind::BullNose
        ) | (
            CutterGeometry::ChamferMill { .. },
            CliSpecialtyCutterKind::Chamfer
        ) | (
            CutterGeometry::LollipopEndmill { .. },
            CliSpecialtyCutterKind::Lollipop
        ) | (
            CutterGeometry::DovetailCutter { .. },
            CliSpecialtyCutterKind::Dovetail
        ) | (
            CutterGeometry::SlotMill { .. },
            CliSpecialtyCutterKind::SlotMill
        ) | (
            CutterGeometry::ThreadMill { .. },
            CliSpecialtyCutterKind::ThreadMill
        ) | (
            CutterGeometry::TaperedBallEndmill { .. },
            CliSpecialtyCutterKind::TaperedBall
        )
    )
}

impl CliDriver {
    pub(super) fn cli_run_preset_add_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        scope: CliPresetLibraryScope,
    ) -> Result<CliPresetMutationObs, StepError> {
        let (_dir, proj_path, proj_arg, cfg_arg) = self.stage_project_with_cfg(
            "bdd_cli_preset_add",
            env.project,
            env.model_bytes,
            env.extra_model_files,
        )?;
        match scope {
            CliPresetLibraryScope::Project => {
                let tool_id = env
                    .project
                    .tools
                    .first()
                    .map(|t| t.id.0.clone())
                    .ok_or_else(|| StepError::MissingState("project tool".into()))?;
                let out = run_cli_ok(
                    &cli_args!(
                        "tools" "preset" "add" "--project" proj_arg "--tool" tool_id
                        "--id" BDD_ADDED_PRESET_ID "--name" "Alu 6061 CLI Finish"
                        "--material-id" "aluminum-6061-t6" "--derive"
                        "--sfm" "200" "--chipload" "0.028" "--stepdown" "1.5" "--stepover" "2.0"
                        "--optimal-load" "1.2" "--coolant" "mist"
                    ),
                    "tools preset add (project)",
                )?;
                let reloaded = reload_project(&proj_path, "tools preset add")?;
                let present = reloaded
                    .tools
                    .iter()
                    .find(|t| t.id.0 == tool_id)
                    .is_some_and(|t| t.presets.iter().any(|p| p.id == BDD_ADDED_PRESET_ID));
                Ok(CliPresetMutationObs {
                    scope,
                    exit_code: out.exit_code,
                    stdout: out.stdout,
                    preset_id: BDD_ADDED_PRESET_ID.to_string(),
                    present_after: present,
                })
            }
            CliPresetLibraryScope::Global => {
                seed_global_tool_if_needed(&cfg_arg, false)?;
                let out = run_cli_ok(
                    &cli_args!(
                        "tools" "preset" "add" "--config-dir" cfg_arg "--tool" BDD_PRESET_TOOL_ID
                        "--id" BDD_ADDED_PRESET_ID "--name" "Brass CLI Manual"
                        "--material" "Brass C360" "--rpm" "14000" "--feed" "950"
                        "--stepdown" "1.2" "--stepover" "2.2" "--coolant" "air-blast"
                    ),
                    "tools preset add (global)",
                )?;
                let present = check_global_preset_present(&cfg_arg, BDD_ADDED_PRESET_ID)?;
                Ok(CliPresetMutationObs {
                    scope,
                    exit_code: out.exit_code,
                    stdout: out.stdout,
                    preset_id: BDD_ADDED_PRESET_ID.to_string(),
                    present_after: present,
                })
            }
        }
    }

    pub(super) fn cli_run_preset_delete_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        scope: CliPresetLibraryScope,
    ) -> Result<CliPresetMutationObs, StepError> {
        let (_dir, proj_path, proj_arg, cfg_arg) = self.stage_project_with_cfg(
            "bdd_cli_preset_del",
            env.project,
            env.model_bytes,
            env.extra_model_files,
        )?;
        match scope {
            CliPresetLibraryScope::Project => {
                let tool_id = env
                    .project
                    .tools
                    .first()
                    .map(|t| t.id.0.clone())
                    .ok_or_else(|| StepError::MissingState("project tool".into()))?;
                let out = run_cli_ok(
                    &cli_args!(
                        "tools" "preset" "delete" "--project" proj_arg
                        "--tool" tool_id "--preset" BDD_REMOVABLE_PRESET_ID
                    ),
                    "tools preset delete (project)",
                )?;
                let reloaded = reload_project(&proj_path, "tools preset delete")?;
                let present = reloaded
                    .tools
                    .iter()
                    .find(|t| t.id.0 == tool_id)
                    .is_some_and(|t| t.presets.iter().any(|p| p.id == BDD_REMOVABLE_PRESET_ID));
                Ok(CliPresetMutationObs {
                    scope,
                    exit_code: out.exit_code,
                    stdout: out.stdout,
                    preset_id: BDD_REMOVABLE_PRESET_ID.to_string(),
                    present_after: present,
                })
            }
            CliPresetLibraryScope::Global => {
                seed_global_tool_if_needed(&cfg_arg, true)?;
                let out = run_cli_ok(
                    &cli_args!(
                        "tools" "preset" "delete" "--config-dir" cfg_arg
                        "--tool" BDD_PRESET_TOOL_ID "--preset" BDD_REMOVABLE_PRESET_ID
                    ),
                    "tools preset delete (global)",
                )?;
                let present = check_global_preset_present(&cfg_arg, BDD_REMOVABLE_PRESET_ID)?;
                Ok(CliPresetMutationObs {
                    scope,
                    exit_code: out.exit_code,
                    stdout: out.stdout,
                    preset_id: BDD_REMOVABLE_PRESET_ID.to_string(),
                    present_after: present,
                })
            }
        }
    }

    pub(super) fn cli_probe_invalid_preset_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        fault: CliInvalidPresetFault,
    ) -> Result<CliPresetFaultObs, StepError> {
        let (_dir, _proj_path, proj_arg) = self.stage_project(
            "bdd_cli_preset_fault",
            env.project,
            env.model_bytes,
            env.extra_model_files,
        )?;
        let tool_id = env
            .project
            .tools
            .first()
            .map(|t| t.id.0.clone())
            .ok_or_else(|| StepError::MissingState("project tool".into()))?;
        let args = match fault {
            CliInvalidPresetFault::MissingMaterial => cli_args!(
                "tools" "preset" "add" "--project" proj_arg "--tool" tool_id "--name" "No Mat"
            ),
            CliInvalidPresetFault::InvalidFeedOrSpeed => cli_args!(
                "tools" "preset" "add" "--project" proj_arg "--tool" tool_id
                "--name" "Zero Feed" "--material" "Aluminum" "--rpm" "12000" "--feed" "0"
            ),
            CliInvalidPresetFault::UnknownPresetId => cli_args!(
                "tools" "preset" "delete" "--project" proj_arg "--tool" tool_id
                "--preset" "no_such_preset_999"
            ),
        };
        let out = run_cli(&args);
        Ok(CliPresetFaultObs {
            fault,
            exit_code: out.exit_code,
            stderr: out.stderr,
            stdout: out.stdout,
        })
    }

    pub(super) fn cli_set_op_suppressed_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        suppressed: bool,
    ) -> Result<CliOpSuppressedObs, StepError> {
        let (_dir, proj_path, proj_arg) = self.stage_project(
            "bdd_cli_op_suppress",
            env.project,
            env.model_bytes,
            env.extra_model_files,
        )?;
        let op_id = env
            .project
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .map(|o| o.id.clone())
            .ok_or_else(|| StepError::MissingState("primary operation".into()))?;
        let subcmd = if suppressed { "suppress" } else { "unsuppress" };
        let out = run_cli_ok(
            &cli_args!("op" subcmd proj_arg "--op" op_id),
            "op suppress/unsuppress (human)",
        )?;
        let reloaded = reload_project(&proj_path, "op suppress/unsuppress")?;
        let persisted_suppressed = reloaded
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .is_some_and(|o| o.suppressed);
        Ok(CliOpSuppressedObs {
            exit_code: out.exit_code,
            stdout: out.stdout,
            persisted_suppressed,
        })
    }

    pub(super) fn cli_edit_op_flag_group_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        flag_group: CliOpEditFlagKind,
    ) -> Result<CliOpEditFlagsObs, StepError> {
        let (_dir, proj_path, proj_arg) = self.stage_project(
            "bdd_cli_op_edit_flags",
            env.project,
            env.model_bytes,
            env.extra_model_files,
        )?;
        let op_id = env
            .project
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .map(|o| o.id.clone())
            .ok_or_else(|| StepError::MissingState("primary operation".into()))?;
        let args = match flag_group {
            CliOpEditFlagKind::RestSource => cli_args!(
                "op" "edit" proj_arg "--op" op_id
                "--rest-mode" "prev-tool" "--rest-prev-dia" "12.0" "--rest-prev-stock" "0.4"
            ),
            CliOpEditFlagKind::MachiningBoundary => cli_args!(
                "op" "edit" proj_arg "--op" op_id
                "--boundary-mode" "silhouette" "--tool-containment" "inside" "--boundary-offset" "0.5"
            ),
            CliOpEditFlagKind::FeedOptimization => cli_args!(
                "op" "edit" proj_arg "--op" op_id
                "--feed-opt" "true" "--feed-opt-min-frac" "0.45" "--feed-opt-chip-thinning" "true"
            ),
        };
        let out = run_cli_ok(&args, "op edit flag group")?;
        let reloaded = reload_project(&proj_path, "op edit flag group")?;
        let op = reloaded
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .ok_or_else(|| StepError::Execution("op missing after op edit".into()))?;
        let (rest_is_prev_tool, rest_prev_dia_mm) = match &op.passes.rest_machining.mode {
            RestMachiningMode::FromPreviousTool {
                prev_tool_diameter, ..
            } => (true, Some(prev_tool_diameter.value_mm)),
            _ => (false, None),
        };
        Ok(CliOpEditFlagsObs {
            flag_group,
            exit_code: out.exit_code,
            rest_is_prev_tool,
            rest_prev_dia_mm,
            boundary_is_silhouette: op
                .machining_boundary()
                .is_some_and(|b| b.boundary_mode == MachiningBoundaryMode::ModelSilhouette),
            containment_is_inside: op
                .machining_boundary()
                .is_some_and(|b| b.tool_containment == ToolContainmentMode::ToolInsideBoundary),
            feed_opt_enabled: op.passes.feed_optimization.enabled,
            feed_opt_chip_thinning: op.passes.feed_optimization.chip_thinning_boost,
        })
    }

    pub(super) fn cli_inspect_expand_mode_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        mode: CliInspectExpandMode,
    ) -> Result<CliInspectExpandObs, StepError> {
        let (dir, _proj_path, _proj_arg) = self.stage_project(
            "bdd_cli_inspect_expand",
            env.project,
            env.model_bytes,
            env.extra_model_files,
        )?;
        let step_rel = env
            .project
            .primary_part_model()
            .map(|m| m.path.clone())
            .filter(|p| !p.trim().is_empty())
            .unwrap_or_else(|| "part.step".to_string());
        let step_arg = dir.join(step_rel).to_string_lossy().into_owned();
        let mode_slug = mode.as_str().replace('-', "_");
        let expand_spec = format!("{mode_slug}:0");
        let human_out = run_cli_ok(
            &cli_args!("inspect" step_arg "--topology" "--expand" expand_spec),
            "inspect --topology --expand (human)",
        )?;
        let json_val: Value = run_cli_json(
            &cli_args!("inspect" step_arg "--topology" "--expand" expand_spec "--json"),
            "inspect --topology --expand --json",
        )?;
        Ok(CliInspectExpandObs {
            mode,
            exit_code: human_out.exit_code,
            expand_mode_slug: json_val["expand_mode"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            has_topology_expansion: json_val["topology_expansion"].is_object(),
            stdout: human_out.stdout,
        })
    }

    pub(super) fn cli_add_specialty_cutter_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        cutter: CliSpecialtyCutterKind,
    ) -> Result<CliSpecialtyCutterObs, StepError> {
        let (_dir, proj_path, proj_arg) = self.stage_project(
            "bdd_cli_specialty_cutter",
            env.project,
            env.model_bytes,
            env.extra_model_files,
        )?;
        let args = specialty_cutter_args(&proj_arg, cutter);
        let out = run_cli_ok(&args, "tools add specialty cutter")?;
        let reloaded = reload_project(&proj_path, "tools add specialty cutter")?;
        let expected_id = format!("spec_{}", cutter.as_str().replace('-', "_"));
        let tool = reloaded
            .tools
            .iter()
            .find(|t| t.id.0 == expected_id)
            .ok_or_else(|| {
                StepError::Execution(format!(
                    "specialty cutter '{expected_id}' missing on reload"
                ))
            })?;
        Ok(CliSpecialtyCutterObs {
            cutter,
            exit_code: out.exit_code,
            added_tool_id: tool.id.0.clone(),
            cutting_diameter_mm: tool.geometry.cutting_diameter_mm(),
            geometry_kind_matches: cutter_geometry_matches(&tool.geometry, cutter),
        })
    }

    pub(super) fn cli_edit_machine_from_file_impl(
        &mut self,
        max_rpm: f64,
    ) -> Result<CliMachineEditObs, StepError> {
        let (dir, _cfg_dir, cfg_arg) = self.alloc_config_dir("bdd_cli_machine_edit_file")?;
        let custom_id = "bdd_shop_mill";
        let export_path = dir
            .join("seed_machine.machine.toml")
            .to_string_lossy()
            .into_owned();
        let _ = run_cli_ok(
            &cli_args!("machines" "clone" "generic" custom_id "--config-dir" cfg_arg),
            "machines clone",
        )?;
        let _ = run_cli_ok(
            &cli_args!("machines" "export" "milo-1.5" "-o" export_path "--config-dir" cfg_arg),
            "machines export",
        )?;
        let max_rpm_str = format!("{max_rpm:.0}");
        let edit_out = run_cli_ok(
            &cli_args!(
                "machines" "edit" custom_id "--from-file" export_path
                "--name" "Shop Custom Mill" "--manufacturer" "ShopWorks"
                "--travel-x" "340" "--travel-y" "240" "--travel-z" "120"
                "--min-rpm" "6000" "--max-rpm" max_rpm_str "--power-watts" "1500"
                "--max-rapid-xy" "5000" "--max-rapid-z" "2500"
                "--max-cut-xy" "3200" "--max-cut-z" "1500" "--accel" "650"
                "--default-post" "linuxcnc" "--config-dir" cfg_arg
            ),
            "machines edit --from-file",
        )?;
        let inspected: Value = run_cli_json(
            &cli_args!("machines" "inspect" custom_id "--config-dir" cfg_arg "--json"),
            "machines inspect --json",
        )?;
        Ok(CliMachineEditObs {
            exit_code: edit_out.exit_code,
            machine_id: custom_id.to_string(),
            expected_max_rpm: max_rpm,
            observed_max_rpm: inspected["spindle"]["max_rpm"].as_f64().unwrap_or(0.0),
            observed_travel_x_mm: inspected["travel_mm"]["x_mm"].as_f64().unwrap_or(0.0),
            observed_accel_mm_s2: inspected["kinematics"]["accel_mm_s2"]
                .as_f64()
                .unwrap_or(0.0),
        })
    }

    pub(super) fn cli_edit_post_from_file_impl(
        &mut self,
        max_line_length: usize,
    ) -> Result<CliPostEditObs, StepError> {
        let (dir, _cfg_dir, cfg_arg) = self.alloc_config_dir("bdd_cli_post_edit_file")?;
        let custom_id = "bdd_shop_post";
        let export_path = dir
            .join("seed_post.post.toml")
            .to_string_lossy()
            .into_owned();
        let _ = run_cli_ok(
            &cli_args!("posts" "clone" "grbl" custom_id "--config-dir" cfg_arg),
            "posts clone",
        )?;
        let _ = run_cli_ok(
            &cli_args!("posts" "export" "linuxcnc" "-o" export_path "--config-dir" cfg_arg),
            "posts export",
        )?;
        let max_len_str = max_line_length.to_string();
        let edit_out = run_cli_ok(
            &cli_args!(
                "posts" "edit" custom_id "--from-file" export_path
                "--name" "Shop Custom Post" "--description" "Edited via CLI file override"
                "--extension" "nc" "--units" "mm" "--coord-decimals" "3" "--feed-decimals" "1"
                "--comment-style" "semicolon" "--arc-mode" "radius"
                "--tool-change-mode" "m6" "--expand-drill-cycles" "true"
                "--rapid-rate" "4500" "--accel" "500" "--tool-change-time" "12"
                "--max-line-length" max_len_str "--config-dir" cfg_arg
            ),
            "posts edit --from-file",
        )?;
        let inspected: Value = run_cli_json(
            &cli_args!("posts" "inspect" custom_id "--config-dir" cfg_arg "--json"),
            "posts inspect --json",
        )?;
        Ok(CliPostEditObs {
            exit_code: edit_out.exit_code,
            post_id: custom_id.to_string(),
            expand_drill_cycles: inspected["expand_drill_cycles"].as_bool().unwrap_or(false),
            expected_max_line_length: max_line_length,
            observed_max_line_length: inspected["max_line_length"]
                .as_u64()
                .and_then(|v| usize::try_from(v).ok()),
        })
    }

    pub(super) fn cli_run_workholding_flag_option_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        option: CliWorkholdingFlagOption,
    ) -> Result<CliWorkholdingFlagObs, StepError> {
        let (_dir, proj_path, proj_arg) = self.stage_project(
            "bdd_cli_wh_flag",
            env.project,
            env.model_bytes,
            env.extra_model_files,
        )?;
        let args = match option {
            CliWorkholdingFlagOption::NoBasePlate => cli_args!(
                "workholding" "add-rotary" proj_arg "--setup" "0"
                "--preset" "carvera-air" "--no-base-plate" "--no-tailstock"
            ),
            CliWorkholdingFlagOption::NoSpoilboard => cli_args!(
                "workholding" "flip-jig" proj_arg "--setup" "0" "--axis" "x" "--no-spoilboard"
            ),
            CliWorkholdingFlagOption::JawThickness => cli_args!(
                "workholding" "add-vise" proj_arg "--setup" "0"
                "--preset" "generic" "--jaw-thickness" "22.5" "--jaw-width" "95" "--no-body"
            ),
            CliWorkholdingFlagOption::ChuckEnd => cli_args!(
                "workholding" "add-rotary" proj_arg "--setup" "0"
                "--preset" "carvera-air" "--chuck-end" "positive" "--base-plate"
            ),
        };
        let out = run_cli_ok(&args, "workholding flag option")?;
        let reloaded = reload_project(&proj_path, "workholding flag option")?;
        let first_fix = reloaded.setups.first().and_then(|s| s.fixtures.last());
        let (rotary_has_base_plate, rotary_chuck_end_positive, vise_jaw_thickness_mm) =
            match first_fix.map(|f| &f.kind) {
                Some(FixtureKind::RotaryModule(rot)) => (
                    Some(rot.include_base_plate),
                    Some(rot.chuck_end_positive),
                    None,
                ),
                Some(FixtureKind::ViseJaws { jaw_thickness, .. }) => {
                    (None, None, Some(jaw_thickness.value_mm))
                }
                _ => (None, None, None),
            };
        Ok(CliWorkholdingFlagObs {
            option,
            exit_code: out.exit_code,
            rotary_has_base_plate,
            rotary_chuck_end_positive,
            setup_count_after_flip: Some(reloaded.setups.len()),
            vise_jaw_thickness_mm,
        })
    }

    pub(super) fn cli_clear_keepout_geometry_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
    ) -> Result<CliKeepoutFlagObs, StepError> {
        let (_dir, proj_path, proj_arg) = self.stage_project(
            "bdd_cli_keepout_clear",
            env.project,
            env.model_bytes,
            env.extra_model_files,
        )?;
        let ko_id = env
            .project
            .avoid_regions
            .first()
            .map(|r| r.id.clone())
            .ok_or_else(|| StepError::MissingState("shared keep-out region".into()))?;
        let out = run_cli_ok(
            &cli_args!("keepout" "edit" proj_arg "--id" ko_id "--clear-geometry"),
            "keepout edit --clear-geometry",
        )?;
        let reloaded = reload_project(&proj_path, "keepout edit --clear-geometry")?;
        let region = reloaded
            .avoid_regions
            .iter()
            .find(|r| r.id == ko_id)
            .ok_or_else(|| StepError::Execution("keepout missing after edit".into()))?;
        Ok(CliKeepoutFlagObs {
            exit_code: out.exit_code,
            selection_count: region.selections.len(),
            fixture_id_count: region.fixture_ids.len(),
            linked_keepout_count: 0,
        })
    }

    pub(super) fn cli_unlink_keepout_setup_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
    ) -> Result<CliKeepoutFlagObs, StepError> {
        let (_dir, proj_path, proj_arg) = self.stage_project(
            "bdd_cli_keepout_unlink",
            env.project,
            env.model_bytes,
            env.extra_model_files,
        )?;
        let ko_id = env
            .project
            .avoid_regions
            .first()
            .map(|r| r.id.clone())
            .ok_or_else(|| StepError::MissingState("shared keep-out region".into()))?;
        let out = run_cli_ok(
            &cli_args!("keepout" "apply-to-setup" proj_arg "--setup" "0" "--id" ko_id "--unlink"),
            "keepout apply-to-setup --unlink",
        )?;
        let reloaded = reload_project(&proj_path, "keepout apply-to-setup --unlink")?;
        let linked = reloaded
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .map(|o| o.avoid.shared_region_ids.len())
            .unwrap_or(0);
        Ok(CliKeepoutFlagObs {
            exit_code: out.exit_code,
            selection_count: 0,
            fixture_id_count: 0,
            linked_keepout_count: linked,
        })
    }

    pub(super) fn cli_author_sketch_option_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        option: CliSketchCreationOption,
    ) -> Result<CliSketchOptionObs, StepError> {
        let (dir, proj_path, proj_arg) = self.stage_project(
            "bdd_cli_sketch_opt",
            env.project,
            env.model_bytes,
            env.extra_model_files,
        )?;
        let (label, args) = match option {
            CliSketchCreationOption::FaceAnchor => {
                let step_rel = env
                    .project
                    .primary_part_model()
                    .map(|m| m.path.clone())
                    .unwrap_or_else(|| "part.step".to_string());
                let step_arg = dir.join(step_rel).to_string_lossy().into_owned();
                let ent: Value = run_cli_json(
                    &cli_args!("measure" step_arg "--entities" "--json"),
                    "measure --entities --json",
                )?;
                let face_id = ent["faces"]
                    .as_array()
                    .and_then(|arr| arr.iter().find(|f| f["kind"].as_str() == Some("plane")))
                    .and_then(|f| f["face_id"].as_u64())
                    .ok_or_else(|| {
                        StepError::Execution("no planar face for sketch create".into())
                    })?;
                let face_str = face_id.to_string();
                (
                    "sketch create --anchor planar-face",
                    cli_args!(
                        "sketch" "create" proj_arg "--name" "Face Sketch CLI" "--setup" "0"
                        "--anchor" "planar-face" "--face" face_str
                        "--origin-mode" "setup-wcs-projected" "--clock-deg" "15"
                    ),
                )
            }
            CliSketchCreationOption::Polyline => {
                let _ = run_cli_ok(
                    &cli_args!("sketch" "create" proj_arg "--name" "Polyline Sketch" "--id" "sk_poly" "--setup" "0"),
                    "sketch create for polyline",
                )?;
                (
                    "sketch add-polyline",
                    cli_args!(
                        "sketch" "add-polyline" proj_arg "--sketch" "sk_poly"
                        "--name" "Closed Polyline" "--points" "0,0;30,0;30,20;0,20"
                        "--closed" "--translate-x" "2" "--translate-y" "3" "--scale" "1.0"
                    ),
                )
            }
            CliSketchCreationOption::Text => {
                let _ = run_cli_ok(
                    &cli_args!("sketch" "create" proj_arg "--name" "Text Sketch" "--id" "sk_text" "--setup" "0"),
                    "sketch create for text",
                )?;
                (
                    "sketch add-text",
                    cli_args!(
                        "sketch" "add-text" proj_arg "--sketch" "sk_text"
                        "--name" "Engraved Label" "--text" "CHIP" "--font" "hershey-simplex"
                        "--height" "10" "--h-align" "center" "--v-align" "middle"
                    ),
                )
            }
            CliSketchCreationOption::EditFaceAnchor => {
                let _ = run_cli_ok(
                    &cli_args!("sketch" "create" proj_arg "--name" "Editable Sketch" "--id" "sk_edit" "--setup" "0"),
                    "sketch create for edit",
                )?;
                (
                    "sketch edit --anchor planar-face",
                    cli_args!(
                        "sketch" "edit" proj_arg "--sketch" "sk_edit"
                        "--name" "Rebound Face Sketch" "--visible" "false" "--cut-depth" "4.5"
                        "--anchor" "planar-face" "--face" "0"
                        "--origin-mode" "setup-wcs-projected" "--clock-deg" "30"
                    ),
                )
            }
        };
        let exit_code = run_cli_ok(&args, label)?.exit_code;
        let reloaded = reload_project(&proj_path, "cli sketch option")?;
        let sk = reloaded
            .sketches
            .last()
            .ok_or_else(|| StepError::Execution("authored sketch missing on reload".into()))?;
        let (has_planar_face_anchor, is_wcs_projected_origin) = match &sk.anchor {
            SketchAnchor::PlanarFace { origin_mode, .. } => (
                true,
                *origin_mode == FaceSketchOriginMode::SetupWcsProjected,
            ),
            SketchAnchor::SetupXy { .. } => (false, false),
        };
        let has_polyline_entity = sk
            .entities
            .iter()
            .any(|e| matches!(e.entity, SketchEntity::Polyline { .. }));
        let has_text_entity = sk
            .entities
            .iter()
            .any(|e| matches!(e.entity, SketchEntity::Text(_)));
        let region_or_stroke_count = sk.regions.len()
            + sk.entities
                .iter()
                .map(|e| e.entity.to_arc_polylines(None).len())
                .sum::<usize>();
        Ok(CliSketchOptionObs {
            option,
            exit_code,
            has_planar_face_anchor,
            is_wcs_projected_origin,
            has_polyline_entity,
            has_text_entity,
            region_or_stroke_count,
        })
    }

    pub(super) fn cli_edit_specialty_cutter_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
        cutter: CliSpecialtyEditKind,
    ) -> Result<CliSpecialtyEditObs, StepError> {
        let (_dir, proj_path, proj_arg) = self.stage_project(
            "bdd_cli_edit_specialty",
            env.project,
            env.model_bytes,
            env.extra_model_files,
        )?;
        let tool_id = env
            .project
            .tools
            .last()
            .map(|t| t.id.0.clone())
            .ok_or_else(|| StepError::MissingState("specialty tool for CLI edit".into()))?;
        let args = match cutter {
            CliSpecialtyEditKind::Ball => cli_args!(
                "tools" "edit" tool_id "--project" proj_arg
                "--diameter" "6.5" "--flutes" "4" "--flute-length" "20"
                "--overall-length" "56" "--shank-diameter" "6.5" "--stickout" "24"
            ),
            CliSpecialtyEditKind::BullNose => cli_args!(
                "tools" "edit" tool_id "--project" proj_arg
                "--diameter" "8.5" "--corner-radius" "1.2" "--flutes" "4"
                "--flute-length" "22" "--overall-length" "60" "--stickout" "26"
            ),
            CliSpecialtyEditKind::Chamfer => cli_args!(
                "tools" "edit" tool_id "--project" proj_arg
                "--diameter" "10.5" "--tip-diameter" "1.2" "--included-angle" "90"
                "--flutes" "4" "--flute-length" "12" "--overall-length" "54"
            ),
            CliSpecialtyEditKind::TaperedBall => cli_args!(
                "tools" "edit" tool_id "--project" proj_arg
                "--tip-diameter" "1.8" "--taper-angle" "5.5" "--flutes" "4"
                "--flute-length" "26" "--overall-length" "64" "--shank-diameter" "6.0"
            ),
        };
        let out = run_cli_ok(&args, "tools edit specialty cutter")?;
        let reloaded = reload_project(&proj_path, "tools edit specialty cutter")?;
        let updated = reloaded
            .tools
            .iter()
            .find(|t| t.id.0 == tool_id)
            .ok_or_else(|| StepError::Execution("edited specialty tool missing".into()))?;
        Ok(CliSpecialtyEditObs {
            cutter,
            exit_code: out.exit_code,
            updated_diameter_or_tip_mm: updated.geometry.cutting_diameter_mm(),
            updated_flutes: updated.geometry.flutes(),
        })
    }

    pub(super) fn cli_configure_setup_wcs_flags_impl(
        &mut self,
        env: &SurfaceProjectEnv<'_>,
    ) -> Result<CliSetupWcsEditObs, StepError> {
        let (_dir, proj_path, proj_arg) = self.stage_project(
            "bdd_cli_setup_wcs",
            env.project,
            env.model_bytes,
            env.extra_model_files,
        )?;
        let out = run_cli_ok(
            &cli_args!(
                "setup" "set-wcs" proj_arg "--setup" "0"
                "--origin" "selected-feature" "--feature" "edge-mid:0"
                "--flip-z" "--clock-deg" "90" "--offset" "1,2,0" "--slot" "g55"
            ),
            "setup set-wcs (human)",
        )?;
        let reloaded = reload_project(&proj_path, "setup set-wcs")?;
        let setup = reloaded
            .setups
            .first()
            .ok_or_else(|| StepError::Execution("setup missing after set-wcs".into()))?;
        let (flip_z, clock_deg) = match setup.wcs.orientation {
            WcsOrientationMode::ModelOrientation {
                flip_z,
                extra_z_rot_deg,
                ..
            }
            | WcsOrientationMode::SelectZAndX {
                flip_z,
                extra_z_rot_deg,
                ..
            }
            | WcsOrientationMode::SelectXYPlane {
                flip_z,
                extra_z_rot_deg,
                ..
            } => (flip_z, extra_z_rot_deg),
        };
        Ok(CliSetupWcsEditObs {
            exit_code: out.exit_code,
            wcs_slot_label: setup.wcs_slot.label().to_string(),
            flip_z,
            clock_deg,
            stdout: out.stdout,
        })
    }
}
