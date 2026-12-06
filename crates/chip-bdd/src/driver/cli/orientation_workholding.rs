//! Atomic CLI driver primitives for orientation, stock placement, machine alias lookup,
//! rotary module fixtures, and `.chip.toml` round-trip persistence via real `chipcutter`
//! subcommands (`workholding add-rotary`, `machines inspect`, `setup set-model-pose`,
//! `setup set-stock`, `project save`).

use chip_cad::CadDocument;
use chip_cam::{
    FixtureKind, RotaryChuckKind, RotaryFixturePreset, RotaryJawOrientation, StockTransform,
};
use chip_machines::MachineDefinition;
use chip_project::ProjectDocument;

use crate::{
    driver::{
        DriverModelPoseSpec,
        cli::{
            CliDriver, json_dto::MachineCliJson, reload_project, run_cli_json, run_cli_ok,
            setup_id_at,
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
    #[allow(clippy::too_many_arguments)]
    pub(super) fn add_rotary_module_fixture_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        preset: RotaryFixturePreset,
        chuck_override: Option<RotaryChuckKind>,
        jaw_override: Option<RotaryJawOrientation>,
        include_tailstock: bool,
    ) -> Result<usize, StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_add_rotary", project, model_bytes)?;
        let setup_id = setup_id_at(project, setup_idx)?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let preset_arg = rotary_preset_cli_arg(preset);
        let tail_flag = if include_tailstock {
            "--tailstock"
        } else {
            "--no-tailstock"
        };

        let mut args = vec![
            "workholding",
            "add-rotary",
            &proj_arg,
            "--setup",
            &setup_id,
            "--preset",
            preset_arg,
            tail_flag,
        ];
        if let Some(chuck) = chuck_override {
            args.push("--chuck");
            args.push(rotary_chuck_cli_arg(chuck));
        }
        if let Some(jaws) = jaw_override {
            args.push("--jaws");
            args.push(rotary_jaws_cli_arg(jaws));
        }
        args.push("--json");

        let _ = run_cli_ok(&args, "workholding add-rotary")?;
        let reloaded = reload_project(&proj_path, "after workholding add-rotary")?;
        let f_idx = reloaded.setups[setup_idx]
            .fixtures
            .iter()
            .rposition(|f| matches!(f.kind, FixtureKind::RotaryModule(_)))
            .ok_or_else(|| {
                StepError::Assertion(
                    "CLI add-rotary did not persist RotaryModule fixture".to_string(),
                )
            })?;
        *project = reloaded;
        Ok(f_idx)
    }

    pub(super) fn resolve_machine_profile_impl(
        &mut self,
        id_or_alias: &str,
    ) -> Result<MachineDefinition, StepError> {
        let cfg_dir = self.alloc_workspace("bdd_cli_machine_resolve")?;
        let cfg_arg = cfg_dir.to_string_lossy().into_owned();
        let machine_json: MachineCliJson = run_cli_json(
            &[
                "machines",
                "inspect",
                id_or_alias,
                "--config-dir",
                &cfg_arg,
                "--json",
            ],
            &format!("machines inspect {id_or_alias}"),
        )?;
        Ok(machine_json.machine)
    }

    pub(super) fn set_setup_model_pose_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &DriverModelPoseSpec,
    ) -> Result<(), StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_model_pose", project, model_bytes)?;
        let setup_id = setup_id_at(project, setup_idx)?;
        let proj_arg = proj_path.to_string_lossy().into_owned();

        let mut owned: Vec<String> = vec![
            "setup".to_string(),
            "set-model-pose".to_string(),
            proj_arg,
            "--setup".to_string(),
            setup_id,
        ];
        match spec {
            DriverModelPoseSpec::AxisAngle {
                axis,
                angle_deg,
                translate_mm,
            } => {
                owned.extend([
                    "--rot-axis".to_string(),
                    format!("{},{},{}", axis[0], axis[1], axis[2]),
                    "--rot-angle".to_string(),
                    angle_deg.to_string(),
                    "--move-x".to_string(),
                    translate_mm[0].to_string(),
                    "--move-y".to_string(),
                    translate_mm[1].to_string(),
                    "--move-z".to_string(),
                    translate_mm[2].to_string(),
                ]);
            }
            DriverModelPoseSpec::Euler {
                euler_deg,
                translate_mm,
            } => {
                owned.extend([
                    "--rot-x".to_string(),
                    euler_deg[0].to_string(),
                    "--rot-y".to_string(),
                    euler_deg[1].to_string(),
                    "--rot-z".to_string(),
                    euler_deg[2].to_string(),
                    "--move-x".to_string(),
                    translate_mm[0].to_string(),
                    "--move-y".to_string(),
                    translate_mm[1].to_string(),
                    "--move-z".to_string(),
                    translate_mm[2].to_string(),
                ]);
            }
        }
        owned.push("--json".to_string());
        let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
        let _ = run_cli_ok(&refs, "setup set-model-pose")?;
        *project = reload_project(&proj_path, "after setup set-model-pose")?;
        Ok(())
    }

    pub(super) fn revert_setup_model_pose_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<bool, StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_pose_reset", project, model_bytes)?;
        let setup_id = setup_id_at(project, setup_idx)?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let _ = run_cli_ok(
            &[
                "setup",
                "set-model-pose",
                &proj_arg,
                "--setup",
                &setup_id,
                "--reset",
                "--json",
            ],
            "setup set-model-pose --reset",
        )?;
        *project = reload_project(&proj_path, "after setup set-model-pose --reset")?;
        Ok(true)
    }

    pub(super) fn set_setup_stock_transform_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        transform: StockTransform,
    ) -> Result<(), StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_set_stock", project, model_bytes)?;
        let setup_id = setup_id_at(project, setup_idx)?;
        let proj_arg = proj_path.to_string_lossy().into_owned();
        let [rx, ry, rz] = transform.rotate_deg.map(|v| v.to_string());
        let [mx, my, mz] = transform.translate_mm.map(|v| v.to_string());
        let _ = run_cli_ok(
            &[
                "setup",
                "set-stock",
                &proj_arg,
                "--setup",
                &setup_id,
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
            "setup set-stock",
        )?;
        *project = reload_project(&proj_path, "after setup set-stock")?;
        Ok(())
    }

    pub(super) fn save_and_reload_project_impl(
        &mut self,
        project: &ProjectDocument,
    ) -> Result<ProjectDocument, StepError> {
        let (dir, in_path) =
            self.write_project_and_optional_model("bdd_cli_roundtrip", project, None)?;
        let out_path = dir.join("saved.chip.toml");
        let in_arg = in_path.to_string_lossy();
        let out_arg = out_path.to_string_lossy();
        let _ = run_cli_ok(
            &["project", "save", &in_arg, "-o", &out_arg, "--json"],
            "project save roundtrip",
        )?;
        let _ = run_cli_ok(&["project", "info", &out_arg, "--json"], "project info")?;
        reload_project(&out_path, "saved roundtrip project")
    }
}
