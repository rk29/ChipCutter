//! Decomposed MCP executor BDD steps for
//! `behavior/automation/mcp_executor_edge_coverage.feature`.
//!
//! Routes 100% through `world.driver.mcp_execute_edge_workflow(...)`. Non-MCP drivers
//! (`InProcess`, `Cli`, `Gui`) return `StepError::NotApplicableToDriver`.

use chip_math::ParamLength;
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};

use crate::{
    driver::{
        McpBackplotStockCapture, McpEdgeWorkflowOutcome, McpEdgeWorkflowRequest,
        McpExtendedSimProbesCapture, McpFixtureCatalogEntry, McpProfilesLifecycleCapture,
        McpRotarySetupPoseCapture, McpSketchAuthoringCapture, McpWizardOutcomeEntry,
    },
    registry::{StepError, StepRegistry},
    steps::params::{
        CliCustomProfileAction, McpBackplotStockKind, McpEdgeRejectCase, McpProfileDomain,
        McpRotaryPoseAction, McpSimProbeAction, McpSketchEditAction, WorkholdingFixturePreset,
        WorkholdingWizardKind,
    },
    template::StepArgs,
    world::BddWorld,
};

/// Mutable per-scenario state slot on [`BddWorld`] for `mcp_executor_edge_coverage.feature`.
#[derive(Debug, Clone, Default)]
pub struct McpEdgeCoverageState {
    pub rotary_pose: Option<McpRotarySetupPoseCapture>,
    pub placed_fixtures: Vec<McpFixtureCatalogEntry>,
    pub wizard_runs: Vec<McpWizardOutcomeEntry>,
    pub sketch_authoring: Option<McpSketchAuthoringCapture>,
    pub profiles_lifecycle: Option<McpProfilesLifecycleCapture>,
    pub backplot_runs: Vec<McpBackplotStockCapture>,
    pub sim_probes: Option<McpExtendedSimProbesCapture>,
    pub last_rejection: Option<(bool, String)>,
}

macro_rules! mcp_edge_when {
    ($req:ident => $out:ident, $slot:ident) => {
        |world: &mut BddWorld| {
            let outcome =
                run_edge_workflow(world, |project, model_bytes| McpEdgeWorkflowRequest::$req {
                    project,
                    model_bytes,
                })?;
            match outcome {
                McpEdgeWorkflowOutcome::$out(cap) => {
                    world.mcp_edge_coverage.$slot = Some(cap);
                    Ok(())
                }
                other => Err(StepError::Execution(format!(
                    "unexpected outcome: {other:?}"
                ))),
            }
        }
    };
    (reject: $req:ident) => {
        |world: &mut BddWorld| {
            let outcome =
                run_edge_workflow(world, |project, model_bytes| McpEdgeWorkflowRequest::$req {
                    project,
                    model_bytes,
                })?;
            match outcome {
                McpEdgeWorkflowOutcome::RejectionObserved { rejected, detail } => {
                    world.mcp_edge_coverage.last_rejection = Some((rejected, detail));
                    Ok(())
                }
                other => Err(StepError::Execution(format!(
                    "unexpected outcome: {other:?}"
                ))),
            }
        }
    };
    (seed: $req:ident) => {
        |world: &mut BddWorld| {
            let _ = world
                .driver
                .mcp_execute_edge_workflow(McpEdgeWorkflowRequest::$req)?;
            world.mark_driver_exercised();
            Ok(())
        }
    };
    (profile: $req:ident) => {
        |world: &mut BddWorld| dispatch_profile(world, McpEdgeWorkflowRequest::$req)
    };
}

/// Registers all `mcp_executor_edge_coverage.feature` step bindings on `reg`.
pub fn register(reg: &mut StepRegistry) {
    // ── Rotary, WCS, Poses ───────────────────────────────────────────────────────────────────────
    reg.when_param(
        "I run automation setup pose {action:McpRotaryPoseAction}",
        |w: &mut BddWorld, action: McpRotaryPoseAction| {
            let outcome = run_edge_workflow(w, |project, model_bytes| match action {
                McpRotaryPoseAction::RotaryCylinder => {
                    McpEdgeWorkflowRequest::ConfigureRotaryAndCylinderStock {
                        project,
                        model_bytes,
                    }
                }
                McpRotaryPoseAction::WcsDatums => McpEdgeWorkflowRequest::ConfigureWcsDatums {
                    project,
                    model_bytes,
                },
                McpRotaryPoseAction::RigidPoses => McpEdgeWorkflowRequest::ConfigureRigidPoses {
                    project,
                    model_bytes,
                },
                McpRotaryPoseAction::InvalidRotaryAxis => {
                    McpEdgeWorkflowRequest::RejectInvalidRotaryAxis {
                        project,
                        model_bytes,
                    }
                }
            })?;
            match outcome {
                McpEdgeWorkflowOutcome::RotaryStockWcsPoses(cap) => {
                    w.mcp_edge_coverage.rotary_pose = Some(cap);
                    Ok(())
                }
                other => Err(StepError::Execution(format!(
                    "unexpected outcome: {other:?}"
                ))),
            }
        },
    );
    reg.then_param(
        "local automation confirms setup pose {action:McpRotaryPoseAction}",
        |w: &mut BddWorld, action: McpRotaryPoseAction| {
            let cap = require_state!(w.mcp_edge_coverage.rotary_pose.as_ref());
            match action {
                McpRotaryPoseAction::RotaryCylinder => verify_mcp_rotary_and_cylinder(cap),
                McpRotaryPoseAction::WcsDatums => verify_mcp_wcs_datums(cap),
                McpRotaryPoseAction::RigidPoses => verify_mcp_rigid_poses(cap),
                McpRotaryPoseAction::InvalidRotaryAxis => {
                    verify_mcp_invalid_rotary_axis_rejected(cap)
                }
            }
        },
    );

    // ── Fixtures, Wizards, & Structured Rejections ───────────────────────────────────────────────
    reg.when_param(
        "I place a {kind:WorkholdingFixturePreset} fixture through local automation",
        |world: &mut BddWorld, kind: WorkholdingFixturePreset| match run_edge_workflow(
            world,
            |project, model_bytes| McpEdgeWorkflowRequest::PlaceFixtureCatalog {
                project,
                model_bytes,
                fixture_kind: kind,
            },
        )? {
            McpEdgeWorkflowOutcome::FixturePlaced(entry) => {
                world.mcp_edge_coverage.placed_fixtures.push(entry);
                Ok(())
            }
            other => Err(StepError::Execution(format!(
                "unexpected outcome: {other:?}"
            ))),
        },
    );
    reg.then_param(
        "local automation lists the placed {kind:WorkholdingFixturePreset} fixture with geometric telemetry",
        then_single_fixture_verified,
    );
    reg.when_param(
        "I run the {wizard:WorkholdingWizardKind} workholding wizard through local automation",
        |world: &mut BddWorld, wizard: WorkholdingWizardKind| match run_edge_workflow(
            world,
            |project, model_bytes| McpEdgeWorkflowRequest::RunWorkholdingWizard {
                project,
                model_bytes,
                wizard_kind: wizard,
            },
        )? {
            McpEdgeWorkflowOutcome::WizardRan(entry) => {
                world.mcp_edge_coverage.wizard_runs.push(entry);
                Ok(())
            }
            other => Err(StepError::Execution(format!(
                "unexpected outcome: {other:?}"
            ))),
        },
    );
    reg.then_param(
        "the {wizard:WorkholdingWizardKind} workholding wizard creates a second setup with verified geometry and exports",
        then_single_wizard_verified,
    );
    reg.when_param(
        "I submit {case:McpEdgeRejectCase} through local automation",
        |w: &mut BddWorld, case: McpEdgeRejectCase| {
            let outcome = run_edge_workflow(w, |project, model_bytes| match case {
                McpEdgeRejectCase::InvalidWorkholdingFixture => {
                    McpEdgeWorkflowRequest::RejectInvalidFixture {
                        project,
                        model_bytes,
                    }
                }
                McpEdgeRejectCase::UnknownWorkholdingWizard => {
                    McpEdgeWorkflowRequest::RejectUnknownWizard {
                        project,
                        model_bytes,
                    }
                }
                McpEdgeRejectCase::InvalidBackplotStock => {
                    McpEdgeWorkflowRequest::RejectInvalidBackplotInput {
                        project,
                        model_bytes,
                    }
                }
            })?;
            match outcome {
                McpEdgeWorkflowOutcome::RejectionObserved { rejected, detail } => {
                    w.mcp_edge_coverage.last_rejection = Some((rejected, detail));
                    Ok(())
                }
                other => Err(StepError::Execution(format!(
                    "unexpected outcome: {other:?}"
                ))),
            }
        },
    );
    reg.then_param(
        "local automation returns a structured error for {case:McpEdgeRejectCase}",
        |w: &mut BddWorld, _case: McpEdgeRejectCase| then_last_rejection_observed(w),
    );

    // ── Parametric Sketches ──────────────────────────────────────────────────────────────────────
    reg.given(
        "a two-entity parametric sketch exists in the project",
        given_two_entity_parametric_sketch,
    );
    reg.when(
        "I author parametric sketch primitives through local automation",
        mcp_edge_when!(AuthorSketchPrimitives => ParametricSketches, sketch_authoring),
    );
    reg.then(
        "local automation reports all 8 authored sketch entities",
        then_slot!(mcp_edge_coverage.sketch_authoring, obs: "sketch_entities" => |c| c.inspected_entity_count.to_string(), verify_mcp_sketch_entities_authored),
    );
    reg.then(
        "local automation reports at least 1 closed sketch region",
        then_slot!(mcp_edge_coverage.sketch_authoring, obs: "sketch_regions" => |c| c.region_count_after_rebuild.to_string(), verify_mcp_sketch_regions_closed),
    );
    reg.when_param(
        "I run automation sketch edit {action:McpSketchEditAction}",
        |w: &mut BddWorld, action: McpSketchEditAction| {
            let outcome = run_edge_workflow(w, |project, model_bytes| match action {
                McpSketchEditAction::TranslateCircle => McpEdgeWorkflowRequest::MoveSketchCircle {
                    project,
                    model_bytes,
                },
                McpSketchEditAction::SetConstruction => {
                    McpEdgeWorkflowRequest::ToggleSketchCircleConstruction {
                        project,
                        model_bytes,
                    }
                }
                McpSketchEditAction::ExtractFeatures => {
                    McpEdgeWorkflowRequest::ExtractSketchFeatures {
                        project,
                        model_bytes,
                    }
                }
                McpSketchEditAction::RemoveCircle => McpEdgeWorkflowRequest::RemoveSketchCircle {
                    project,
                    model_bytes,
                },
                McpSketchEditAction::RemoveSketch => {
                    McpEdgeWorkflowRequest::RemoveParametricSketch {
                        project,
                        model_bytes,
                    }
                }
            })?;
            match outcome {
                McpEdgeWorkflowOutcome::ParametricSketches(cap) => {
                    w.mcp_edge_coverage.sketch_authoring = Some(cap);
                    Ok(())
                }
                other => Err(StepError::Execution(format!(
                    "unexpected outcome: {other:?}"
                ))),
            }
        },
    );
    reg.then_param(
        "local automation confirms sketch edit {action:McpSketchEditAction}",
        |w: &mut BddWorld, action: McpSketchEditAction| {
            let cap = require_state!(w.mcp_edge_coverage.sketch_authoring.as_ref());
            match action {
                McpSketchEditAction::TranslateCircle => verify_mcp_sketch_circle_moved(cap),
                McpSketchEditAction::SetConstruction => verify_mcp_sketch_circle_construction(cap),
                McpSketchEditAction::ExtractFeatures => verify_mcp_sketch_features_extracted(cap),
                McpSketchEditAction::RemoveCircle => verify_mcp_sketch_circle_removed(cap),
                McpSketchEditAction::RemoveSketch => verify_mcp_parametric_sketch_removed(cap),
            }
        },
    );

    // ── Specialty Cutters & Profiles ─────────────────────────────────────────────────────────────
    reg.when(
        "I add specialty cutters through local automation",
        mcp_edge_when!(AddSpecialtyCutters => ToolsMachinesPosts, profiles_lifecycle),
    );
    reg.then(
        "all 5 specialty cutters and global cutter inspection persist",
        then_slot!(mcp_edge_coverage.profiles_lifecycle, obs: "specialty_cutters" => |c| c.added_cutter_kinds.len().to_string(), verify_mcp_specialty_cutters_added),
    );
    reg.when(
        "I edit the project cutter through local automation",
        mcp_edge_when!(EditProjectCutterAndPreset => ToolsMachinesPosts, profiles_lifecycle),
    );
    reg.then(
        "the edited project cutter name and stickout persist in local automation",
        then_slot!(mcp_edge_coverage.profiles_lifecycle, obs: "project_cutter_edited" => |c| c.tool_edited_duplicated_and_preset_added.to_string(), verify_mcp_project_cutter_edited),
    );
    reg.given_param(
        "a custom {domain:McpProfileDomain} profile exists in the automation config directory",
        |w, domain: McpProfileDomain| {
            let req = match domain {
                McpProfileDomain::Machine => McpEdgeWorkflowRequest::SeedCustomMachineProfile,
                McpProfileDomain::Post => McpEdgeWorkflowRequest::SeedCustomPostProfile,
            };
            let _ = w.driver.mcp_execute_edge_workflow(req)?;
            w.mark_driver_exercised();
            Ok(())
        },
    );
    reg.given_param(
        "an exported custom {domain:McpProfileDomain} profile file exists on disk",
        |w, domain: McpProfileDomain| {
            let req = match domain {
                McpProfileDomain::Machine => McpEdgeWorkflowRequest::SeedExportedMachineProfile,
                McpProfileDomain::Post => McpEdgeWorkflowRequest::SeedExportedPostProfile,
            };
            let _ = w.driver.mcp_execute_edge_workflow(req)?;
            w.mark_driver_exercised();
            Ok(())
        },
    );
    reg.when_template(
        "I run custom {domain:McpProfileDomain} profile {action:CliCustomProfileAction} through local automation",
        |w: &mut BddWorld, args: &StepArgs| {
            let domain: McpProfileDomain = args.param("domain")?;
            let action: CliCustomProfileAction = args.param("action")?;
            let req = match (domain, action) {
                (McpProfileDomain::Machine, CliCustomProfileAction::Clone) => {
                    McpEdgeWorkflowRequest::CloneCustomMachineProfile
                }
                (McpProfileDomain::Machine, CliCustomProfileAction::Edit) => {
                    McpEdgeWorkflowRequest::EditCustomMachineProfile
                }
                (McpProfileDomain::Machine, CliCustomProfileAction::Export) => {
                    McpEdgeWorkflowRequest::ExportCustomMachineProfile
                }
                (McpProfileDomain::Machine, CliCustomProfileAction::Delete) => {
                    McpEdgeWorkflowRequest::DeleteCustomMachineProfile
                }
                (McpProfileDomain::Machine, CliCustomProfileAction::Import) => {
                    McpEdgeWorkflowRequest::ImportCustomMachineProfile
                }
                (McpProfileDomain::Post, CliCustomProfileAction::Clone) => {
                    McpEdgeWorkflowRequest::CloneCustomPostProfile
                }
                (McpProfileDomain::Post, CliCustomProfileAction::Edit) => {
                    McpEdgeWorkflowRequest::EditCustomPostProfile
                }
                (McpProfileDomain::Post, CliCustomProfileAction::Export) => {
                    McpEdgeWorkflowRequest::ExportCustomPostProfile
                }
                (McpProfileDomain::Post, CliCustomProfileAction::Delete) => {
                    McpEdgeWorkflowRequest::DeleteCustomPostProfile
                }
                (McpProfileDomain::Post, CliCustomProfileAction::Import) => {
                    McpEdgeWorkflowRequest::ImportCustomPostProfile
                }
            };
            dispatch_profile(w, req)
        },
    );
    reg.then_template(
        "local automation confirms custom {domain:McpProfileDomain} profile {action:CliCustomProfileAction}",
        |w: &mut BddWorld, args: &StepArgs| {
            let domain: McpProfileDomain = args.param("domain")?;
            let action: CliCustomProfileAction = args.param("action")?;
            let cap = require_state!(w.mcp_edge_coverage.profiles_lifecycle.as_ref());
            match (domain, action) {
                (
                    McpProfileDomain::Machine,
                    CliCustomProfileAction::Clone | CliCustomProfileAction::Import,
                ) => verify_mcp_custom_machine_listed(cap),
                (McpProfileDomain::Machine, CliCustomProfileAction::Edit) => {
                    verify_mcp_custom_machine_updated(cap)
                }
                (McpProfileDomain::Machine, CliCustomProfileAction::Export) => {
                    verify_mcp_custom_machine_exported(cap)
                }
                (McpProfileDomain::Machine, CliCustomProfileAction::Delete) => {
                    verify_mcp_custom_machine_absent(cap)
                }
                (
                    McpProfileDomain::Post,
                    CliCustomProfileAction::Clone | CliCustomProfileAction::Import,
                ) => verify_mcp_custom_post_listed(cap),
                (McpProfileDomain::Post, CliCustomProfileAction::Edit) => {
                    verify_mcp_custom_post_updated(cap)
                }
                (McpProfileDomain::Post, CliCustomProfileAction::Export) => {
                    verify_mcp_custom_post_exported(cap)
                }
                (McpProfileDomain::Post, CliCustomProfileAction::Delete) => {
                    verify_mcp_custom_post_absent(cap)
                }
            }
        },
    );
    reg.when_param(
        "I attempt to edit a built-in {domain:McpProfileDomain} profile through local automation",
        |w, domain: McpProfileDomain| {
            dispatch_profile(
                w,
                match domain {
                    McpProfileDomain::Machine => McpEdgeWorkflowRequest::RejectBuiltinMachineEdit,
                    McpProfileDomain::Post => McpEdgeWorkflowRequest::RejectBuiltinPostEdit,
                },
            )
        },
    );
    reg.then_param(
        "local automation refuses the built-in {domain:McpProfileDomain} profile edit",
        |w, domain: McpProfileDomain| {
            let cap = require_state!(w.mcp_edge_coverage.profiles_lifecycle.as_ref());
            match domain {
                McpProfileDomain::Machine => verify_mcp_builtin_machine_edit_refused(cap),
                McpProfileDomain::Post => verify_mcp_builtin_post_edit_refused(cap),
            }
        },
    );

    // ── External G-Code Backplot ─────────────────────────────────────────────────────────────────
    reg.when_param(
        "I verify an external G-code program with {stock:McpBackplotStockKind} stock through local automation",
        |world: &mut BddWorld, stock: McpBackplotStockKind| {
            match run_edge_workflow(world, |project, model_bytes| {
                McpEdgeWorkflowRequest::VerifyBackplotStockKind {
                    project,
                    model_bytes,
                    stock_kind: stock,
                }
            })? {
                McpEdgeWorkflowOutcome::BackplotVerified(cap) => {
                    world.mcp_edge_coverage.backplot_runs.push(cap);
                    Ok(())
                }
                other => Err(StepError::Execution(format!("unexpected outcome: {other:?}"))),
            }
        },
    );
    reg.then_param(
        "local automation passes backplot verification for {stock:McpBackplotStockKind} stock and exports a non-empty stock STL",
        then_single_backplot_verified,
    );

    // ── Extended Stock Simulation Probes, Holding Tabs, and STL Export ───────────────────────────
    reg.when_param(
        "I run automation simulation {action:McpSimProbeAction}",
        |w: &mut BddWorld, action: McpSimProbeAction| {
            let outcome = run_edge_workflow(w, |project, model_bytes| match action {
                McpSimProbeAction::RayProbesAndSmooth => {
                    McpEdgeWorkflowRequest::SimRayProbesAndSmoothPreview {
                        project,
                        model_bytes,
                    }
                }
                McpSimProbeAction::HoldingTabBridges => {
                    McpEdgeWorkflowRequest::SimHoldingTabVerification {
                        project,
                        model_bytes,
                    }
                }
                McpSimProbeAction::ExportStockStl => {
                    McpEdgeWorkflowRequest::SimExportMachinedStockStl {
                        project,
                        model_bytes,
                    }
                }
            })?;
            match outcome {
                McpEdgeWorkflowOutcome::ExtendedSimProbes(cap) => {
                    w.mcp_edge_coverage.sim_probes = Some(cap);
                    Ok(())
                }
                other => Err(StepError::Execution(format!(
                    "unexpected outcome: {other:?}"
                ))),
            }
        },
    );
    reg.then_param(
        "local automation confirms simulation {action:McpSimProbeAction}",
        |w: &mut BddWorld, action: McpSimProbeAction| {
            let cap = require_state!(w.mcp_edge_coverage.sim_probes.as_ref());
            match action {
                McpSimProbeAction::RayProbesAndSmooth => verify_mcp_sim_ray_probes_smooth(cap),
                McpSimProbeAction::HoldingTabBridges => verify_mcp_sim_holding_tabs(cap),
                McpSimProbeAction::ExportStockStl => verify_mcp_sim_export_stock_stl(cap),
            }
        },
    );
}

// ── Helper Dispatch & Fixture Setup ──────────────────────────────────────────────────────────────

fn run_edge_workflow<F>(
    world: &mut BddWorld,
    build_req: F,
) -> Result<McpEdgeWorkflowOutcome, StepError>
where
    F: for<'a> FnOnce(
        &'a chip_project::ProjectDocument,
        Option<(&'a str, &'a [u8])>,
    ) -> McpEdgeWorkflowRequest<'a>,
{
    let project_clone = require_state!(world.project_doc().cloned(), "project");
    let owned_model = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.clone(), b.clone()));
    let mb = owned_model
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let outcome = world
        .driver
        .mcp_execute_edge_workflow(build_req(&project_clone, mb))?;
    world.mark_driver_exercised();
    Ok(outcome)
}

fn dispatch_profile(
    world: &mut BddWorld,
    req: McpEdgeWorkflowRequest<'static>,
) -> Result<(), StepError> {
    match world.driver.mcp_execute_edge_workflow(req)? {
        McpEdgeWorkflowOutcome::ToolsMachinesPosts(cap) => {
            world.mark_driver_exercised();
            world.mcp_edge_coverage.profiles_lifecycle = Some(cap);
            Ok(())
        }
        other => Err(StepError::Execution(format!(
            "unexpected outcome: {other:?}"
        ))),
    }
}

fn given_two_entity_parametric_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world.edit_project_doc()?;
    let setup_id = project
        .setups
        .first()
        .map(|s| s.id.clone())
        .unwrap_or_else(|| "setup_1".to_string());
    let mut sk = SketchLayer::new("sk_r1_edit", "Edit Target Sketch", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "e_r1_rect".to_string(),
        name: "Outer Rect".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            x: ParamLength::from_mm(-15.0),
            y: ParamLength::from_mm(-10.0),
            width: ParamLength::from_mm(30.0),
            height: ParamLength::from_mm(20.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
            anchor: RectAnchorMode::FrontLeft,
        },
    });
    sk.entities.push(SketchEntityEntry {
        id: "e_r1_circle".to_string(),
        name: "Center Circle".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Circle {
            center_x: ParamLength::from_mm(0.0),
            center_y: ParamLength::from_mm(0.0),
            center_xy: None,
            diameter: ParamLength::from_mm(8.0),
        },
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);
    Ok(())
}

// ── Public Focused Pure Verifiers ────────────────────────────────────────────────────────────────

define_capture_verifiers! {
    pub fn verify_mcp_rotary_and_cylinder(cap: &McpRotarySetupPoseCapture) =>
        cap.rotary_enabled && cap.rotary_axis_updated && cap.cylinder_stock_reported,
        "rotary/cylinder check failed: {cap:?}";
    pub fn verify_mcp_wcs_datums(cap: &McpRotarySetupPoseCapture) =>
        cap.wcs_modes_applied >= 2,
        "expected >= 2 WCS modes applied, got {}", cap.wcs_modes_applied;
    pub fn verify_mcp_rigid_poses(cap: &McpRotarySetupPoseCapture) =>
        cap.model_pose_applied && cap.part_pose_applied,
        "model/part pose check failed: {cap:?}";
    pub fn verify_mcp_invalid_rotary_axis_rejected(cap: &McpRotarySetupPoseCapture) =>
        cap.invalid_rotary_axis_rejected,
        "invalid rotary axis was not rejected by setup_set_rotary";

    pub fn verify_mcp_sketch_entities_authored(cap: &McpSketchAuthoringCapture) =>
        cap.authored_entity_kinds.len() >= 8 && cap.inspected_entity_count >= 8,
        "expected >= 8 authored sketch entities: {cap:?}";
    pub fn verify_mcp_sketch_regions_closed(cap: &McpSketchAuthoringCapture) =>
        cap.region_count_after_rebuild != 0,
        "expected >= 1 closed sketch region: {cap:?}";
    pub fn verify_mcp_sketch_circle_moved(cap: &McpSketchAuthoringCapture) =>
        cap.moved_entity_count != 0,
        "expected translated sketch entity count >= 1: {cap:?}";
    pub fn verify_mcp_sketch_circle_construction(cap: &McpSketchAuthoringCapture) =>
        cap.construction_toggled,
        "expected sketch entity construction mode enabled: {cap:?}";
    pub fn verify_mcp_sketch_features_extracted(cap: &McpSketchAuthoringCapture) =>
        cap.extracted_feature_count != 0,
        "expected >= 1 extracted sketch feature: {cap:?}";
    pub fn verify_mcp_sketch_circle_removed(cap: &McpSketchAuthoringCapture) =>
        cap.entity_removed,
        "expected removed sketch circle entity absent from inspection: {cap:?}";
    pub fn verify_mcp_parametric_sketch_removed(cap: &McpSketchAuthoringCapture) =>
        cap.sketch_removed,
        "expected removed parametric sketch absent from sketch listing: {cap:?}";

    pub fn verify_mcp_specialty_cutters_added(cap: &McpProfilesLifecycleCapture) =>
        cap.added_cutter_kinds.len() >= 5 && cap.global_tool_added_and_inspected,
        "specialty cutter registration failed: {cap:?}";
    pub fn verify_mcp_project_cutter_edited(cap: &McpProfilesLifecycleCapture) =>
        cap.tool_edited_duplicated_and_preset_added,
        "project cutter edit/preset verification failed: {cap:?}";
    pub fn verify_mcp_custom_machine_listed(cap: &McpProfilesLifecycleCapture) =>
        cap.machine_listed,
        "expected custom machine profile to be listed in machine catalog";
    pub fn verify_mcp_custom_machine_updated(cap: &McpProfilesLifecycleCapture) =>
        cap.machine_updated,
        "expected custom machine profile edit to report updated machine ID";
    pub fn verify_mcp_custom_machine_exported(cap: &McpProfilesLifecycleCapture) =>
        cap.machine_exported_exists,
        "expected exported custom machine profile file on disk";
    pub fn verify_mcp_custom_machine_absent(cap: &McpProfilesLifecycleCapture) =>
        cap.machine_absent,
        "expected deleted custom machine profile to be absent from machine catalog";
    pub fn verify_mcp_custom_post_listed(cap: &McpProfilesLifecycleCapture) =>
        cap.post_listed,
        "expected custom post profile to be listed in post catalog";
    pub fn verify_mcp_custom_post_updated(cap: &McpProfilesLifecycleCapture) =>
        cap.post_updated,
        "expected custom post profile edit to report updated post ID";
    pub fn verify_mcp_custom_post_exported(cap: &McpProfilesLifecycleCapture) =>
        cap.post_exported_exists,
        "expected exported custom post profile file on disk";
    pub fn verify_mcp_custom_post_absent(cap: &McpProfilesLifecycleCapture) =>
        cap.post_absent,
        "expected deleted custom post profile to be absent from post catalog";
    pub fn verify_mcp_builtin_machine_edit_refused(cap: &McpProfilesLifecycleCapture) =>
        cap.builtin_machine_edit_rejected,
        "expected built-in machine profile edit to be refused";
    pub fn verify_mcp_builtin_post_edit_refused(cap: &McpProfilesLifecycleCapture) =>
        cap.builtin_post_edit_rejected,
        "expected built-in post profile edit to be refused";
    #[cfg(test)]
    pub fn verify_mcp_custom_machine_profile(cap: &McpProfilesLifecycleCapture) =>
        cap.machine_clone_edit_export_import_ok,
        "custom machine profile clone/edit/export/import failed";
    #[cfg(test)]
    pub fn verify_mcp_custom_post_profile(cap: &McpProfilesLifecycleCapture) =>
        cap.post_clone_edit_export_import_ok,
        "custom post profile clone/edit/export/import failed";

    pub fn verify_mcp_sim_ray_probes_smooth(cap: &McpExtendedSimProbesCapture) =>
        cap.tridexel_ray_probe_non_empty
            && cap.heightmap_ray_probe_non_empty
            && cap.smooth_preview_reported,
        "expected non-empty ray probes on both engines and smooth preview metrics: {cap:?}";
    pub fn verify_mcp_sim_holding_tabs(cap: &McpExtendedSimProbesCapture) =>
        cap.verified_tab_count != 0 && cap.tabs_passed,
        "holding-tab bridge verification failed: {cap:?}";
    pub fn verify_mcp_sim_export_stock_stl(cap: &McpExtendedSimProbesCapture) =>
        cap.exported_stl_triangles != 0 && cap.exported_stl_exists && cap.report_file_exists,
        "machined stock STL or report export failed: {cap:?}";
}

define_capture_verifiers! {
    pub fn verify_mcp_single_fixture(kind: WorkholdingFixturePreset, entry: &McpFixtureCatalogEntry) => entry.kind == kind
            && !entry.fixture_id.trim().is_empty()
            && entry.has_telemetry_or_plate_fields
            && entry.listed_in_workholding_list, "fixture catalog entry failed verification for {kind:?}: {entry:?}";
    pub fn verify_mcp_single_wizard(wizard: WorkholdingWizardKind, entry: &McpWizardOutcomeEntry) => entry.wizard == wizard
            && entry.setup_count_after >= 2
            && !entry.created_setup_id.as_deref().unwrap_or("").is_empty()
            && entry.pin_or_pocket_verified
            && entry.exported_stl_files_exist, "workholding wizard entry failed verification for {wizard:?}: {entry:?}";
}

pub fn verify_mcp_single_backplot(
    stock: McpBackplotStockKind,
    r: &McpBackplotStockCapture,
) -> Result<(), StepError> {
    let expected_kind = match stock {
        McpBackplotStockKind::ExplicitBox | McpBackplotStockKind::CenteredBox => "box",
        McpBackplotStockKind::CylindricalBar => "cylinder",
    };
    ensure_step!(
        r.stock_kind == stock
            && r.passed
            && r.resolved_stock_kind == expected_kind
            && r.resolved_tool_count != 0
            && r.exported_stl_triangles != 0
            && r.exported_stl_exists
            && r.report_file_exists,
        "backplot stock run failed (expected kind='{expected_kind}'): {r:?}"
    );
    Ok(())
}

define_capture_verifiers! {
    pub fn verify_mcp_rejection_observed(rejected: bool, detail: &str) => rejected && !detail.trim().is_empty(), "expected structured rejection error, got rejected={rejected} detail='{detail}'";
}

// ── Backwards-Compatible Aggregate Verifiers (used by unit tests) ────────────────────────────────

define_composite_verifiers! {
    #[cfg(test)]
    pub fn verify_mcp_sketch_primitives(cap: &McpSketchAuthoringCapture) =>
        [verify_mcp_sketch_entities_authored, verify_mcp_sketch_regions_closed];
    #[cfg(test)]
    pub fn verify_mcp_sketch_edits(cap: &McpSketchAuthoringCapture) => [
        verify_mcp_sketch_circle_moved,
        verify_mcp_sketch_circle_construction,
        verify_mcp_sketch_features_extracted,
        verify_mcp_sketch_circle_removed,
        verify_mcp_parametric_sketch_removed,
    ];
    #[cfg(test)]
    pub fn verify_mcp_specialty_cutters(cap: &McpProfilesLifecycleCapture) =>
        [verify_mcp_specialty_cutters_added, verify_mcp_project_cutter_edited];
    #[cfg(test)]
    pub fn verify_mcp_builtin_profile_edits_refused(cap: &McpProfilesLifecycleCapture) =>
        [verify_mcp_builtin_machine_edit_refused, verify_mcp_builtin_post_edit_refused];
    #[cfg(test)]
    pub fn verify_mcp_rotary_stock_wcs_poses(cap: &McpRotarySetupPoseCapture) => [
        verify_mcp_rotary_and_cylinder,
        verify_mcp_wcs_datums,
        verify_mcp_rigid_poses,
        verify_mcp_invalid_rotary_axis_rejected,
    ];
}

#[cfg(test)]
pub fn verify_mcp_fixture_catalog(entries: &[McpFixtureCatalogEntry]) -> Result<(), StepError> {
    ensure_step!(
        entries.len() >= 6,
        "expected all 6 standard fixture classes placed, got {}",
        entries.len()
    );
    for e in entries {
        verify_mcp_single_fixture(e.kind, e)?;
        ensure_step!(
            e.invalid_input_rejected,
            "fixture invalid input not rejected: {e:?}"
        );
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_mcp_workholding_wizards(entries: &[McpWizardOutcomeEntry]) -> Result<(), StepError> {
    ensure_step!(
        entries.len() >= 3,
        "expected all 3 workholding wizards executed, got {}",
        entries.len()
    );
    for e in entries {
        verify_mcp_single_wizard(e.wizard, e)?;
        ensure_step!(
            e.invalid_wizard_rejected,
            "invalid wizard not rejected: {e:?}"
        );
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_mcp_parametric_sketches(cap: &McpSketchAuthoringCapture) -> Result<(), StepError> {
    verify_mcp_sketch_primitives(cap)?;
    ensure_step!(
        cap.moved_entity_count >= 8,
        "expected >= 8 moved entities, got {}",
        cap.moved_entity_count
    );
    verify_mcp_sketch_edits(cap)
}

#[cfg(test)]
pub fn verify_mcp_tools_machines_posts(cap: &McpProfilesLifecycleCapture) -> Result<(), StepError> {
    verify_mcp_specialty_cutters(cap)?;
    ensure_step!(
        cap.referenced_tool_removal_rejected,
        "referenced tool removal was not rejected"
    );
    verify_mcp_custom_machine_profile(cap)?;
    verify_mcp_custom_post_profile(cap)?;
    verify_mcp_builtin_profile_edits_refused(cap)
}

#[cfg(test)]
pub fn verify_mcp_backplot_stock_kinds(runs: &[McpBackplotStockCapture]) -> Result<(), StepError> {
    ensure_step!(
        runs.len() >= 3,
        "expected all 3 backplot stock shapes verified, got {}",
        runs.len()
    );
    for r in runs {
        verify_mcp_single_backplot(r.stock_kind, r)?;
        ensure_step!(
            r.invalid_input_rejected,
            "invalid backplot input not rejected: {r:?}"
        );
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_mcp_extended_sim_probes(cap: &McpExtendedSimProbesCapture) -> Result<(), StepError> {
    verify_mcp_sim_ray_probes_smooth(cap)?;
    verify_mcp_sim_holding_tabs(cap)?;
    ensure_step!(
        cap.from_part_solid_passed && cap.rotary_u_zone_count != 0,
        "part-solid sim or rotary u-zone metrics missing: {cap:?}"
    );
    verify_mcp_sim_export_stock_stl(cap)
}

// ── Non-Trivial Then Steps ───────────────────────────────────────────────────────────────────────

fn then_single_fixture_verified(
    world: &mut BddWorld,
    kind: WorkholdingFixturePreset,
) -> Result<(), StepError> {
    let entry = require_step!(
        world
            .mcp_edge_coverage
            .placed_fixtures
            .iter()
            .find(|e| e.kind == kind)
            .cloned(),
        "missing fixture capture for {kind:?}"
    );
    world.record_observation(
        "placed_fixture",
        format!("id={} tris={}", entry.fixture_id, entry.triangle_count),
    );
    verify_mcp_single_fixture(kind, &entry)
}

fn then_single_wizard_verified(
    world: &mut BddWorld,
    wizard: WorkholdingWizardKind,
) -> Result<(), StepError> {
    let entry = require_step!(
        world
            .mcp_edge_coverage
            .wizard_runs
            .iter()
            .find(|e| e.wizard == wizard)
            .cloned(),
        "missing wizard capture for {wizard:?}"
    );
    world.record_observation(
        "wizard_result",
        format!(
            "setups={} created={:?} stl_ok={}",
            entry.setup_count_after, entry.created_setup_id, entry.exported_stl_files_exist
        ),
    );
    verify_mcp_single_wizard(wizard, &entry)
}

fn then_single_backplot_verified(
    world: &mut BddWorld,
    stock: McpBackplotStockKind,
) -> Result<(), StepError> {
    let entry = require_step!(
        world
            .mcp_edge_coverage
            .backplot_runs
            .iter()
            .find(|r| r.stock_kind == stock)
            .cloned(),
        "missing backplot run for {stock:?}"
    );
    world.record_observation(
        "backplot_run",
        format!(
            "passed={} kind={} stl_tris={}",
            entry.passed, entry.resolved_stock_kind, entry.exported_stl_triangles
        ),
    );
    verify_mcp_single_backplot(stock, &entry)
}

fn then_last_rejection_observed(world: &mut BddWorld) -> Result<(), StepError> {
    let (rejected, detail) = require_state!(world.mcp_edge_coverage.last_rejection.clone());
    world.record_observation("mcp_rejection", format!("rejected={rejected}"));
    verify_mcp_rejection_observed(rejected, &detail)
}
