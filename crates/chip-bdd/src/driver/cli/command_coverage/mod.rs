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
            CliCommandCoverageAction as Act, CliCommandCoverageOutcome as Out,
            CliR2RejectBatchOutcome,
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

    let (mut top_plane, mut side_plane, mut hole_cyl) = (None, None, None);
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
    let line_edge = cad
        .edges
        .iter()
        .find(|e| matches!(e.curve, CurveKind::Line { .. }))
        .map_or(0, |e| e.id.0);
    Ok(CadEntityIds {
        top_plane_face: top_plane
            .ok_or_else(|| StepError::Execution("no top plane face".to_string()))?,
        side_plane_face: side_plane.unwrap_or(0),
        hole_cyl_face: hole_cyl.unwrap_or(0),
        line_edge,
    })
}

pub(super) struct R2Proj<'a> {
    pub project: &'a mut ProjectDocument,
    pub model_bytes: Option<(&'a str, &'a [u8])>,
    pub extra: &'a BTreeMap<String, Vec<u8>>,
}

impl CliDriver {
    pub(super) fn stage_r2(
        &mut self,
        prefix: &str,
        ctx: &R2Proj<'_>,
    ) -> Result<(std::path::PathBuf, std::path::PathBuf, String), StepError> {
        self.stage_project(prefix, ctx.project, ctx.model_bytes, ctx.extra)
    }

    pub(super) fn seed_dir_and_cfg(
        &self,
        label: &str,
    ) -> Result<(std::path::PathBuf, String), StepError> {
        let dir = self
            .r2_seed_dir
            .clone()
            .ok_or_else(|| StepError::MissingState(label.to_string()))?;
        let cfg = dir.join("_cfg").to_string_lossy().into_owned();
        Ok((dir, cfg))
    }

    pub(super) fn seed_cfg_arg(&self, label: &str) -> Result<String, StepError> {
        Ok(self.seed_dir_and_cfg(label)?.1)
    }

    pub(crate) fn cli_run_r2_action_impl(
        &mut self,
        action: Act,
        project: &mut ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<Out, StepError> {
        let mut r2 = R2Proj {
            project,
            model_bytes,
            extra: extra_model_files,
        };
        macro_rules! dispatch {
            ($($pat:pat => $body:expr),* $(,)?) => { match action { $($pat => $body,)* } };
        }
        macro_rules! proj {
            ($out:ident, $method:ident $(, $arg:expr)*) => { Ok(Out::$out(self.$method($($arg,)* &mut r2)?)) };
        }
        macro_rules! plain {
            ($out:ident, $method:ident $(, $arg:expr)*) => { Ok(Out::$out(self.$method($($arg),*)?)) };
        }
        dispatch! {
            Act::SketchCreateSetupXy => proj!(SketchPrimitives, r2_sketch_create_setup_xy),
            Act::SketchAuthorPrimitives => proj!(SketchPrimitives, r2_sketch_author_primitives),
            Act::SketchMoveEntity => proj!(SketchEdit, r2_sketch_move_entity),
            Act::SketchSetConstruction => proj!(SketchEdit, r2_sketch_set_construction),
            Act::SketchRemoveEntity => proj!(SketchEdit, r2_sketch_remove_entity),
            Act::SketchExtractAlignedFeatures => proj!(SketchExtract, r2_sketch_extract_aligned),
            Act::SketchRejectInvalidParams => proj!(SketchInvalidParams, r2_sketch_reject_invalid_params),
            Act::SketchRejectMisalignedSideFace => proj!(SketchMisaligned, r2_sketch_reject_misaligned),
            Act::ToolsProjectAddDovetail => proj!(ToolsProjectEdit, r2_tools_project_add_dovetail),
            Act::ToolsProjectEditFlat { diameter_mm, flutes } => proj!(ToolsProjectEdit, r2_tools_project_edit_flat, diameter_mm, flutes),
            Act::ToolsGlobalSeedFlat => { self.r2_tools_global_seed_flat()?; Ok(Out::Seeded) },
            Act::ToolsGlobalAdd => plain!(ToolsGlobalCrud, r2_tools_global_add),
            Act::ToolsGlobalListPreferred => plain!(ToolsGlobalCrud, r2_tools_global_list_preferred),
            Act::ToolsGlobalDuplicate => plain!(ToolsGlobalCrud, r2_tools_global_duplicate),
            Act::ToolsGlobalRemove => plain!(ToolsGlobalCrud, r2_tools_global_remove),
            Act::ToolsRejectInvalidAndDuplicate => proj!(ToolsRejectInvalid, r2_tools_reject_invalid_and_dup),
            Act::ToolsPresetAddManual => proj!(PresetsCrud, r2_tools_preset_add_manual),
            Act::ToolsPresetAddDerived => proj!(PresetsCrud, r2_tools_preset_add_derived),
            Act::ToolsPresetOverwriteManual { rpm } => proj!(PresetsCrud, r2_tools_preset_overwrite_manual, rpm),
            Act::ToolsPresetDeleteDerived => proj!(PresetsCrud, r2_tools_preset_delete_derived),
            Act::ToolsCalcRadialChipThinning => plain!(CalcThinning, r2_tools_calc_radial_chip_thinning),
            Act::ToolsCalcRejectInvalidParams => plain!(CalcRejectInvalid, r2_tools_calc_reject_invalid),
            Act::ToolsMatchPresetMaterial => proj!(MatchPreset, r2_tools_match_preset_material),
            Act::ToolsImportFusionLibrary => proj!(FusionImport, r2_tools_import_fusion_library),
            Act::SetupConfigureStock(mode) => proj!(StockMode, r2_setup_configure_stock, mode),
            Act::SetupProbeWcsDatumPin => proj!(WcsPinAlign, r2_setup_probe_wcs_datum_pin),
            Act::SetupAlignWcsToModelFace => proj!(WcsPinAlign, r2_setup_align_wcs_face),
            Act::SetupCarryoverLink => proj!(CarryoverLinkClear, r2_setup_carryover_link),
            Act::SetupCarryoverClear => proj!(CarryoverLinkClear, r2_setup_carryover_clear),
            Act::SetupRejectInvalidStockAndWcs => proj!(SetupRejectInvalid, r2_setup_reject_invalid_stock_wcs),
            Act::SetupEnableIndexedRotary => proj!(RotaryPostBodies, r2_setup_enable_indexed_rotary),
            Act::SetupDisableRotary => proj!(RotaryPostBodies, r2_setup_disable_rotary),
            Act::SetupSetPostGrbl => proj!(RotaryPostBodies, r2_setup_set_post_grbl),
            Act::SetupRestrictTargetBodies => proj!(RotaryPostBodies, r2_setup_restrict_target_bodies),
            Act::SetupClearTargetBodies => proj!(RotaryPostBodies, r2_setup_clear_target_bodies),
            Act::TransformAtScope(scope) => proj!(TransformScope, r2_transform_at_scope, scope),
            Act::TransformRejectNonRigidSetup => proj!(TransformNonRigidReject, r2_transform_reject_non_rigid),
            Act::OpAddStrategyFamily(family) => proj!(OpStrategyFamily, r2_op_add_strategy_family, family),
            Act::OpEditStrategyFamily(family) => proj!(OpStrategyFamily, r2_op_edit_strategy_family, family),
            Act::OpSelectCadAndSketch => proj!(OpSelectBind, r2_op_select_cad_and_sketch),
            Act::OpSuppressSingle => proj!(OpLifecycle, r2_op_suppress_single),
            Act::OpDuplicateSingle => proj!(OpLifecycle, r2_op_duplicate_single),
            Act::OpReorderSingle => proj!(OpLifecycle, r2_op_reorder_single),
            Act::OpRemoveSingle => proj!(OpLifecycle, r2_op_remove_single),
            Act::OpRejectInvalidInputs => proj!(OpRejectInvalid, r2_op_reject_invalid_inputs),
            Act::WorkholdingAddParametricKind(k) => proj!(WorkholdingFixture, r2_workholding_add_parametric_kind, k),
            Act::WorkholdingRemoveParametricKind(k) => proj!(WorkholdingFixture, r2_workholding_remove_parametric_kind, k),
            Act::WorkholdingPlatePinAndClamp => proj!(WorkholdingPlate, r2_workholding_plate_pin_and_clamp),
            Act::WorkholdingRunWizard(w) => proj!(WorkholdingWizard, r2_workholding_run_wizard, w),
            Act::WorkholdingRejectInvalidInputs => proj!(WorkholdingRejectInvalid, r2_workholding_reject_invalid),
            Act::ProjectNewPure2d => plain!(ProjectLifecycle, r2_project_new_pure_2d),
            Act::ProjectSetPropertiesMaterial => proj!(ProjectLifecycle, r2_project_set_properties_material),
            Act::ProjectCanonicalSave => proj!(ProjectLifecycle, r2_project_canonical_save),
            Act::ProjectMachineSwapDryRun => proj!(MachineSwap, r2_project_machine_swap_dry_run),
            Act::ProjectMachineSwapApply => proj!(MachineSwap, r2_project_machine_swap_apply),
            Act::KeepoutAddBox => proj!(KeepoutLifecycle, r2_keepout_add_box),
            Act::KeepoutEditClearance { radial_clearance_mm } => proj!(KeepoutLifecycle, r2_keepout_edit_clearance, radial_clearance_mm),
            Act::KeepoutApplyToSetup => proj!(KeepoutLifecycle, r2_keepout_apply_to_setup),
            Act::KeepoutRemoveBox => proj!(KeepoutLifecycle, r2_keepout_remove_box),
            Act::ProfileCustomSeedCloned(d) => { self.r2_profile_seed_cloned(d)?; Ok(Out::Seeded) },
            Act::ProfileCustomSeedExported(d) => { self.r2_profile_seed_exported(d)?; Ok(Out::Seeded) },
            Act::ProfileCustomClone(d) => plain!(ProfileRoundTrip, r2_profile_custom_clone, d),
            Act::ProfileCustomEdit(d) => plain!(ProfileRoundTrip, r2_profile_custom_edit, d),
            Act::ProfileCustomExport(d) => plain!(ProfileRoundTrip, r2_profile_custom_export, d),
            Act::ProfileCustomDelete(d) => plain!(ProfileRoundTrip, r2_profile_custom_delete, d),
            Act::ProfileCustomImport(d) => plain!(ProfileRoundTrip, r2_profile_custom_import, d),
            Act::ProfileRejectBuiltinEdit(d) => plain!(ProfileBuiltinReject, r2_profile_reject_builtin_edit, d),
            Act::ProfileRejectBuiltinDelete(d) => plain!(ProfileBuiltinReject, r2_profile_reject_builtin_delete, d),
            Act::PipelineFilteredGenerateClData => proj!(FilteredGenerateCl, r2_pipeline_filtered_generate_cl),
            Act::PipelineInspectFormat(f) => proj!(InspectFormats, r2_pipeline_inspect_format, f),
            Act::PipelineAdvisorStrictCheck => proj!(AdvisorFix, r2_pipeline_advisor_strict_check),
            Act::PipelineAdvisorAutoFix => proj!(AdvisorFix, r2_pipeline_advisor_auto_fix),
            Act::PipelineReachAnalysis => proj!(ReachAnalysis, r2_pipeline_reach_analysis),
            Act::PipelineVerifyGcodeOptions => proj!(VerifyGcodePositive, r2_pipeline_verify_gcode_options),
            Act::PipelineVerifyGcodeStrictCrash => proj!(VerifyGcodeCrash, r2_pipeline_verify_gcode_strict_crash),
            Act::PipelineValidatePhysicsPass => proj!(ValidatePhysicsPass, r2_pipeline_validate_physics_pass),
            Act::PipelineValidateRejectMissingTool => proj!(ValidateRejections, r2_pipeline_validate_reject_missing_tool),
            Act::PipelineValidateRejectStrictPhysics => proj!(ValidateRejections, r2_pipeline_validate_reject_strict_physics),
            Act::PipelineSimulateTriDexel => proj!(SimulateMetrology, r2_pipeline_simulate_tridexel),
            Act::PipelineSimulateHeightmap => proj!(SimulateMetrology, r2_pipeline_simulate_heightmap),
            Act::PipelineBuildMultiSetupCarryover => proj!(CarryoverBuild, r2_pipeline_build_carryover),
            Act::PipelineReloadStepInPlace => proj!(ReloadStep, r2_pipeline_reload_step),
            Act::PipelineBundleSeedPacked => { self.r2_pipeline_bundle_seed_packed(&mut r2)?; Ok(Out::Seeded) },
            Act::PipelineBundlePack => proj!(BundleRoundTrip, r2_pipeline_bundle_pack),
            Act::PipelineBundleUnpack => plain!(BundleRoundTrip, r2_pipeline_bundle_unpack, r2.project),
        }
    }
}

/// Runs a CLI command expected to fail (exit code != 0) with a non-empty diagnostic message.
pub(super) fn expect_cli_err<S: AsRef<str>>(args: &[S], label: &str) -> Result<bool, StepError> {
    let out = run_cli(args);
    if out.success() {
        return Err(StepError::Assertion(format!(
            "expected CLI command '{label}' to exit non-zero, but it succeeded:\n{}",
            out.stdout
        )));
    }
    Ok(!format!("{}{}", out.stderr, out.stdout).trim().is_empty())
}

/// Runs a small batch of invalid CLI invocations and reports how many exited non-zero.
pub(super) fn run_reject_batch(
    cases: &[(&str, &[&str])],
) -> Result<CliR2RejectBatchOutcome, StepError> {
    let mut rejected = 0usize;
    let mut all_msgs = true;
    for (label, argv) in cases {
        all_msgs &= expect_cli_err(argv, label)?;
        rejected += 1;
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
