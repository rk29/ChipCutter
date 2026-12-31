//! BDD step bindings and read-only verifiers for
//! `behavior/cli/cli_and_mcp_tool_wcs_workholding_edits.feature`.

use crate::{
    driver::tier3_types::{CamEngineeringObs, SurfaceEditRequest},
    registry::{StepError, StepRegistry},
    steps::params::{
        SurfaceCutterEditKind, SurfaceUndercutCutterEditKind, SurfaceWcsOrSketchEditMode,
        SurfaceWorkholdingOrOpAction,
    },
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    reg.given_param(
        "a project prepared with a {cutter:SurfaceCutterEditKind} cutter for surface editing",
        |world, cutter: SurfaceCutterEditKind| {
            world.tier3.wave2_surface_req = Some(SurfaceEditRequest::PrimaryCutter(cutter));
            Ok(())
        },
    );
    reg.when_param(
        "I edit the {cutter:SurfaceCutterEditKind} cutter geometry through the active surface",
        |world, cutter: SurfaceCutterEditKind| {
            world.tier3.wave2_surface_req = Some(SurfaceEditRequest::PrimaryCutter(cutter));
            run_surface_edit(world)
        },
    );
    reg.then_param(
        "the edited {cutter:SurfaceCutterEditKind} cutter persists the updated geometry dimensions",
        |world, cutter: SurfaceCutterEditKind| {
            let obs = require_state!(world.tier3.cam_engineering_obs.as_ref());
            verify_surface_cutter_edit(obs, cutter)
        },
    );

    reg.given_param(
        "a project prepared with an undercut {cutter:SurfaceUndercutCutterEditKind} cutter for surface editing",
        |world, cutter: SurfaceUndercutCutterEditKind| {
            world.tier3.wave2_surface_req = Some(SurfaceEditRequest::UndercutCutter(cutter));
            Ok(())
        },
    );
    reg.when_param(
        "I edit the undercut {cutter:SurfaceUndercutCutterEditKind} cutter geometry through the active surface",
        |world, cutter: SurfaceUndercutCutterEditKind| {
            world.tier3.wave2_surface_req = Some(SurfaceEditRequest::UndercutCutter(cutter));
            run_surface_edit(world)
        },
    );
    reg.then_param(
        "the edited undercut {cutter:SurfaceUndercutCutterEditKind} cutter persists the updated dimensions",
        |world, cutter: SurfaceUndercutCutterEditKind| {
            let obs = require_state!(world.tier3.cam_engineering_obs.as_ref());
            verify_surface_undercut_edit(obs, cutter)
        },
    );

    reg.given_param(
        "a STEP project prepared for surface Setup WCS and sketch editing for {mode:SurfaceWcsOrSketchEditMode}",
        |world, mode: SurfaceWcsOrSketchEditMode| {
            world.tier3.wave2_surface_req = Some(SurfaceEditRequest::WcsOrSketch(mode));
            Ok(())
        },
    );
    reg.when_param(
        "I apply the surface Setup WCS or sketch edit for {mode:SurfaceWcsOrSketchEditMode}",
        |world, mode: SurfaceWcsOrSketchEditMode| {
            world.tier3.wave2_surface_req = Some(SurfaceEditRequest::WcsOrSketch(mode));
            run_surface_edit(world)
        },
    );
    reg.then_param(
        "the persisted project reflects the {mode:SurfaceWcsOrSketchEditMode} WCS or sketch update",
        |world, mode: SurfaceWcsOrSketchEditMode| {
            let obs = require_state!(world.tier3.cam_engineering_obs.as_ref());
            verify_surface_wcs_or_sketch(obs, mode)
        },
    );

    reg.given_param(
        "a STEP project prepared for surface workholding and operation editing for {action:SurfaceWorkholdingOrOpAction}",
        |world, action: SurfaceWorkholdingOrOpAction| {
            world.tier3.wave2_surface_req = Some(SurfaceEditRequest::WorkholdingOrOp(action));
            Ok(())
        },
    );
    reg.when_param(
        "I execute the surface workholding or operation edit for {action:SurfaceWorkholdingOrOpAction}",
        |world, action: SurfaceWorkholdingOrOpAction| {
            world.tier3.wave2_surface_req = Some(SurfaceEditRequest::WorkholdingOrOp(action));
            run_surface_edit(world)
        },
    );
    reg.then_param(
        "the persisted project satisfies the {action:SurfaceWorkholdingOrOpAction} workholding or operation contract",
        |world, action: SurfaceWorkholdingOrOpAction| {
            let obs = require_state!(world.tier3.cam_engineering_obs.as_ref());
            verify_surface_workholding_or_op(obs, action)
        },
    );
}

fn run_surface_edit(world: &mut BddWorld) -> Result<(), StepError> {
    let req = require_state!(world.tier3.wave2_surface_req);
    let obs = world.driver.tier3_run_surface_edit(req)?;
    world.mark_driver_exercised();
    world.tier3.cam_engineering_obs = Some(obs);
    Ok(())
}

// ── Pure Read-Only Verifiers ─────────────────────────────────────────────────────────────────────

pub fn verify_surface_cutter_edit(
    obs: &CamEngineeringObs,
    cutter: SurfaceCutterEditKind,
) -> Result<(), StepError> {
    ensure_step!(
        obs.passed_contract && obs.metric_a > 0.0,
        "surface cutter edit failed for {cutter:?}: {}",
        obs.detail
    );
    Ok(())
}

pub fn verify_surface_undercut_edit(
    obs: &CamEngineeringObs,
    cutter: SurfaceUndercutCutterEditKind,
) -> Result<(), StepError> {
    ensure_step!(
        obs.passed_contract && obs.metric_a > 0.0,
        "surface undercut cutter edit failed for {cutter:?}: {}",
        obs.detail
    );
    Ok(())
}

pub fn verify_surface_wcs_or_sketch(
    obs: &CamEngineeringObs,
    mode: SurfaceWcsOrSketchEditMode,
) -> Result<(), StepError> {
    ensure_step!(
        obs.passed_contract,
        "surface WCS/sketch edit failed for {mode:?}: {}",
        obs.detail
    );
    Ok(())
}

pub fn verify_surface_workholding_or_op(
    obs: &CamEngineeringObs,
    action: SurfaceWorkholdingOrOpAction,
) -> Result<(), StepError> {
    ensure_step!(
        obs.passed_contract,
        "surface workholding/op edit failed for {action:?}: {}",
        obs.detail
    );
    Ok(())
}
