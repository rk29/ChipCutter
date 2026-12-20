//! Real `chipcutter` CLI driver implementations for command-line automation scenarios.
//!
//! Exercises real user-facing subcommands through `chip_cli::run_from_args(...)` via focused,
//! single-responsibility modules with `<= 5` CLI calls per helper function.

mod operations;
mod pipeline;
mod project_profiles;
mod setup_stock;
mod sketches;
mod tools;
mod workholding;

use std::collections::BTreeMap;

use chip_cad::{CurveKind, SurfaceKind};
use chip_project::ProjectDocument;

use crate::{
    driver::{
        cli::{CliDriver, run_cli},
        remediation_r2_types::{CliR2Action, CliR2Outcome, CliR2RejectBatchOutcome},
    },
    registry::StepError,
};

pub(super) struct CadEntityIds {
    pub top_plane_face: u32,
    pub side_plane_face: u32,
    pub hole_cyl_face: u32,
    pub line_edge: u32,
}

pub(super) fn inspect_cad_entities(
    project: &ProjectDocument,
    dir: &std::path::Path,
) -> Result<CadEntityIds, StepError> {
    let primary = project
        .primary_part_model()
        .ok_or_else(|| StepError::Execution("missing primary part model".to_string()))?;
    let cad = chip_project::load_model_entry_cad_doc_from_project(Some(dir), primary)
        .map_err(|e| StepError::Execution(format!("load primary CAD: {e}")))?;

    let mut top_plane = None;
    let mut side_plane = None;
    let mut hole_cyl = None;
    for f in &cad.faces {
        match f.surface {
            SurfaceKind::Plane { normal, .. } if normal.z > 0.9 && top_plane.is_none() => {
                top_plane = Some(f.id.0);
            }
            SurfaceKind::Plane { normal, .. } if normal.z.abs() < 0.1 && side_plane.is_none() => {
                side_plane = Some(f.id.0);
            }
            SurfaceKind::Cylinder {
                is_internal: true, ..
            } if hole_cyl.is_none() => {
                hole_cyl = Some(f.id.0);
            }
            _ => {}
        }
    }
    let mut line_edge = None;
    for e in &cad.edges {
        if matches!(e.curve, CurveKind::Line { .. }) && line_edge.is_none() {
            line_edge = Some(e.id.0);
        }
    }
    Ok(CadEntityIds {
        top_plane_face: top_plane
            .ok_or_else(|| StepError::Execution("no top plane face".to_string()))?,
        side_plane_face: side_plane.unwrap_or(0),
        hole_cyl_face: hole_cyl.unwrap_or(0),
        line_edge: line_edge.unwrap_or(0),
    })
}

impl CliDriver {
    pub(crate) fn cli_run_r2_action_impl(
        &mut self,
        action: CliR2Action,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliR2Outcome, StepError> {
        match action {
            CliR2Action::SketchCreateAndAuthorPrimitives => Ok(CliR2Outcome::SketchPrimitives(
                self.r2_sketch_create_and_author_primitives(
                    project,
                    model_bytes,
                    extra_model_files,
                )?,
            )),
            CliR2Action::SketchMoveEntity => Ok(CliR2Outcome::SketchEdit(
                self.r2_sketch_move_entity(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::SketchSetConstruction => Ok(CliR2Outcome::SketchEdit(
                self.r2_sketch_set_construction(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::SketchRemoveEntity => Ok(CliR2Outcome::SketchEdit(
                self.r2_sketch_remove_entity(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::SketchExtractAlignedFeatures => Ok(CliR2Outcome::SketchExtract(
                self.r2_sketch_extract_aligned(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::SketchRejectInvalidParams => Ok(CliR2Outcome::SketchInvalidParams(
                self.r2_sketch_reject_invalid_params(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::SketchRejectMisalignedSideFace => Ok(CliR2Outcome::SketchMisaligned(
                self.r2_sketch_reject_misaligned(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::ToolsProjectAddDovetail => Ok(CliR2Outcome::ToolsProjectEdit(
                self.r2_tools_project_add_dovetail(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::ToolsProjectEditFlat => Ok(CliR2Outcome::ToolsProjectEdit(
                self.r2_tools_project_edit_flat(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::ToolsGlobalSeedFlat => {
                self.r2_tools_global_seed_flat()?;
                Ok(CliR2Outcome::Seeded)
            }
            CliR2Action::ToolsGlobalAdd => {
                Ok(CliR2Outcome::ToolsGlobalCrud(self.r2_tools_global_add()?))
            }
            CliR2Action::ToolsGlobalListPreferred => Ok(CliR2Outcome::ToolsGlobalCrud(
                self.r2_tools_global_list_preferred()?,
            )),
            CliR2Action::ToolsGlobalDuplicate => Ok(CliR2Outcome::ToolsGlobalCrud(
                self.r2_tools_global_duplicate()?,
            )),
            CliR2Action::ToolsGlobalRemove => Ok(CliR2Outcome::ToolsGlobalCrud(
                self.r2_tools_global_remove()?,
            )),
            CliR2Action::ToolsRejectInvalidAndDuplicate => Ok(CliR2Outcome::ToolsRejectInvalid(
                self.r2_tools_reject_invalid_and_dup(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::ToolsPresetAddManual => Ok(CliR2Outcome::PresetsCrud(
                self.r2_tools_preset_add_manual(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::ToolsPresetAddDerived => Ok(CliR2Outcome::PresetsCrud(
                self.r2_tools_preset_add_derived(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::ToolsPresetOverwriteManual => Ok(CliR2Outcome::PresetsCrud(
                self.r2_tools_preset_overwrite_manual(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::ToolsPresetDeleteDerived => Ok(CliR2Outcome::PresetsCrud(
                self.r2_tools_preset_delete_derived(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::ToolsCalcRadialChipThinning => Ok(CliR2Outcome::CalcThinning(
                self.r2_tools_calc_radial_chip_thinning()?,
            )),
            CliR2Action::ToolsCalcRejectInvalidParams => Ok(CliR2Outcome::CalcRejectInvalid(
                self.r2_tools_calc_reject_invalid()?,
            )),
            CliR2Action::ToolsMatchPresetMaterial => Ok(CliR2Outcome::MatchPreset(
                self.r2_tools_match_preset_material(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::ToolsImportFusionLibrary => Ok(CliR2Outcome::FusionImport(
                self.r2_tools_import_fusion_library(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::SetupConfigureStock(mode) => Ok(CliR2Outcome::StockMode(
                self.r2_setup_configure_stock(mode, project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::SetupConfigureWcsPinAndAlign => Ok(CliR2Outcome::WcsPinAlign(
                self.r2_setup_wcs_pin_and_align(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::SetupCarryoverLink => Ok(CliR2Outcome::CarryoverLinkClear(
                self.r2_setup_carryover_link(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::SetupCarryoverClear => Ok(CliR2Outcome::CarryoverLinkClear(
                self.r2_setup_carryover_clear(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::SetupRejectInvalidStockAndWcs => Ok(CliR2Outcome::SetupRejectInvalid(
                self.r2_setup_reject_invalid_stock_wcs(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::SetupEnableIndexedRotary => Ok(CliR2Outcome::RotaryPostBodies(
                self.r2_setup_enable_indexed_rotary(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::SetupDisableRotary => Ok(CliR2Outcome::RotaryPostBodies(
                self.r2_setup_disable_rotary(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::SetupSetPostGrbl => Ok(CliR2Outcome::RotaryPostBodies(
                self.r2_setup_set_post_grbl(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::SetupRestrictTargetBodies => Ok(CliR2Outcome::RotaryPostBodies(
                self.r2_setup_restrict_target_bodies(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::SetupClearTargetBodies => Ok(CliR2Outcome::RotaryPostBodies(
                self.r2_setup_clear_target_bodies(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::TransformAtScope(scope) => Ok(CliR2Outcome::TransformScope(
                self.r2_transform_at_scope(scope, project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::TransformRejectNonRigidSetup => Ok(CliR2Outcome::TransformNonRigidReject(
                self.r2_transform_reject_non_rigid(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::OpAddStrategyFamily(family) => Ok(CliR2Outcome::OpStrategyFamily(
                self.r2_op_add_strategy_family(family, project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::OpEditStrategyFamily(family) => Ok(CliR2Outcome::OpStrategyFamily(
                self.r2_op_edit_strategy_family(family, project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::OpSelectCadAndSketch => Ok(CliR2Outcome::OpSelectBind(
                self.r2_op_select_cad_and_sketch(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::OpSuppressSingle => Ok(CliR2Outcome::OpLifecycle(
                self.r2_op_suppress_single(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::OpDuplicateSingle => Ok(CliR2Outcome::OpLifecycle(
                self.r2_op_duplicate_single(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::OpReorderSingle => Ok(CliR2Outcome::OpLifecycle(
                self.r2_op_reorder_single(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::OpRemoveSingle => Ok(CliR2Outcome::OpLifecycle(
                self.r2_op_remove_single(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::OpRejectInvalidInputs => Ok(CliR2Outcome::OpRejectInvalid(
                self.r2_op_reject_invalid_inputs(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::WorkholdingAddParametricKind(kind) => Ok(
                CliR2Outcome::WorkholdingFixture(self.r2_workholding_add_parametric_kind(
                    kind,
                    project,
                    model_bytes,
                    extra_model_files,
                )?),
            ),
            CliR2Action::WorkholdingRemoveParametricKind(kind) => Ok(
                CliR2Outcome::WorkholdingFixture(self.r2_workholding_remove_parametric_kind(
                    kind,
                    project,
                    model_bytes,
                    extra_model_files,
                )?),
            ),
            CliR2Action::WorkholdingPlatePinAndClamp => Ok(CliR2Outcome::WorkholdingPlate(
                self.r2_workholding_plate_pin_and_clamp(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::WorkholdingRunWizard(wizard) => Ok(CliR2Outcome::WorkholdingWizard(
                self.r2_workholding_run_wizard(wizard, project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::WorkholdingRejectInvalidInputs => {
                Ok(CliR2Outcome::WorkholdingRejectInvalid(
                    self.r2_workholding_reject_invalid(project, model_bytes, extra_model_files)?,
                ))
            }
            CliR2Action::ProjectNewPure2d => Ok(CliR2Outcome::ProjectLifecycle(
                self.r2_project_new_pure_2d()?,
            )),
            CliR2Action::ProjectSetPropertiesMaterial => Ok(CliR2Outcome::ProjectLifecycle(
                self.r2_project_set_properties_material(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::ProjectCanonicalSave => Ok(CliR2Outcome::ProjectLifecycle(
                self.r2_project_canonical_save(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::ProjectMachineSwapDryRun => Ok(CliR2Outcome::MachineSwap(
                self.r2_project_machine_swap_dry_run(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::ProjectMachineSwapApply => Ok(CliR2Outcome::MachineSwap(
                self.r2_project_machine_swap_apply(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::KeepoutAddBox => Ok(CliR2Outcome::KeepoutLifecycle(
                self.r2_keepout_add_box(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::KeepoutEditClearance => Ok(CliR2Outcome::KeepoutLifecycle(
                self.r2_keepout_edit_clearance(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::KeepoutApplyToSetup => Ok(CliR2Outcome::KeepoutLifecycle(
                self.r2_keepout_apply_to_setup(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::KeepoutRemoveBox => Ok(CliR2Outcome::KeepoutLifecycle(
                self.r2_keepout_remove_box(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::ProfileCustomSeedCloned(domain) => {
                self.r2_profile_seed_cloned(domain)?;
                Ok(CliR2Outcome::Seeded)
            }
            CliR2Action::ProfileCustomSeedExported(domain) => {
                self.r2_profile_seed_exported(domain)?;
                Ok(CliR2Outcome::Seeded)
            }
            CliR2Action::ProfileCustomClone(domain) => Ok(CliR2Outcome::ProfileRoundTrip(
                self.r2_profile_custom_clone(domain)?,
            )),
            CliR2Action::ProfileCustomEdit(domain) => Ok(CliR2Outcome::ProfileRoundTrip(
                self.r2_profile_custom_edit(domain)?,
            )),
            CliR2Action::ProfileCustomExport(domain) => Ok(CliR2Outcome::ProfileRoundTrip(
                self.r2_profile_custom_export(domain)?,
            )),
            CliR2Action::ProfileCustomDelete(domain) => Ok(CliR2Outcome::ProfileRoundTrip(
                self.r2_profile_custom_delete(domain)?,
            )),
            CliR2Action::ProfileCustomImport(domain) => Ok(CliR2Outcome::ProfileRoundTrip(
                self.r2_profile_custom_import(domain)?,
            )),
            CliR2Action::ProfileRejectBuiltinEdit(domain) => Ok(
                CliR2Outcome::ProfileBuiltinReject(self.r2_profile_reject_builtin_edit(domain)?),
            ),
            CliR2Action::ProfileRejectBuiltinDelete(domain) => Ok(
                CliR2Outcome::ProfileBuiltinReject(self.r2_profile_reject_builtin_delete(domain)?),
            ),
            CliR2Action::PipelineFilteredGenerateClData => Ok(CliR2Outcome::FilteredGenerateCl(
                self.r2_pipeline_filtered_generate_cl(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::PipelineInspectStepMeshSvg => Ok(CliR2Outcome::InspectFormats(
                self.r2_pipeline_inspect_formats(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::PipelineAdvisorStrictCheck => Ok(CliR2Outcome::AdvisorFix(
                self.r2_pipeline_advisor_strict_check(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::PipelineAdvisorAutoFix => Ok(CliR2Outcome::AdvisorFix(
                self.r2_pipeline_advisor_auto_fix(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::PipelineReachAnalysis => Ok(CliR2Outcome::ReachAnalysis(
                self.r2_pipeline_reach_analysis(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::PipelineVerifyGcodeOptions => Ok(CliR2Outcome::VerifyGcodePositive(
                self.r2_pipeline_verify_gcode_options(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::PipelineVerifyGcodeStrictCrash => Ok(CliR2Outcome::VerifyGcodeCrash(
                self.r2_pipeline_verify_gcode_strict_crash(
                    project,
                    model_bytes,
                    extra_model_files,
                )?,
            )),
            CliR2Action::PipelineValidatePhysicsPass => Ok(CliR2Outcome::ValidatePhysicsPass(
                self.r2_pipeline_validate_physics_pass(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::PipelineValidateRejectMissingTool => Ok(CliR2Outcome::ValidateRejections(
                self.r2_pipeline_validate_reject_missing_tool(
                    project,
                    model_bytes,
                    extra_model_files,
                )?,
            )),
            CliR2Action::PipelineValidateRejectStrictPhysics => Ok(
                CliR2Outcome::ValidateRejections(self.r2_pipeline_validate_reject_strict_physics(
                    project,
                    model_bytes,
                    extra_model_files,
                )?),
            ),
            CliR2Action::PipelineSimulateRayProbesAndFinish => Ok(CliR2Outcome::SimulateMetrology(
                self.r2_pipeline_simulate_metrology(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::PipelineBuildMultiSetupCarryover => Ok(CliR2Outcome::CarryoverBuild(
                self.r2_pipeline_build_carryover(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::PipelineReloadStepInPlace => Ok(CliR2Outcome::ReloadStep(
                self.r2_pipeline_reload_step(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::PipelineBundleSeedPacked => {
                self.r2_pipeline_bundle_seed_packed(project, model_bytes, extra_model_files)?;
                Ok(CliR2Outcome::Seeded)
            }
            CliR2Action::PipelineBundlePack => Ok(CliR2Outcome::BundleRoundTrip(
                self.r2_pipeline_bundle_pack(project, model_bytes, extra_model_files)?,
            )),
            CliR2Action::PipelineBundleUnpack => Ok(CliR2Outcome::BundleRoundTrip(
                self.r2_pipeline_bundle_unpack(project)?,
            )),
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

/// Runs a small batch of invalid CLI invocations and reports how many exited non-zero.
pub(super) fn run_reject_batch(
    cases: &[(&str, &[&str])],
) -> Result<CliR2RejectBatchOutcome, StepError> {
    let mut rejected = 0usize;
    let mut all_msgs = true;
    for (label, argv) in cases {
        let has_msg = expect_cli_err(argv, label)?;
        rejected += 1;
        all_msgs &= has_msg;
    }
    Ok(CliR2RejectBatchOutcome {
        rejected_count: rejected,
        expected_count: cases.len(),
        all_messages_non_empty: all_msgs,
    })
}

/// Checks that captured stdout is non-empty human-readable text (not JSON).
pub(super) fn is_human_text(stdout: &str) -> bool {
    let t = stdout.trim();
    !t.is_empty()
        && !(t.starts_with('{') && t.ends_with('}'))
        && !(t.starts_with('[') && t.ends_with(']'))
}
