//! BDD step bindings and read-only verifiers for
//! `behavior/cam/reach_avoidance_and_boundary_previews.feature`.

use crate::{
    driver::tier3_types::{CamEngineeringObs, CamKernelWorkflowRequest},
    registry::{StepError, StepRegistry},
    steps::params::{
        AdvancedCamGeometryCase, BoundaryAvoidRoutingCase, LibraryAndKernelCase,
        ProjectCommandWorkflowCase, ReachAnalysisCase, StockConversionRaycastCase,
    },
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    reg.given_param(
        "a reach analysis setup configured for {case:ReachAnalysisCase}",
        |world, case: ReachAnalysisCase| {
            world.tier3.wave2_cam_req = Some(CamKernelWorkflowRequest::Reach(case));
            Ok(())
        },
    );
    reg.when(
        "I run machinability reach analysis on the setup",
        run_wave2_cam_req,
    );
    reg.then_param(
        "the reach analysis report matches the {case:ReachAnalysisCase} hazard counts and depth bounds",
        |world, case: ReachAnalysisCase| {
            let obs = require_state!(world.tier3.cam_engineering_obs.as_ref());
            verify_reach_analysis_report(obs, case)
        },
    );

    reg.given_param(
        "an advanced CAM geometry workflow configured for {case:AdvancedCamGeometryCase}",
        |world, case: AdvancedCamGeometryCase| {
            world.tier3.wave2_cam_req = Some(CamKernelWorkflowRequest::AdvancedCam(case));
            Ok(())
        },
    );
    reg.when_param(
        "I generate the advanced CAM geometry workflow for {case:AdvancedCamGeometryCase}",
        |world, case: AdvancedCamGeometryCase| {
            world.tier3.wave2_cam_req = Some(CamKernelWorkflowRequest::AdvancedCam(case));
            run_wave2_cam_req(world)
        },
    );
    reg.then_param(
        "the advanced CAM geometry workflow for {case:AdvancedCamGeometryCase} produces verified cutting geometry",
        |world, case: AdvancedCamGeometryCase| {
            let obs = require_state!(world.tier3.cam_engineering_obs.as_ref());
            verify_advanced_cam_geometry(obs, case)
        },
    );

    reg.given_param(
        "a resolved stock conversion or raycast case for {case:StockConversionRaycastCase}",
        |world, case: StockConversionRaycastCase| {
            world.tier3.wave2_cam_req = Some(CamKernelWorkflowRequest::StockRaycast(case));
            Ok(())
        },
    );
    reg.when_param(
        "I execute the resolved stock conversion or raycast for {case:StockConversionRaycastCase}",
        |world, case: StockConversionRaycastCase| {
            world.tier3.wave2_cam_req = Some(CamKernelWorkflowRequest::StockRaycast(case));
            run_wave2_cam_req(world)
        },
    );
    reg.then_param(
        "the resolved stock conversion or raycast result matches {case:StockConversionRaycastCase}",
        |world, case: StockConversionRaycastCase| {
            let obs = require_state!(world.tier3.cam_engineering_obs.as_ref());
            verify_stock_conversion_raycast(obs, case)
        },
    );

    reg.given_param(
        "a boundary preview or avoidance routing case for {case:BoundaryAvoidRoutingCase}",
        |world, case: BoundaryAvoidRoutingCase| {
            world.tier3.wave2_cam_req = Some(CamKernelWorkflowRequest::BoundaryAvoid(case));
            Ok(())
        },
    );
    reg.when_param(
        "I compute the boundary preview or avoidance routing for {case:BoundaryAvoidRoutingCase}",
        |world, case: BoundaryAvoidRoutingCase| {
            world.tier3.wave2_cam_req = Some(CamKernelWorkflowRequest::BoundaryAvoid(case));
            run_wave2_cam_req(world)
        },
    );
    reg.then_param(
        "the boundary preview or avoidance routing result satisfies {case:BoundaryAvoidRoutingCase}",
        |world, case: BoundaryAvoidRoutingCase| {
            let obs = require_state!(world.tier3.cam_engineering_obs.as_ref());
            verify_boundary_avoid_routing(obs, case)
        },
    );

    reg.given_param(
        "a project command workflow prepared for {case:ProjectCommandWorkflowCase}",
        |world, case: ProjectCommandWorkflowCase| {
            world.tier3.wave2_cam_req = Some(CamKernelWorkflowRequest::ProjectCommand(case));
            Ok(())
        },
    );
    reg.when_param(
        "I execute the project command workflow for {case:ProjectCommandWorkflowCase}",
        |world, case: ProjectCommandWorkflowCase| {
            world.tier3.wave2_cam_req = Some(CamKernelWorkflowRequest::ProjectCommand(case));
            run_wave2_cam_req(world)
        },
    );
    reg.then_param(
        "the project command workflow result satisfies {case:ProjectCommandWorkflowCase}",
        |world, case: ProjectCommandWorkflowCase| {
            let obs = require_state!(world.tier3.cam_engineering_obs.as_ref());
            verify_project_command_workflow(obs, case)
        },
    );

    reg.given_param(
        "a library session or geometry kernel case for {case:LibraryAndKernelCase}",
        |world, case: LibraryAndKernelCase| {
            world.tier3.wave2_cam_req = Some(CamKernelWorkflowRequest::LibraryKernel(case));
            Ok(())
        },
    );
    reg.when_param(
        "I execute the library session or geometry kernel case for {case:LibraryAndKernelCase}",
        |world, case: LibraryAndKernelCase| {
            world.tier3.wave2_cam_req = Some(CamKernelWorkflowRequest::LibraryKernel(case));
            run_wave2_cam_req(world)
        },
    );
    reg.then_param(
        "the library session or geometry kernel result satisfies {case:LibraryAndKernelCase}",
        |world, case: LibraryAndKernelCase| {
            let obs = require_state!(world.tier3.cam_engineering_obs.as_ref());
            verify_library_and_kernel(obs, case)
        },
    );
}

fn run_wave2_cam_req(world: &mut BddWorld) -> Result<(), StepError> {
    let req = require_state!(world.tier3.wave2_cam_req);
    let obs = world.driver.tier3_run_cam_kernel_workflow(req)?;
    world.mark_driver_exercised();
    world.tier3.cam_engineering_obs = Some(obs);
    Ok(())
}

// ── Pure Read-Only Verifiers ─────────────────────────────────────────────────────────────────────

pub fn verify_reach_analysis_report(
    obs: &CamEngineeringObs,
    case: ReachAnalysisCase,
) -> Result<(), StepError> {
    ensure_step!(
        obs.passed_contract,
        "reach analysis failed for {case:?}: {}",
        obs.detail
    );
    Ok(())
}

pub fn verify_advanced_cam_geometry(
    obs: &CamEngineeringObs,
    case: AdvancedCamGeometryCase,
) -> Result<(), StepError> {
    ensure_step!(
        obs.passed_contract && obs.count_a > 0,
        "advanced CAM geometry failed for {case:?}: {}",
        obs.detail
    );
    Ok(())
}

pub fn verify_stock_conversion_raycast(
    obs: &CamEngineeringObs,
    case: StockConversionRaycastCase,
) -> Result<(), StepError> {
    ensure_step!(
        obs.passed_contract && obs.count_a > 0,
        "stock conversion/raycast failed for {case:?}: {}",
        obs.detail
    );
    Ok(())
}

pub fn verify_boundary_avoid_routing(
    obs: &CamEngineeringObs,
    case: BoundaryAvoidRoutingCase,
) -> Result<(), StepError> {
    ensure_step!(
        obs.passed_contract && obs.count_a > 0,
        "boundary/avoid/routing failed for {case:?}: {}",
        obs.detail
    );
    Ok(())
}

pub fn verify_project_command_workflow(
    obs: &CamEngineeringObs,
    case: ProjectCommandWorkflowCase,
) -> Result<(), StepError> {
    ensure_step!(
        obs.passed_contract,
        "project command workflow failed for {case:?}: {}",
        obs.detail
    );
    Ok(())
}

pub fn verify_library_and_kernel(
    obs: &CamEngineeringObs,
    case: LibraryAndKernelCase,
) -> Result<(), StepError> {
    ensure_step!(
        obs.passed_contract && obs.count_a > 0,
        "library/kernel case failed for {case:?}: {}",
        obs.detail
    );
    Ok(())
}
