//! Focused CLI driver helpers for `workholding` subcommands
//! (`cli_setup_op_workholding_commands.feature`).

use serde_json::Value;

use crate::{
    driver::{
        cli::{
            CliDriver, command_coverage::R2Proj, command_coverage::run_reject_batch,
            reload_project, run_cli_json,
        },
        cli_command_coverage_types::{
            CliR2FixtureKindOutcome, CliR2PlateAssemblyOutcome, CliR2RejectBatchOutcome,
            CliR2WizardOutcome,
        },
    },
    registry::StepError,
    steps::params::{WorkholdingFixtureKind, WorkholdingWizardKind},
};

fn add_parametric_fixture_json(p: &str, kind: WorkholdingFixtureKind) -> Result<Value, StepError> {
    let args: Vec<&str> = match kind {
        WorkholdingFixtureKind::Vise => vec![
            "workholding",
            "add-vise",
            p,
            "--setup",
            "0",
            "--preset",
            "inception-low-profile",
            "--axis",
            "x",
            "--json",
        ],
        WorkholdingFixtureKind::Clamp => vec![
            "workholding",
            "add-clamp",
            p,
            "--setup",
            "0",
            "--x",
            "35",
            "--y",
            "0",
            "--z-ref",
            "stock_top",
            "--json",
        ],
        WorkholdingFixtureKind::Spoilboard => vec![
            "workholding",
            "add-spoilboard",
            p,
            "--setup",
            "0",
            "--z-ref",
            "stock_bottom",
            "--thickness",
            "18",
            "--json",
        ],
        WorkholdingFixtureKind::VBlock => vec![
            "workholding",
            "add-vblock",
            p,
            "--setup",
            "0",
            "--axis",
            "x",
            "--stock-profile",
            "round",
            "--json",
        ],
        WorkholdingFixtureKind::Parallels => vec![
            "workholding",
            "add-parallels",
            p,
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
        WorkholdingFixtureKind::Block123 => vec![
            "workholding",
            "add-block-123",
            p,
            "--setup",
            "0",
            "--standard",
            "metric",
            "--orientation",
            "2-up",
            "--layout",
            "riser-pair",
            "--json",
        ],
        WorkholdingFixtureKind::RotaryModule => vec![
            "workholding",
            "add-rotary",
            p,
            "--setup",
            "0",
            "--preset",
            "carvera-air",
            "--chuck",
            "3-jaw",
            "--axis",
            "x",
            "--json",
        ],
        WorkholdingFixtureKind::StandardPrimitives | WorkholdingFixtureKind::ImportedModel => {
            return Err(StepError::Execution(format!(
                "unsupported CLI parametric fixture kind {kind:?}"
            )));
        }
    };
    run_cli_json(&args, kind.as_str())
}

impl CliDriver {
    pub(super) fn r2_workholding_add_parametric_kind(
        &mut self,
        kind: WorkholdingFixtureKind,
        ctx: &mut R2Proj<'_>,
    ) -> Result<CliR2FixtureKindOutcome, StepError> {
        let (_dir, proj_path, p) = self.stage_r2("bdd_r2_wh_add", ctx)?;

        let j_add = add_parametric_fixture_json(&p, kind)?;
        let fixture_id = j_add["fixture_id"].as_str().unwrap_or_default().to_string();
        let j_list: Value = run_cli_json(
            &["workholding", "list", &p, "--setup", "0", "--json"],
            "workholding list (json)",
        )?;
        let listed_in_setup = j_list["setups"][0]["fixtures"]
            .as_array()
            .is_some_and(|arr| {
                arr.iter()
                    .any(|f| f["id"].as_str() == Some(fixture_id.as_str()))
            });
        *ctx.project = reload_project(&proj_path, "after r2 workholding add")?;
        self.r2_seed_id = Some(fixture_id.clone());

        Ok(CliR2FixtureKindOutcome {
            kind: kind.as_str().to_string(),
            fixture_id,
            listed_in_setup,
            remaining_fixture_count: ctx.project.setups[0].fixtures.len(),
            removed_id: String::new(),
        })
    }

    pub(super) fn r2_workholding_remove_parametric_kind(
        &mut self,
        kind: WorkholdingFixtureKind,
        ctx: &mut R2Proj<'_>,
    ) -> Result<CliR2FixtureKindOutcome, StepError> {
        let (_dir, proj_path, p) = self.stage_r2("bdd_r2_wh_rm", ctx)?;
        let fixture_id = self
            .r2_seed_id
            .clone()
            .or_else(|| ctx.project.setups[0].fixtures.first().map(|f| f.id.clone()))
            .ok_or_else(|| StepError::MissingState("seeded parametric fixture id".to_string()))?;

        let j_rm: Value = run_cli_json(
            &cli_args!("workholding" "remove" p "--setup" "0" "--id" fixture_id "--json"),
            "workholding remove (json)",
        )?;
        let j_list: Value = run_cli_json(
            &["workholding", "list", &p, "--setup", "0", "--json"],
            "workholding list after remove (json)",
        )?;
        let remaining_in_list = j_list["setups"][0]["fixtures"]
            .as_array()
            .map_or(0, Vec::len);
        let after = reload_project(&proj_path, "after r2 workholding remove")?;
        let remaining_fixture_count = remaining_in_list.max(after.setups[0].fixtures.len());
        *ctx.project = after;

        Ok(CliR2FixtureKindOutcome {
            kind: kind.as_str().to_string(),
            fixture_id,
            listed_in_setup: false,
            remaining_fixture_count,
            removed_id: j_rm["removed_id"].as_str().unwrap_or_default().to_string(),
        })
    }

    pub(super) fn r2_workholding_plate_pin_and_clamp(
        &mut self,
        ctx: &mut R2Proj<'_>,
    ) -> Result<CliR2PlateAssemblyOutcome, StepError> {
        let (_dir, proj_path, p) = self.stage_r2("bdd_r2_wh_plate", ctx)?;

        let j_plate: Value = run_cli_json(
            &cli_args!("workholding" "add-plate" p "--setup" "0" "--preset" "smw-20mm" "--pattern" "checkerboard" "--json"),
            "workholding add-plate (json)",
        )?;
        let fixture_id = j_plate["fixture_id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let j_pin: Value = run_cli_json(
            &cli_args!("workholding" "add-pin" p "--setup" "0" "--fixture" fixture_id "--grid" "1,1" "--reference-datum" "--snap" "--json"),
            "workholding add-pin (json)",
        )?;
        let j_clamp: Value = run_cli_json(
            &cli_args!("workholding" "add-plate-clamp" p "--setup" "0" "--fixture" fixture_id "--grid" "2,0" "--yaw" "180" "--snap" "--json"),
            "workholding add-plate-clamp (json)",
        )?;
        *ctx.project = reload_project(&proj_path, "after r2 workholding plate")?;

        Ok(CliR2PlateAssemblyOutcome {
            fixture_id,
            pin_id: j_pin["pin_id"].as_str().unwrap_or_default().to_string(),
            clamp_id: j_clamp["clamp_id"].as_str().unwrap_or_default().to_string(),
        })
    }

    pub(super) fn r2_workholding_run_wizard(
        &mut self,
        wizard: WorkholdingWizardKind,
        ctx: &mut R2Proj<'_>,
    ) -> Result<CliR2WizardOutcome, StepError> {
        let (dir, proj_path, p) = self.stage_r2("bdd_r2_wh_wiz", ctx)?;

        let outcome = match wizard {
            WorkholdingWizardKind::FlipJig => {
                let j: Value = run_cli_json(
                    &cli_args!("workholding" "flip-jig" p "--setup" "0" "--axis" "y" "--count" "4" "--json"),
                    "workholding flip-jig (json)",
                )?;
                CliR2WizardOutcome {
                    wizard: wizard.as_str().to_string(),
                    pin_count: j["pin_count"].as_u64().unwrap_or(0) as usize,
                    ..Default::default()
                }
            }
            WorkholdingWizardKind::FixturePlate => {
                let j: Value = run_cli_json(
                    &cli_args!("workholding" "plate-flip-wizard" p "--setup" "0" "--preset" "smw-20mm" "--flip-axis" "x" "--pin-count" "2" "--clamp-count" "2" "--json"),
                    "workholding plate-flip-wizard (json)",
                )?;
                CliR2WizardOutcome {
                    wizard: wizard.as_str().to_string(),
                    setup2_id: j["setup2_id"].as_str().unwrap_or_default().to_string(),
                    ..Default::default()
                }
            }
            WorkholdingWizardKind::SoftJaw => {
                let stl_dir = dir.join("sj_stl");
                let sd_s = stl_dir.to_string_lossy().into_owned();
                let j: Value = run_cli_json(
                    &cli_args!("workholding" "soft-jaws" p "--setup" "0" "--bolt-pattern" "milo4" "--add-setup" "--export-stl-dir" sd_s "--json"),
                    "workholding soft-jaws (json)",
                )?;
                CliR2WizardOutcome {
                    wizard: wizard.as_str().to_string(),
                    fixed_jaw_triangles: j["fixed_jaw_triangles"].as_u64().unwrap_or(0) as usize,
                    stl_files_exist: stl_dir.join("fixed_jaw.stl").exists()
                        && stl_dir.join("movable_jaw.stl").exists(),
                    ..Default::default()
                }
            }
        };
        *ctx.project = reload_project(&proj_path, "after r2 workholding wizard")?;
        Ok(outcome)
    }

    pub(super) fn r2_workholding_reject_invalid(
        &mut self,
        ctx: &mut R2Proj<'_>,
    ) -> Result<CliR2RejectBatchOutcome, StepError> {
        let (_dir, _proj_path, p) = self.stage_r2("bdd_r2_wh_inv", ctx)?;
        run_reject_batch(&[
            (
                "bad vise preset",
                &["workholding", "add-vise", &p, "--preset", "bogus"],
            ),
            (
                "bad plate preset",
                &["workholding", "add-plate", &p, "--preset", "bogus"],
            ),
            (
                "bad flip-jig count",
                &["workholding", "flip-jig", &p, "--count", "3"],
            ),
            (
                "remove missing fixture",
                &["workholding", "remove", &p, "--id", "no_such_fix"],
            ),
        ])
    }
}
