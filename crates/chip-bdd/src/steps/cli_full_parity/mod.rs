//! Decomposed, single-action, driver-routed BDD step bindings for
//! `behavior/automation/cli_full_subcommand_parity.feature`.
//!
//! Routes 100% through `world.driver.cli_run_parity_action(...)` (`CliDriver` executes atomic
//! single-action CLI workflows; `InProcess`, `Gui`, and `Mcp` return
//! `StepError::NotApplicableToDriver`).

mod verifiers;

pub use verifiers::*;

use chip_cad::SurfaceKind;
use chip_cam::{
    FixtureBody, FixtureKind, GeometrySelectionItem, Operation, OperationKind, Setup,
    SharedAvoidRegion, WorkOffsetSlot,
};
use chip_gcode::UnitsFallback;
use chip_math::ParamLength;
use chip_project::{ModelEntry, ModelRole, compute_sha256_hex};
use chip_tools::{CuttingPreset, ToolId};

pub use crate::driver::{
    CliParitySetupCrudCapture, OpKeepoutCrudCapture, ProjectSetupCrudCapture, ToolsFullCrudCapture,
    ValidateSimMeasureCapture, VerifyGcodeFlagsCapture, WorkholdingSamplesCapture,
};
use crate::{
    builders::{geometry::build_parametric_plate_step, tools::flat_endmill},
    driver::{CliParityAction, CliParityOutcome},
    registry::{StepError, StepRegistry},
    steps::{
        params::{
            CliParityCatalogFixtureAction, CliParityKeepoutAction, CliParityModelAction,
            CliParityOpAction, CliParitySetupAction, CliParityToolsAction,
            CliParityVerifyGcodeCase,
        },
        project::verify_project_roundtrip_deterministic,
        simulation::standalone_backplot::PendingBackplotProgram,
    },
    world::BddWorld,
};

const SECONDARY_MODEL_ID: &str = "model_secondary";
const SECONDARY_SETUP_ID: &str = "setup_secondary_cli";
const SHARED_KEEPOUT_ID: &str = "ko_cli_parity";
const SPARE_TOOL_ID: &str = "spare_unused_mill";
const CLI_PRESET_ID: &str = "cli_alu_preset";
const CUSTOM_FIXTURE_ID: &str = "fix_custom_step_cli";

/// Mutable per-scenario state slot on [`BddWorld`] for `cli_full_subcommand_parity.feature`.
#[derive(Debug, Clone, Default)]
pub struct CliFullParityState {
    pub project_setup: Option<ProjectSetupCrudCapture>,
    pub setup_crud: Option<CliParitySetupCrudCapture>,
    pub op_keepout: Option<OpKeepoutCrudCapture>,
    pub tools_crud: Option<ToolsFullCrudCapture>,
    pub workholding_samples: Option<WorkholdingSamplesCapture>,
    pub verify_gcode: Option<VerifyGcodeFlagsCapture>,
    pub validate_sim_measure: Option<ValidateSimMeasureCapture>,
}

macro_rules! cli_parity_when {
    ($variant:ident $(, $k:ident : $v:expr)* $(,)?) => {
        |world: &mut BddWorld| {
            let outcome = dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
                CliParityAction::$variant { project, model_bytes, extra_model_files $(, $k: $v)* }
            })?;
            store_parity_outcome(world, outcome)
        }
    };
    (unit: $variant:ident) => {
        |world: &mut BddWorld| {
            let outcome = world.driver.cli_run_parity_action(CliParityAction::$variant)?;
            world.mark_driver_exercised();
            store_parity_outcome(world, outcome)
        }
    };
    (gcode: $label:literal => $variant:ident) => {
        |world: &mut BddWorld| {
            let gcode = find_declared_gcode(world, $label)?;
            let outcome = world
                .driver
                .cli_run_parity_action(CliParityAction::$variant { gcode: &gcode })?;
            world.mark_driver_exercised();
            store_parity_outcome(world, outcome)
        }
    };
}

/// Registers all `cli_full_subcommand_parity.feature` step bindings on `reg`.
pub fn register(reg: &mut StepRegistry) {
    // Explicit prerequisite & G-code fixtures (`Given`)
    reg.given(
        "an external G-code file containing an inch-units cutting program without a unit modal code",
        |w| {
            push_pending_gcode(
                w,
                "inch_fallback",
                "G90 G17 G54\nT1 M6\nS12000 M3\nG0 X0 Y0 Z0.6\nG0 X0 Y0 Z0.1\nG1 Z-0.06 F12\nG1 X1.2 Y0 F32\nG1 X1.2 Y0.8\nG0 Z0.6\nM5\nM30\n",
                UnitsFallback::Inches,
            )
        },
    );
    reg.given(
        "an external G-code file containing an absolute arc-center cutting program",
        |w| {
            push_pending_gcode(
                w,
                "abs_arc",
                "G90 G21 G17 G54\nT1 M6\nS12000 M3\nG0 X0 Y0 Z15\nG0 X0 Y0 Z2\nG1 Z-1.5 F300\nG2 X20.0 Y0.0 I10.0 J0.0 F600\nG0 Z15\nM5\nM30\n",
                UnitsFallback::Millimeters,
            )
        },
    );
    reg.given(
        "an external G-code file containing a cutting program referencing an undefined tool number",
        |w| {
            push_pending_gcode(
                w,
                "warning_only",
                "G90 G21 G17 G54\nT99 M6\nS12000 M3\nG0 X0 Y0 Z15\nG0 X0 Y0 Z2\nG1 Z-1.0 F300\nG1 X20.0 Y0 F600\nG0 Z15\nM5\nM30\n",
                UnitsFallback::Millimeters,
            )
        },
    );
    reg.given(
        "a secondary part model exists in the project",
        given_secondary_part_model_exists,
    );
    reg.given("a secondary setup exists in the project", |w| {
        w.edit_project_doc()?.setups.push(Setup::new(
            SECONDARY_SETUP_ID,
            "Secondary Setup",
            WorkOffsetSlot::G55,
        ));
        Ok(())
    });
    reg.given("the primary operation is suppressed", |w| {
        let mut p = w.edit_project_doc()?;
        require_state!(p.setups.first_mut().and_then(|s| s.operations.first_mut())).suppressed =
            true;
        Ok(())
    });
    reg.given("a second operation exists in the primary setup", |world| {
        let mut project = world.edit_project_doc()?;
        let tool_id = project
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .and_then(|o| o.tool_id.clone());
        let mut op2 = Operation::new("op_second_cli", "Cloned Pocket", OperationKind::Pocket2D);
        op2.tool_id = tool_id;
        require_state!(project.setups.first_mut(), "primary setup")
            .operations
            .push(op2);
        Ok(())
    });
    reg.given("a shared keep-out region exists in the project", |world| {
        world
            .edit_project_doc()?
            .avoid_regions
            .push(SharedAvoidRegion {
                id: SHARED_KEEPOUT_ID.to_string(),
                name: "Clamp Zone".to_string(),
                suppressed: false,
                selections: Vec::new(),
                fixture_ids: Vec::new(),
                radial_clearance: Some(ParamLength::from_mm(2.0)),
                axial_clearance: Some(ParamLength::from_mm(1.5)),
            });
        Ok(())
    });
    reg.given(
        "an unused spare cutter exists in the project tool library",
        |w| {
            let mut p = w.edit_project_doc()?;
            p.ensure_tool_embedded(&flat_endmill(SPARE_TOOL_ID, 9, 4.0).build());
            Ok(())
        },
    );
    reg.given(
        "a cutting preset exists on the project cutter",
        given_cutting_preset_exists,
    );
    reg.given(
        "a custom STEP fixture model is attached to the setup",
        given_custom_step_fixture_attached,
    );

    // Focused `When` + `Then` steps (parameterized by domain action)
    reg.when(
        "I swap the project machine to carvera-air via the command-line",
        |world| {
            let outcome =
                dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
                    CliParityAction::MachineSwap {
                        project,
                        model_bytes,
                        extra_model_files,
                    }
                })?;
            store_parity_outcome(world, outcome)?;
            world.cam_2d.expected_reload_check = Some(verify_machine_swap_reload_identical);
            Ok(())
        },
    );
    reg.then(
        "the reloaded project persists the swapped machine ID carvera-air",
        |world| {
            let mut cap = require_state!(world.cli_full_parity.project_setup.clone());
            if let Some(reloaded) = world.project_state.reloaded_project.as_ref() {
                cap.reloaded_machine_matches =
                    reloaded.effective_machine_id() == cap.expected_machine_id;
            }
            world.record_observation("swapped_machine_id", cap.machine_swapped_to.clone());
            verify_cli_machine_swap(&cap)
        },
    );

    reg.when_param(
        "I run secondary part model {action:CliParityModelAction} via the command-line",
        |w, action: CliParityModelAction| match action {
            CliParityModelAction::Add => when_cli_model_add(w),
            CliParityModelAction::Remove => {
                let o = dispatch_project_parity(w, |project, model_bytes, extra_model_files| {
                    CliParityAction::ModelRemove {
                        project,
                        model_bytes,
                        extra_model_files,
                        model_id: SECONDARY_MODEL_ID,
                    }
                })?;
                store_parity_outcome(w, o)
            }
        },
    );
    reg.then_param(
        "the project model list confirms secondary part model {action:CliParityModelAction}",
        |w, action: CliParityModelAction| {
            let cap = require_state!(w.cli_full_parity.project_setup.as_ref());
            match action {
                CliParityModelAction::Add => verify_cli_model_added(cap),
                CliParityModelAction::Remove => verify_cli_model_removed(cap),
            }
        },
    );

    reg.when(
        "I add a secondary setup with G55 WCS slot via the command-line",
        cli_parity_when!(SetupAddG55),
    );
    reg.then(
        "the reloaded project contains the added secondary setup",
        then_slot!(cli_full_parity.setup_crud, obs: "added_setup_id" => |c| c.added_setup_id.clone(), verify_cli_setup_added_present),
    );
    reg.then(
        "the added secondary setup uses WCS slot G55",
        then_slot!(cli_full_parity.setup_crud => verify_cli_setup_uses_g55),
    );

    reg.when_param(
        "I run secondary setup {action:CliParitySetupAction} via the command-line",
        |w, action: CliParitySetupAction| {
            let o =
                dispatch_project_parity(
                    w,
                    |project, model_bytes, extra_model_files| match action {
                        CliParitySetupAction::SetFixedBoxStock => {
                            CliParityAction::SetupSetFixedBoxStock {
                                project,
                                model_bytes,
                                extra_model_files,
                                setup_id: SECONDARY_SETUP_ID,
                            }
                        }
                        CliParitySetupAction::SetPostLinuxcnc => {
                            CliParityAction::SetupSetPostLinuxcnc {
                                project,
                                model_bytes,
                                extra_model_files,
                                setup_id: SECONDARY_SETUP_ID,
                            }
                        }
                        CliParitySetupAction::Duplicate => CliParityAction::SetupDuplicate {
                            project,
                            model_bytes,
                            extra_model_files,
                            setup_id: SECONDARY_SETUP_ID,
                        },
                        CliParitySetupAction::Remove => CliParityAction::SetupRemove {
                            project,
                            model_bytes,
                            extra_model_files,
                            setup_id: SECONDARY_SETUP_ID,
                        },
                    },
                )?;
            store_parity_outcome(w, o)
        },
    );
    reg.then_param(
        "the reloaded project confirms secondary setup {action:CliParitySetupAction}",
        |w, action: CliParitySetupAction| {
            let cap = require_state!(w.cli_full_parity.setup_crud.as_ref());
            match action {
                CliParitySetupAction::SetFixedBoxStock => verify_cli_setup_fixed_box(cap),
                CliParitySetupAction::SetPostLinuxcnc => verify_cli_setup_post_linuxcnc(cap),
                CliParitySetupAction::Duplicate => verify_cli_setup_duplicated(cap),
                CliParitySetupAction::Remove => verify_cli_setup_removed(cap),
            }
        },
    );

    reg.when(
        "I select the pocket planar face on the operation via the command-line",
        |world| {
            let face_id = resolve_pocket_face_id(world)?;
            let outcome =
                dispatch_project_parity(world, |project, model_bytes, extra_model_files| {
                    CliParityAction::OpSelectFace {
                        project,
                        model_bytes,
                        extra_model_files,
                        face_id,
                    }
                })?;
            store_parity_outcome(world, outcome)
        },
    );
    reg.then(
        "the operation has bound face selections",
        then_slot!(cli_full_parity.op_keepout => verify_cli_op_bound_selections),
    );

    reg.when_param(
        "I run parity operation {action:CliParityOpAction} via the command-line",
        |w, action: CliParityOpAction| {
            let o =
                dispatch_project_parity(
                    w,
                    |project, model_bytes, extra_model_files| match action {
                        CliParityOpAction::Suppress => CliParityAction::OpSuppress {
                            project,
                            model_bytes,
                            extra_model_files,
                        },
                        CliParityOpAction::Unsuppress => CliParityAction::OpUnsuppress {
                            project,
                            model_bytes,
                            extra_model_files,
                        },
                        CliParityOpAction::Duplicate => CliParityAction::OpDuplicate {
                            project,
                            model_bytes,
                            extra_model_files,
                        },
                        CliParityOpAction::ReorderSecondFirst => {
                            CliParityAction::OpReorderSecondFirst {
                                project,
                                model_bytes,
                                extra_model_files,
                            }
                        }
                    },
                )?;
            store_parity_outcome(w, o)
        },
    );
    reg.then_param(
        "the reloaded project confirms parity operation {action:CliParityOpAction}",
        |w, action: CliParityOpAction| {
            let cap = require_state!(w.cli_full_parity.op_keepout.as_ref());
            match action {
                CliParityOpAction::Suppress => verify_cli_op_suppressed(cap),
                CliParityOpAction::Unsuppress => verify_cli_op_active(cap),
                CliParityOpAction::Duplicate => verify_cli_op_duplicated(cap),
                CliParityOpAction::ReorderSecondFirst => verify_cli_op_reordered_first(cap),
            }
        },
    );

    reg.when_param(
        "I run parity keep-out {action:CliParityKeepoutAction} via the command-line",
        |w, action: CliParityKeepoutAction| {
            let o =
                dispatch_project_parity(
                    w,
                    |project, model_bytes, extra_model_files| match action {
                        CliParityKeepoutAction::Add => CliParityAction::KeepoutAdd {
                            project,
                            model_bytes,
                            extra_model_files,
                        },
                        CliParityKeepoutAction::Edit => CliParityAction::KeepoutEdit {
                            project,
                            model_bytes,
                            extra_model_files,
                            keepout_id: SHARED_KEEPOUT_ID,
                        },
                        CliParityKeepoutAction::Link => CliParityAction::KeepoutLink {
                            project,
                            model_bytes,
                            extra_model_files,
                            keepout_id: SHARED_KEEPOUT_ID,
                        },
                    },
                )?;
            store_parity_outcome(w, o)
        },
    );
    reg.then_param(
        "the reloaded project confirms parity keep-out {action:CliParityKeepoutAction}",
        |w, action: CliParityKeepoutAction| {
            let cap = require_state!(w.cli_full_parity.op_keepout.as_ref());
            match action {
                CliParityKeepoutAction::Add => verify_cli_keepout_present(cap),
                CliParityKeepoutAction::Edit => verify_cli_keepout_edited(cap),
                CliParityKeepoutAction::Link => verify_cli_keepout_linked(cap),
            }
        },
    );
    reg.when(
        "I apply the shared keep-out region to the setup via the command-line",
        cli_parity_when!(KeepoutApplyToSetup, keepout_id: SHARED_KEEPOUT_ID),
    );
    reg.then(
        "the operation enables fixture avoidance",
        then_slot!(cli_full_parity.op_keepout => verify_cli_keepout_avoid_all),
    );

    reg.when(
        "I attempt to remove the in-use cutter without force via the command-line",
        cli_parity_when!(ToolsRefuseInUse),
    );
    reg.then(
        "the command-line tool removal exits non-zero",
        then_slot!(cli_full_parity.tools_crud => verify_cli_tools_remove_exits_nonzero),
    );
    reg.then(
        "the in-use cutter remains in the project tool library",
        then_slot!(cli_full_parity.tools_crud => verify_cli_in_use_cutter_retained),
    );
    reg.when(
        "I force-remove the in-use cutter via the command-line",
        cli_parity_when!(ToolsForceRemove),
    );
    reg.then(
        "the cutter is absent from the project tool library",
        then_slot!(cli_full_parity.tools_crud => verify_cli_cutter_absent_after_force_remove),
    );
    reg.then(
        "the operation tool reference is cleared",
        then_slot!(cli_full_parity.tools_crud => verify_cli_op_tool_reference_cleared),
    );

    reg.when_param(
        "I run parity tools {action:CliParityToolsAction} via the command-line",
        |w, action: CliParityToolsAction| {
            let o =
                dispatch_project_parity(
                    w,
                    |project, model_bytes, extra_model_files| match action {
                        CliParityToolsAction::Edit => CliParityAction::ToolsEdit {
                            project,
                            model_bytes,
                            extra_model_files,
                        },
                        CliParityToolsAction::Duplicate => CliParityAction::ToolsDuplicate {
                            project,
                            model_bytes,
                            extra_model_files,
                        },
                        CliParityToolsAction::PruneUnused => CliParityAction::ToolsPruneUnused {
                            project,
                            model_bytes,
                            extra_model_files,
                            spare_tool_id: SPARE_TOOL_ID,
                        },
                        CliParityToolsAction::PresetAdd => CliParityAction::ToolsPresetAdd {
                            project,
                            model_bytes,
                            extra_model_files,
                        },
                        CliParityToolsAction::PresetDelete => CliParityAction::ToolsPresetDelete {
                            project,
                            model_bytes,
                            extra_model_files,
                            preset_id: CLI_PRESET_ID,
                        },
                        CliParityToolsAction::SyncMachine => {
                            CliParityAction::ToolsSyncFromMachine {
                                project,
                                model_bytes,
                                extra_model_files,
                            }
                        }
                    },
                )?;
            store_parity_outcome(w, o)
        },
    );
    reg.then_param(
        "the reloaded project confirms parity tools {action:CliParityToolsAction}",
        |w, action: CliParityToolsAction| {
            let cap = require_state!(w.cli_full_parity.tools_crud.as_ref());
            match action {
                CliParityToolsAction::Edit => verify_cli_tools_edited(cap),
                CliParityToolsAction::Duplicate => verify_cli_tools_duplicated(cap),
                CliParityToolsAction::PruneUnused => verify_cli_unused_spare_pruned(cap),
                CliParityToolsAction::PresetAdd => verify_cli_preset_added(cap),
                CliParityToolsAction::PresetDelete => verify_cli_preset_deleted(cap),
                CliParityToolsAction::SyncMachine => verify_cli_tools_synced(cap),
            }
        },
    );

    reg.when_param(
        "I run parity catalog or fixture {action:CliParityCatalogFixtureAction} via the command-line",
        |w, action: CliParityCatalogFixtureAction| match action {
            CliParityCatalogFixtureAction::ListPosts => {
                let o = w.driver.cli_run_parity_action(CliParityAction::PostsList)?;
                w.mark_driver_exercised();
                store_parity_outcome(w, o)
            }
            CliParityCatalogFixtureAction::InspectGrbl => {
                let o = w
                    .driver
                    .cli_run_parity_action(CliParityAction::PostsInspectGrbl)?;
                w.mark_driver_exercised();
                store_parity_outcome(w, o)
            }
            CliParityCatalogFixtureAction::AttachStepFixture => when_cli_fixture_attach(w),
            CliParityCatalogFixtureAction::RemoveStepFixture => {
                let o = dispatch_project_parity(w, |project, model_bytes, extra_model_files| {
                    CliParityAction::FixtureRemove {
                        project,
                        model_bytes,
                        extra_model_files,
                        fixture_id: CUSTOM_FIXTURE_ID,
                    }
                })?;
                store_parity_outcome(w, o)
            }
        },
    );
    reg.then_param(
        "the command-line confirms parity catalog or fixture {action:CliParityCatalogFixtureAction}",
        |w, action: CliParityCatalogFixtureAction| {
            let cap = require_state!(w.cli_full_parity.workholding_samples.as_ref());
            match action {
                CliParityCatalogFixtureAction::ListPosts => verify_cli_posts_list(cap),
                CliParityCatalogFixtureAction::InspectGrbl => verify_cli_posts_inspect_grbl(cap),
                CliParityCatalogFixtureAction::AttachStepFixture => verify_cli_fixture_attached(cap),
                CliParityCatalogFixtureAction::RemoveStepFixture => verify_cli_fixture_removed(cap),
            }
        },
    );

    reg.when(
        "I generate a built-in sample STEP part via the command-line",
        cli_parity_when!(unit: SamplesGenerate),
    );
    reg.then(
        "the generated sample STEP file imports with at least 1 face",
        then_slot!(cli_full_parity.workholding_samples, obs: "sample_step_faces" => |c| c.sample_step_face_count.to_string(), verify_cli_sample_step_faces),
    );
    reg.then(
        "the generated sample STEP file has positive bounding dimensions",
        then_slot!(cli_full_parity.workholding_samples => verify_cli_sample_step_bounds),
    );

    reg.when(
        "I run command-line verify-gcode with JSON report, tool library, and stock STL export",
        cli_parity_when!(gcode: "valid_multipass" => VerifyGcodeValidReportMesh),
    );
    reg.when(
        "I run command-line verify-gcode in strict mode on the rapid-crash program",
        cli_parity_when!(gcode: "rapid_crash" => VerifyGcodeStrictCrash),
    );
    reg.when_param(
        "I run command-line verify-gcode with {case:CliParityVerifyGcodeCase} options",
        |w, case: CliParityVerifyGcodeCase| {
            let (label, action) = match case {
                CliParityVerifyGcodeCase::InchFallback => ("inch_fallback", true),
                CliParityVerifyGcodeCase::AbsArc => ("abs_arc", false),
            };
            let gcode = find_declared_gcode(w, label)?;
            let req = if action {
                CliParityAction::VerifyGcodeInchFallback { gcode: &gcode }
            } else {
                CliParityAction::VerifyGcodeAbsArc { gcode: &gcode }
            };
            let o = w.driver.cli_run_parity_action(req)?;
            w.mark_driver_exercised();
            store_parity_outcome(w, o)
        },
    );
    reg.then_param(
        "verify-gcode confirms {case:CliParityVerifyGcodeCase} parsing",
        |w, case: CliParityVerifyGcodeCase| {
            let cap = require_state!(w.cli_full_parity.verify_gcode.as_ref());
            match case {
                CliParityVerifyGcodeCase::InchFallback => verify_cli_verify_gcode_inch(cap),
                CliParityVerifyGcodeCase::AbsArc => verify_cli_verify_gcode_abs_arc(cap),
            }
        },
    );
    reg.when(
        "I run command-line verify-gcode in strict mode on the undefined-tool program",
        cli_parity_when!(gcode: "warning_only" => VerifyGcodeStrictWarning),
    );
    reg.then(
        "verify-gcode exits 0",
        then_slot!(cli_full_parity.verify_gcode => |cap| {
            ensure_step!(cap.valid_exit_zero, "expected verify-gcode to exit 0");
            Ok(())
        }),
    );
    reg.then(
        "verify-gcode writes a passing JSON report",
        then_slot!(cli_full_parity.verify_gcode => |cap| {
            ensure_step!(
                cap.valid_report_written
                    && cap.valid_report_passed
                    && cap.tool_library_resolved
                    && cap.target_comparison_ran,
                "verify-gcode passing report check failed: {cap:?}"
            );
            Ok(())
        }),
    );
    reg.then(
        "verify-gcode exports a stock STL with positive triangle count",
        then_slot!(cli_full_parity.verify_gcode, obs: "verify_gcode_stl_tris" => |c| c.stock_stl_triangle_count.to_string(), |cap| {
            ensure_step!(
                cap.stock_stl_exported && cap.stock_stl_triangle_count != 0,
                "verify-gcode stock STL invalid: exported={}, tris={}",
                cap.stock_stl_exported,
                cap.stock_stl_triangle_count
            );
            Ok(())
        }),
    );
    reg.then(
        "verify-gcode exits non-zero",
        then_slot!(cli_full_parity.verify_gcode => |cap| {
            ensure_step!(
                cap.strict_crash_exit_nonzero || cap.strict_warning_exit_nonzero,
                "expected strict verify-gcode to exit non-zero"
            );
            Ok(())
        }),
    );
    reg.then(
        "verify-gcode reports at least 1 critical crash diagnostic",
        then_slot!(cli_full_parity.verify_gcode, obs: "strict_crash_critical_count" => |c| c.strict_crash_critical_count.to_string(), verify_cli_verify_gcode_strict_crash),
    );
    reg.then(
        "verify-gcode reports strict mode active with at least 1 warning diagnostic",
        then_slot!(cli_full_parity.verify_gcode, obs: "strict_warning_count" => |c| c.strict_warning_count.to_string(), |cap| {
            ensure_step!(
                cap.strict_warning_mode_active && cap.strict_warning_count != 0,
                "expected strict mode active with >= 1 warning, got strict={}, warnings={}",
                cap.strict_warning_mode_active,
                cap.strict_warning_count
            );
            verify_cli_verify_gcode_strict_warning(cap)
        }),
    );

    reg.when(
        "I run command-line validate with generation enabled",
        cli_parity_when!(ValidateGenerate),
    );
    reg.when(
        "I run command-line simulation benchmark with stock STL export",
        cli_parity_when!(SimBenchmarkExport),
    );
    reg.when(
        "I run command-line bore entity measurement on the STEP model",
        when_cli_measure_bores,
    );
    reg.then(
        "command-line validate JSON reports passed true with 0 errors",
        then_slot!(cli_full_parity.validate_sim_measure, obs: "validate_generate_passed" => |c| c.validate_generate_passed.to_string(), verify_cli_validate_generate),
    );
    reg.then(
        "simulation benchmark passes with timing output",
        then_slot!(cli_full_parity.validate_sim_measure => |cap| {
            ensure_step!(
                cap.sim_benchmark_passed && cap.sim_benchmark_has_timing,
                "simulation benchmark did not pass with timing output: passed={}, timing={}",
                cap.sim_benchmark_passed,
                cap.sim_benchmark_has_timing
            );
            Ok(())
        }),
    );
    reg.then(
        "simulation benchmark exports a stock STL with positive triangle count",
        then_slot!(cli_full_parity.validate_sim_measure, obs: "sim_stock_stl_tris" => |c| c.sim_stock_stl_triangle_count.to_string(), verify_cli_sim_benchmark),
    );
    reg.then(
        "measured bore diameters and center spacing match the generated STEP dimensions within 0.05 mm",
        then_slot!(
            cli_full_parity.validate_sim_measure,
            obs: "measured_bores_mm" => |c| format!(
                "d1={:.3} d2={:.3} pitch={:.3}",
                c.measured_bore1_dia_mm, c.measured_bore2_dia_mm, c.measured_spacing_mm
            ),
            verify_cli_measure_bores
        ),
    );
}

// ── Given (explicit prerequisite & G-code fixtures) ──────────────────────────────────────────────

fn push_pending_gcode(
    world: &mut BddWorld,
    label: &str,
    gcode: &str,
    units: UnitsFallback,
) -> Result<(), StepError> {
    world
        .simulation
        .backplot
        .pending_programs
        .push(PendingBackplotProgram {
            label: label.to_string(),
            gcode_text: gcode.to_string(),
            expected_units: Some(units),
            expected_rotary_axis: None,
        });
    Ok(())
}

fn given_secondary_part_model_exists(world: &mut BddWorld) -> Result<(), StepError> {
    let sec_x = world.rng.f64_step("cli_p1_sec_x_mm", 28.0, 44.0, 2.0);
    let sec_y = world.rng.f64_step("cli_p1_sec_y_mm", 20.0, 34.0, 2.0);
    let sec_z = world.rng.f64_step("cli_p1_sec_z_mm", 8.0, 14.0, 1.0);
    let bytes = build_parametric_plate_step(
        "secondary_part.step",
        [sec_x, sec_y, sec_z],
        0.0,
        &[],
        &[],
        false,
    )?
    .into_bytes();
    let sha = compute_sha256_hex(&bytes);
    world
        .model_files
        .insert("secondary_part.step".to_string(), bytes);
    world.edit_project_doc()?.models.push(ModelEntry::new(
        SECONDARY_MODEL_ID,
        "secondary_part.step",
        &sha,
    ));
    Ok(())
}

fn given_cutting_preset_exists(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world.edit_project_doc()?;
    let tool_id: ToolId = require_state!(
        project
            .setups
            .first()
            .and_then(|s| s.operations.first())
            .and_then(|o| o.tool_id.clone()),
        "primary operation tool_id"
    );
    let tool = require_state!(project.tools.iter_mut().find(|t| t.id == tool_id));
    tool.presets.push(CuttingPreset {
        id: CLI_PRESET_ID.to_string(),
        name: "Alu 6061 Derive".to_string(),
        material: "Aluminum 6061-T6".to_string(),
        material_id: Some("aluminum-6061-t6".to_string()),
        spindle_rpm: 12000.0,
        surface_speed_m_min: 180.0,
        chipload_mm_tooth: 0.03,
        cutting_feed_mm_min: 1080.0,
        lead_feed_mm_min: 800.0,
        ramp_feed_mm_min: 400.0,
        plunge_feed_mm_min: 300.0,
        default_stepdown_mm: 2.0,
        default_stepover_mm: 2.4,
        optimal_load_mm: None,
        coolant_override: None,
    });
    Ok(())
}

fn given_custom_step_fixture_attached(world: &mut BddWorld) -> Result<(), StepError> {
    let dims = [
        world.rng.f64_step("cli_p4_fix_x_mm", 20.0, 36.0, 2.0),
        world.rng.f64_step("cli_p4_fix_y_mm", 14.0, 26.0, 2.0),
        world.rng.f64_step("cli_p4_fix_z_mm", 6.0, 12.0, 1.0),
    ];
    let bytes = build_parametric_plate_step("custom_fixture.step", dims, 0.0, &[], &[], false)?
        .into_bytes();
    let sha = compute_sha256_hex(&bytes);
    world
        .model_files
        .insert("custom_fixture.step".to_string(), bytes);
    let mut project = world.edit_project_doc()?;
    let mut entry = ModelEntry::new("fixture_model_cli", "custom_fixture.step", &sha);
    entry.role = ModelRole::Fixture;
    project.models.push(entry);
    let setup = require_state!(project.setups.first_mut(), "primary setup");
    setup.fixtures.push(FixtureBody {
        id: CUSTOM_FIXTURE_ID.to_string(),
        name: "Custom Fixture Block".to_string(),
        enabled: true,
        clearance_margin: ParamLength::from_mm(1.5),
        allowed_overcut: ParamLength::from_mm(0.0),
        kind: FixtureKind::ImportedModel {
            model_id: "fixture_model_cli".to_string(),
            offset_wcs: [
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(-10.0),
            ],
            rotate_deg: [0.0; 3],
        },
        color_rgba: None,
    });
    Ok(())
}

// ── Helpers & Non-Trivial Handlers ───────────────────────────────────────────────────────────────

fn find_declared_gcode(world: &BddWorld, label: &str) -> Result<String, StepError> {
    world
        .simulation
        .backplot
        .pending_programs
        .iter()
        .find(|p| p.label == label)
        .map(|p| p.gcode_text.clone())
        .ok_or_else(|| StepError::MissingState(format!("declared G-code program '{label}'")))
}

fn resolve_pocket_face_id(world: &BddWorld) -> Result<u32, StepError> {
    if let Some(proj) = world.project_doc()
        && let Some(op) = proj.setups.first().and_then(|s| s.operations.first())
    {
        for sel in &op.selections {
            if let GeometrySelectionItem::PlanarFace { binding } = sel {
                return Ok(binding.last_index);
            }
        }
    }
    let cad = require_state!(world.cad_doc.as_ref());
    cad.faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.9))
        .map(|f| f.id.0)
        .ok_or_else(|| StepError::MissingState("planar pocket face".to_string()))
}

fn verify_machine_swap_reload_identical(world: &mut BddWorld) -> Result<(), StepError> {
    let original = world.require_project()?;
    let reloaded = require_state!(world.project_state.reloaded_project.as_ref());
    verify_project_roundtrip_deterministic(
        original,
        reloaded,
        &world.project_state.saved_toml,
        &world.project_state.resaved_toml,
    )?;
    ensure_step!(
        reloaded.effective_machine_id() == original.effective_machine_id(),
        "reloaded machine '{}' != saved '{}'",
        reloaded.effective_machine_id(),
        original.effective_machine_id()
    );
    Ok(())
}

fn dispatch_project_parity<F>(world: &mut BddWorld, build: F) -> Result<CliParityOutcome, StepError>
where
    F: for<'a> FnOnce(
        &'a chip_project::ProjectDocument,
        Option<(&'a str, &'a [u8])>,
        &'a std::collections::BTreeMap<String, Vec<u8>>,
    ) -> CliParityAction<'a>,
{
    let project = require_state!(world.project_doc().cloned(), "project");
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let outcome =
        world
            .driver
            .cli_run_parity_action(build(&project, model_bytes, &world.model_files))?;
    world.mark_driver_exercised();
    Ok(outcome)
}

fn store_parity_outcome(world: &mut BddWorld, outcome: CliParityOutcome) -> Result<(), StepError> {
    match outcome {
        CliParityOutcome::ProjectSetup(cap, final_proj) => {
            world.install_project(final_proj);
            world.cli_full_parity.project_setup = Some(cap);
        }
        CliParityOutcome::SetupCrud(cap, final_proj) => {
            world.install_project(final_proj);
            world.cli_full_parity.setup_crud = Some(cap);
        }
        CliParityOutcome::OpKeepout(cap, final_proj) => {
            world.install_project(final_proj);
            world.cli_full_parity.op_keepout = Some(cap);
        }
        CliParityOutcome::ToolsCrud(cap, final_proj) => {
            world.install_project(final_proj);
            world.cli_full_parity.tools_crud = Some(cap);
        }
        CliParityOutcome::WorkholdingSamples(cap, maybe_proj) => {
            if let Some(p) = maybe_proj {
                world.install_project(p);
            }
            world.cli_full_parity.workholding_samples = Some(cap);
        }
        CliParityOutcome::VerifyGcode(cap) => world.cli_full_parity.verify_gcode = Some(cap),
        CliParityOutcome::ValidateSimMeasure(cap, report) => {
            if report.is_some() {
                world.cam_2d.validation_report = report;
            }
            world.cli_full_parity.validate_sim_measure = Some(cap);
        }
    }
    Ok(())
}

fn dispatch_project_parity_with_bytes<F>(
    world: &mut BddWorld,
    extra: &[u8],
    build: F,
) -> Result<(), StepError>
where
    F: for<'a> FnOnce(
        &'a chip_project::ProjectDocument,
        Option<(&'a str, &'a [u8])>,
        &'a std::collections::BTreeMap<String, Vec<u8>>,
        &'a [u8],
    ) -> CliParityAction<'a>,
{
    let project = require_state!(world.project_doc().cloned(), "project");
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let outcome = world.driver.cli_run_parity_action(build(
        &project,
        model_bytes,
        &world.model_files,
        extra,
    ))?;
    world.mark_driver_exercised();
    store_parity_outcome(world, outcome)
}

fn when_cli_model_add(world: &mut BddWorld) -> Result<(), StepError> {
    let dims = [
        world.rng.f64_step("cli_p1_sec_x_mm", 28.0, 44.0, 2.0),
        world.rng.f64_step("cli_p1_sec_y_mm", 20.0, 34.0, 2.0),
        world.rng.f64_step("cli_p1_sec_z_mm", 8.0, 14.0, 1.0),
    ];
    let step = build_parametric_plate_step("secondary_part.step", dims, 0.0, &[], &[], false)?;
    dispatch_project_parity_with_bytes(
        world,
        step.as_bytes(),
        |project, model_bytes, extra_model_files, secondary_step_bytes| CliParityAction::ModelAdd {
            project,
            model_bytes,
            extra_model_files,
            secondary_step_bytes,
        },
    )
}

fn when_cli_fixture_attach(world: &mut BddWorld) -> Result<(), StepError> {
    let dims = [
        world.rng.f64_step("cli_p4_fix_x_mm", 20.0, 36.0, 2.0),
        world.rng.f64_step("cli_p4_fix_y_mm", 14.0, 26.0, 2.0),
        world.rng.f64_step("cli_p4_fix_z_mm", 6.0, 12.0, 1.0),
    ];
    let step = build_parametric_plate_step("custom_fixture.step", dims, 0.0, &[], &[], false)?;
    dispatch_project_parity_with_bytes(
        world,
        step.as_bytes(),
        |project, model_bytes, extra_model_files, fixture_step_bytes| {
            CliParityAction::FixtureAttach {
                project,
                model_bytes,
                extra_model_files,
                fixture_step_bytes,
            }
        },
    )
}

fn when_cli_measure_bores(world: &mut BddWorld) -> Result<(), StepError> {
    let (expected_d1, expected_d2, expected_spacing) = world
        .cad_state
        .measurement
        .as_ref()
        .map(|m| {
            (
                m.bore1_diameter_mm,
                m.bore2_diameter_mm,
                m.expected_spacing_mm,
            )
        })
        .unwrap_or((10.0, 8.0, 32.0));
    let outcome = world
        .driver
        .cli_run_parity_action(CliParityAction::MeasureBores {
            expected_d1,
            expected_d2,
            expected_spacing,
        })?;
    world.mark_driver_exercised();
    store_parity_outcome(world, outcome)
}
