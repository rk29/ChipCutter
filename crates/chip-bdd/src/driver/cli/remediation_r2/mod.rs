//! Real `chipcutter` CLI driver implementations for Phase 45 Wave 2.5 Remediation `p45-r2`.
//!
//! Exercises real user-facing subcommands through `chip_cli::run_from_args(...)` across:
//! - `sketch_tools`: `sketch`, `tools` (all 10 geometries, global store, presets, calc, match-preset, import-fusion)
//! - `setup_op`: `setup` (`set-stock`, `set-wcs`, `set-rotary`, `set-post`, `set-model-pose`, `set-part-pose`, `set-target-bodies`, `list-parts`), `transform-model`, `op` (all 19 strategies, heights, passes, tabs, rest, feed-opt, rotary, select, lifecycle)
//! - `workholding_project`: `workholding` (vise, clamp, spoilboard, vblock, parallels, block-123, rotary, plate, pin, plate-clamp, flip-jig, plate-flip-wizard, soft-jaws), `project`, `keepout`
//! - `profiles_pipeline`: `posts`, `machines`, `generate`, `inspect`, `measure`, `advisor`, `reach`, `verify-gcode`

mod profiles_pipeline;
mod setup_op;
mod sketch_tools;
mod validate_sim_bundle;
mod workholding_project;

use std::collections::BTreeMap;

use chip_project::ProjectDocument;

use crate::{
    driver::{
        cli::{CliDriver, run_cli},
        remediation_r2_types::{CliR2Action, CliR2Outcome},
    },
    registry::StepError,
};

impl CliDriver {
    pub(crate) fn cli_run_r2_action_impl(
        &mut self,
        action: CliR2Action,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2Outcome, StepError> {
        match action {
            CliR2Action::SketchCreateLayers => Ok(CliR2Outcome::SketchLayers(
                self.r2_sketch_create_layers(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::SketchAddEntities => Ok(CliR2Outcome::SketchEntities(
                self.r2_sketch_add_entities(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::SketchEditInspectExtract => Ok(CliR2Outcome::SketchEditExtract(
                self.r2_sketch_edit_inspect_extract(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::SketchInvalidAndMisaligned => Ok(CliR2Outcome::SketchErrors(
                self.r2_sketch_invalid_and_misaligned(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::ToolsAllGeometriesAndGlobal => Ok(CliR2Outcome::ToolGeometries(
                self.r2_tools_all_geometries(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::ToolsPresetsAuthorAndDelete => Ok(CliR2Outcome::Presets(
                self.r2_tools_presets(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::ToolsCalcMatchAndFusion => Ok(CliR2Outcome::CalcMatchFusion(
                self.r2_tools_calc_match_fusion(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::SetupConfigureStock(mode) => Ok(CliR2Outcome::StockMode(
                self.r2_setup_configure_stock(mode, project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::SetupConfigureWcsAndCarryover => Ok(CliR2Outcome::WcsCarryover(
                self.r2_setup_wcs_carryover(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::SetupRotaryAndTargetBodies => Ok(CliR2Outcome::RotaryBodies(
                self.r2_setup_rotary_bodies(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::TransformAtScope(scope) => Ok(CliR2Outcome::TransformScope(
                self.r2_transform_at_scope(scope, project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::OpAddEditAllStrategies => Ok(CliR2Outcome::OpStrategies(
                self.r2_op_add_edit_strategies(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::OpSelectAndLifecycle => Ok(CliR2Outcome::OpSelectLifecycle(
                self.r2_op_select_lifecycle(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::WorkholdingParametricFixtures => Ok(CliR2Outcome::WorkholdingParametric(
                self.r2_workholding_parametric(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::WorkholdingPlateAndWizards => Ok(CliR2Outcome::WorkholdingPlateWizards(
                self.r2_workholding_plate_wizards(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::ProjectLifecycleAndMachineSwap => Ok(CliR2Outcome::ProjectManage(
                self.r2_project_manage(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::KeepoutAuthorAndApply => Ok(CliR2Outcome::KeepoutManage(
                self.r2_keepout_manage(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::ProfileManage(domain) => Ok(CliR2Outcome::ProfileDomain(
                self.r2_profile_manage(domain, project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::PipelineGenerateAndInspect => Ok(CliR2Outcome::PipelineGenInspect(
                self.r2_pipeline_gen_inspect(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::PipelineAdvisorReachVerify => {
                Ok(CliR2Outcome::PipelineAdvisorReachVerify(
                    self.r2_pipeline_advisor_reach_verify(project, model_bytes, extra_model_files)?,
                ))
            }
            CliR2Action::PipelineValidatePhysics => Ok(CliR2Outcome::ValidatePhysics(
                self.r2_pipeline_validate_physics(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::PipelineSimulateBuildReloadBundle => Ok(
                CliR2Outcome::SimBuildReloadBundle(self.r2_pipeline_sim_build_reload_bundle(
                    project,
                    model_bytes,
                    extra_model_files,
                )?),
            ),
        }
    }
}

/// Runs a CLI command expected to fail (exit code != 0) with a non-empty diagnostic message.
pub(super) fn expect_cli_err(args: &[&str], label: &str) -> Result<bool, StepError> {
    let out = run_cli(args);
    if out.success() {
        return Err(StepError::Assertion(format!(
            "expected CLI command '{label}' to exit non-zero, but it succeeded:\n{}",
            out.stdout
        )));
    }
    let diag = format!("{}{}", out.stderr, out.stdout);
    Ok(!diag.trim().is_empty())
}

/// Checks that captured stdout is non-empty human-readable text (not JSON).
pub(super) fn is_human_text(stdout: &str) -> bool {
    let t = stdout.trim();
    !t.is_empty()
        && !(t.starts_with('{') && t.ends_with('}'))
        && !(t.starts_with('[') && t.ends_with(']'))
}
