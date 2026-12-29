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
        cli_command_coverage_types::{
            CliCommandCoverageAction, CliCommandCoverageOutcome, CliR2RejectBatchOutcome,
        },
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
        action: CliCommandCoverageAction,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<CliCommandCoverageOutcome, StepError> {
        match action {
            CliCommandCoverageAction::SketchCreateSetupXy => {
                Ok(CliCommandCoverageOutcome::SketchPrimitives(
                    self.r2_sketch_create_setup_xy(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::SketchAuthorPrimitives => {
                Ok(CliCommandCoverageOutcome::SketchPrimitives(
                    self.r2_sketch_author_primitives(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::SketchMoveEntity => {
                Ok(CliCommandCoverageOutcome::SketchEdit(
                    self.r2_sketch_move_entity(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::SketchSetConstruction => {
                Ok(CliCommandCoverageOutcome::SketchEdit(
                    self.r2_sketch_set_construction(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::SketchRemoveEntity => {
                Ok(CliCommandCoverageOutcome::SketchEdit(
                    self.r2_sketch_remove_entity(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::SketchExtractAlignedFeatures => {
                Ok(CliCommandCoverageOutcome::SketchExtract(
                    self.r2_sketch_extract_aligned(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::SketchRejectInvalidParams => {
                Ok(CliCommandCoverageOutcome::SketchInvalidParams(
                    self.r2_sketch_reject_invalid_params(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::SketchRejectMisalignedSideFace => {
                Ok(CliCommandCoverageOutcome::SketchMisaligned(
                    self.r2_sketch_reject_misaligned(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::ToolsProjectAddDovetail => {
                Ok(CliCommandCoverageOutcome::ToolsProjectEdit(
                    self.r2_tools_project_add_dovetail(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::ToolsProjectEditFlat {
                diameter_mm,
                flutes,
            } => Ok(CliCommandCoverageOutcome::ToolsProjectEdit(
                self.r2_tools_project_edit_flat(
                    diameter_mm,
                    flutes,
                    project,
                    model_bytes,
                    extra_model_files,
                )?,
            )),
            CliCommandCoverageAction::ToolsGlobalSeedFlat => {
                self.r2_tools_global_seed_flat()?;
                Ok(CliCommandCoverageOutcome::Seeded)
            }
            CliCommandCoverageAction::ToolsGlobalAdd => Ok(
                CliCommandCoverageOutcome::ToolsGlobalCrud(self.r2_tools_global_add()?),
            ),
            CliCommandCoverageAction::ToolsGlobalListPreferred => Ok(
                CliCommandCoverageOutcome::ToolsGlobalCrud(self.r2_tools_global_list_preferred()?),
            ),
            CliCommandCoverageAction::ToolsGlobalDuplicate => Ok(
                CliCommandCoverageOutcome::ToolsGlobalCrud(self.r2_tools_global_duplicate()?),
            ),
            CliCommandCoverageAction::ToolsGlobalRemove => Ok(
                CliCommandCoverageOutcome::ToolsGlobalCrud(self.r2_tools_global_remove()?),
            ),
            CliCommandCoverageAction::ToolsRejectInvalidAndDuplicate => {
                Ok(CliCommandCoverageOutcome::ToolsRejectInvalid(
                    self.r2_tools_reject_invalid_and_dup(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::ToolsPresetAddManual => {
                Ok(CliCommandCoverageOutcome::PresetsCrud(
                    self.r2_tools_preset_add_manual(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::ToolsPresetAddDerived => {
                Ok(CliCommandCoverageOutcome::PresetsCrud(
                    self.r2_tools_preset_add_derived(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::ToolsPresetOverwriteManual { rpm } => Ok(
                CliCommandCoverageOutcome::PresetsCrud(self.r2_tools_preset_overwrite_manual(
                    rpm,
                    project,
                    model_bytes,
                    extra_model_files,
                )?),
            ),
            CliCommandCoverageAction::ToolsPresetDeleteDerived => {
                Ok(CliCommandCoverageOutcome::PresetsCrud(
                    self.r2_tools_preset_delete_derived(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::ToolsCalcRadialChipThinning => Ok(
                CliCommandCoverageOutcome::CalcThinning(self.r2_tools_calc_radial_chip_thinning()?),
            ),
            CliCommandCoverageAction::ToolsCalcRejectInvalidParams => Ok(
                CliCommandCoverageOutcome::CalcRejectInvalid(self.r2_tools_calc_reject_invalid()?),
            ),
            CliCommandCoverageAction::ToolsMatchPresetMaterial => {
                Ok(CliCommandCoverageOutcome::MatchPreset(
                    self.r2_tools_match_preset_material(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::ToolsImportFusionLibrary => {
                Ok(CliCommandCoverageOutcome::FusionImport(
                    self.r2_tools_import_fusion_library(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::SetupConfigureStock(mode) => {
                Ok(CliCommandCoverageOutcome::StockMode(
                    self.r2_setup_configure_stock(mode, project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::SetupProbeWcsDatumPin => {
                Ok(CliCommandCoverageOutcome::WcsPinAlign(
                    self.r2_setup_probe_wcs_datum_pin(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::SetupAlignWcsToModelFace => {
                Ok(CliCommandCoverageOutcome::WcsPinAlign(
                    self.r2_setup_align_wcs_face(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::SetupCarryoverLink => {
                Ok(CliCommandCoverageOutcome::CarryoverLinkClear(
                    self.r2_setup_carryover_link(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::SetupCarryoverClear => {
                Ok(CliCommandCoverageOutcome::CarryoverLinkClear(
                    self.r2_setup_carryover_clear(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::SetupRejectInvalidStockAndWcs => {
                Ok(CliCommandCoverageOutcome::SetupRejectInvalid(
                    self.r2_setup_reject_invalid_stock_wcs(
                        project,
                        model_bytes,
                        extra_model_files,
                    )?,
                ))
            }
            CliCommandCoverageAction::SetupEnableIndexedRotary => {
                Ok(CliCommandCoverageOutcome::RotaryPostBodies(
                    self.r2_setup_enable_indexed_rotary(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::SetupDisableRotary => {
                Ok(CliCommandCoverageOutcome::RotaryPostBodies(
                    self.r2_setup_disable_rotary(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::SetupSetPostGrbl => {
                Ok(CliCommandCoverageOutcome::RotaryPostBodies(
                    self.r2_setup_set_post_grbl(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::SetupRestrictTargetBodies => {
                Ok(CliCommandCoverageOutcome::RotaryPostBodies(
                    self.r2_setup_restrict_target_bodies(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::SetupClearTargetBodies => {
                Ok(CliCommandCoverageOutcome::RotaryPostBodies(
                    self.r2_setup_clear_target_bodies(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::TransformAtScope(scope) => {
                Ok(CliCommandCoverageOutcome::TransformScope(
                    self.r2_transform_at_scope(scope, project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::TransformRejectNonRigidSetup => {
                Ok(CliCommandCoverageOutcome::TransformNonRigidReject(
                    self.r2_transform_reject_non_rigid(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::OpAddStrategyFamily(family) => Ok(
                CliCommandCoverageOutcome::OpStrategyFamily(self.r2_op_add_strategy_family(
                    family,
                    project,
                    model_bytes,
                    extra_model_files,
                )?),
            ),
            CliCommandCoverageAction::OpEditStrategyFamily(family) => Ok(
                CliCommandCoverageOutcome::OpStrategyFamily(self.r2_op_edit_strategy_family(
                    family,
                    project,
                    model_bytes,
                    extra_model_files,
                )?),
            ),
            CliCommandCoverageAction::OpSelectCadAndSketch => {
                Ok(CliCommandCoverageOutcome::OpSelectBind(
                    self.r2_op_select_cad_and_sketch(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::OpSuppressSingle => {
                Ok(CliCommandCoverageOutcome::OpLifecycle(
                    self.r2_op_suppress_single(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::OpDuplicateSingle => {
                Ok(CliCommandCoverageOutcome::OpLifecycle(
                    self.r2_op_duplicate_single(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::OpReorderSingle => {
                Ok(CliCommandCoverageOutcome::OpLifecycle(
                    self.r2_op_reorder_single(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::OpRemoveSingle => Ok(CliCommandCoverageOutcome::OpLifecycle(
                self.r2_op_remove_single(project, model_bytes, extra_model_files)?,
            )),
            CliCommandCoverageAction::OpRejectInvalidInputs => {
                Ok(CliCommandCoverageOutcome::OpRejectInvalid(
                    self.r2_op_reject_invalid_inputs(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::WorkholdingAddParametricKind(kind) => {
                Ok(CliCommandCoverageOutcome::WorkholdingFixture(
                    self.r2_workholding_add_parametric_kind(
                        kind,
                        project,
                        model_bytes,
                        extra_model_files,
                    )?,
                ))
            }
            CliCommandCoverageAction::WorkholdingRemoveParametricKind(kind) => {
                Ok(CliCommandCoverageOutcome::WorkholdingFixture(
                    self.r2_workholding_remove_parametric_kind(
                        kind,
                        project,
                        model_bytes,
                        extra_model_files,
                    )?,
                ))
            }
            CliCommandCoverageAction::WorkholdingPlatePinAndClamp => {
                Ok(CliCommandCoverageOutcome::WorkholdingPlate(
                    self.r2_workholding_plate_pin_and_clamp(
                        project,
                        model_bytes,
                        extra_model_files,
                    )?,
                ))
            }
            CliCommandCoverageAction::WorkholdingRunWizard(wizard) => Ok(
                CliCommandCoverageOutcome::WorkholdingWizard(self.r2_workholding_run_wizard(
                    wizard,
                    project,
                    model_bytes,
                    extra_model_files,
                )?),
            ),
            CliCommandCoverageAction::WorkholdingRejectInvalidInputs => {
                Ok(CliCommandCoverageOutcome::WorkholdingRejectInvalid(
                    self.r2_workholding_reject_invalid(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::ProjectNewPure2d => Ok(
                CliCommandCoverageOutcome::ProjectLifecycle(self.r2_project_new_pure_2d()?),
            ),
            CliCommandCoverageAction::ProjectSetPropertiesMaterial => {
                Ok(CliCommandCoverageOutcome::ProjectLifecycle(
                    self.r2_project_set_properties_material(
                        project,
                        model_bytes,
                        extra_model_files,
                    )?,
                ))
            }
            CliCommandCoverageAction::ProjectCanonicalSave => {
                Ok(CliCommandCoverageOutcome::ProjectLifecycle(
                    self.r2_project_canonical_save(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::ProjectMachineSwapDryRun => {
                Ok(CliCommandCoverageOutcome::MachineSwap(
                    self.r2_project_machine_swap_dry_run(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::ProjectMachineSwapApply => {
                Ok(CliCommandCoverageOutcome::MachineSwap(
                    self.r2_project_machine_swap_apply(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::KeepoutAddBox => {
                Ok(CliCommandCoverageOutcome::KeepoutLifecycle(
                    self.r2_keepout_add_box(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::KeepoutEditClearance {
                radial_clearance_mm,
            } => Ok(CliCommandCoverageOutcome::KeepoutLifecycle(
                self.r2_keepout_edit_clearance(
                    radial_clearance_mm,
                    project,
                    model_bytes,
                    extra_model_files,
                )?,
            )),
            CliCommandCoverageAction::KeepoutApplyToSetup => {
                Ok(CliCommandCoverageOutcome::KeepoutLifecycle(
                    self.r2_keepout_apply_to_setup(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::KeepoutRemoveBox => {
                Ok(CliCommandCoverageOutcome::KeepoutLifecycle(
                    self.r2_keepout_remove_box(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::ProfileCustomSeedCloned(domain) => {
                self.r2_profile_seed_cloned(domain)?;
                Ok(CliCommandCoverageOutcome::Seeded)
            }
            CliCommandCoverageAction::ProfileCustomSeedExported(domain) => {
                self.r2_profile_seed_exported(domain)?;
                Ok(CliCommandCoverageOutcome::Seeded)
            }
            CliCommandCoverageAction::ProfileCustomClone(domain) => Ok(
                CliCommandCoverageOutcome::ProfileRoundTrip(self.r2_profile_custom_clone(domain)?),
            ),
            CliCommandCoverageAction::ProfileCustomEdit(domain) => Ok(
                CliCommandCoverageOutcome::ProfileRoundTrip(self.r2_profile_custom_edit(domain)?),
            ),
            CliCommandCoverageAction::ProfileCustomExport(domain) => Ok(
                CliCommandCoverageOutcome::ProfileRoundTrip(self.r2_profile_custom_export(domain)?),
            ),
            CliCommandCoverageAction::ProfileCustomDelete(domain) => Ok(
                CliCommandCoverageOutcome::ProfileRoundTrip(self.r2_profile_custom_delete(domain)?),
            ),
            CliCommandCoverageAction::ProfileCustomImport(domain) => Ok(
                CliCommandCoverageOutcome::ProfileRoundTrip(self.r2_profile_custom_import(domain)?),
            ),
            CliCommandCoverageAction::ProfileRejectBuiltinEdit(domain) => {
                Ok(CliCommandCoverageOutcome::ProfileBuiltinReject(
                    self.r2_profile_reject_builtin_edit(domain)?,
                ))
            }
            CliCommandCoverageAction::ProfileRejectBuiltinDelete(domain) => {
                Ok(CliCommandCoverageOutcome::ProfileBuiltinReject(
                    self.r2_profile_reject_builtin_delete(domain)?,
                ))
            }
            CliCommandCoverageAction::PipelineFilteredGenerateClData => {
                Ok(CliCommandCoverageOutcome::FilteredGenerateCl(
                    self.r2_pipeline_filtered_generate_cl(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::PipelineInspectFormat(fmt) => {
                Ok(CliCommandCoverageOutcome::InspectFormats(
                    self.r2_pipeline_inspect_format(fmt, project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::PipelineAdvisorStrictCheck => {
                Ok(CliCommandCoverageOutcome::AdvisorFix(
                    self.r2_pipeline_advisor_strict_check(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::PipelineAdvisorAutoFix => {
                Ok(CliCommandCoverageOutcome::AdvisorFix(
                    self.r2_pipeline_advisor_auto_fix(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::PipelineReachAnalysis => {
                Ok(CliCommandCoverageOutcome::ReachAnalysis(
                    self.r2_pipeline_reach_analysis(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::PipelineVerifyGcodeOptions => {
                Ok(CliCommandCoverageOutcome::VerifyGcodePositive(
                    self.r2_pipeline_verify_gcode_options(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::PipelineVerifyGcodeStrictCrash => {
                Ok(CliCommandCoverageOutcome::VerifyGcodeCrash(
                    self.r2_pipeline_verify_gcode_strict_crash(
                        project,
                        model_bytes,
                        extra_model_files,
                    )?,
                ))
            }
            CliCommandCoverageAction::PipelineValidatePhysicsPass => {
                Ok(CliCommandCoverageOutcome::ValidatePhysicsPass(
                    self.r2_pipeline_validate_physics_pass(
                        project,
                        model_bytes,
                        extra_model_files,
                    )?,
                ))
            }
            CliCommandCoverageAction::PipelineValidateRejectMissingTool => {
                Ok(CliCommandCoverageOutcome::ValidateRejections(
                    self.r2_pipeline_validate_reject_missing_tool(
                        project,
                        model_bytes,
                        extra_model_files,
                    )?,
                ))
            }
            CliCommandCoverageAction::PipelineValidateRejectStrictPhysics => {
                Ok(CliCommandCoverageOutcome::ValidateRejections(
                    self.r2_pipeline_validate_reject_strict_physics(
                        project,
                        model_bytes,
                        extra_model_files,
                    )?,
                ))
            }
            CliCommandCoverageAction::PipelineSimulateTriDexel => {
                Ok(CliCommandCoverageOutcome::SimulateMetrology(
                    self.r2_pipeline_simulate_tridexel(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::PipelineSimulateHeightmap => {
                Ok(CliCommandCoverageOutcome::SimulateMetrology(
                    self.r2_pipeline_simulate_heightmap(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::PipelineBuildMultiSetupCarryover => {
                Ok(CliCommandCoverageOutcome::CarryoverBuild(
                    self.r2_pipeline_build_carryover(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::PipelineReloadStepInPlace => {
                Ok(CliCommandCoverageOutcome::ReloadStep(
                    self.r2_pipeline_reload_step(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::PipelineBundleSeedPacked => {
                self.r2_pipeline_bundle_seed_packed(project, model_bytes, extra_model_files)?;
                Ok(CliCommandCoverageOutcome::Seeded)
            }
            CliCommandCoverageAction::PipelineBundlePack => {
                Ok(CliCommandCoverageOutcome::BundleRoundTrip(
                    self.r2_pipeline_bundle_pack(project, model_bytes, extra_model_files)?,
                ))
            }
            CliCommandCoverageAction::PipelineBundleUnpack => {
                Ok(CliCommandCoverageOutcome::BundleRoundTrip(
                    self.r2_pipeline_bundle_unpack(project)?,
                ))
            }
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
