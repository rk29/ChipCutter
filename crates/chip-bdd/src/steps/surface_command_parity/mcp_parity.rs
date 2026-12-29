//! Local automation fixture update, canonical clearance, carryover build, and filtered advisor
//! steps (`behavior/automation/mcp_fixture_update_and_carryover_build.feature`).

use chip_project::ProjectCommand;

use crate::{
    driver::surface_command_parity_types::{
        McpParityObs, SurfaceCommandParityOutcome, SurfaceCommandParityRequest,
    },
    registry::{StepError, StepRegistry},
    template::StepArgs,
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    reg.when_template(
        "I update the vise fixture clearance to {clearance:VarNum} mm through local automation",
        when_mcp_update_vise_clearance,
    );
    reg.then_template(
        "local automation workholding listing shows fixture clearance {clearance:VarNum} mm",
        then_mcp_fixture_clearance_matches,
    );

    reg.when(
        "I attach an imported fixture model with default clearance through local automation",
        when_mcp_attach_imported_fixture_default,
    );
    reg.then(
        "local automation workholding listing shows imported fixture clearance 1 mm",
        then_mcp_imported_fixture_clearance_1mm,
    );

    reg.given(
        "a custom project-local post profile is assigned to the carryover setup",
        given_custom_post_on_carryover_setup,
    );
    reg.when(
        "I build G-code for all setups through local automation",
        when_mcp_build_carryover_custom_post,
    );
    reg.then(
        "the local automation build report confirms volumetric carryover simulation passed for both setups",
        then_mcp_carryover_build_passed,
    );
    reg.then(
        "the local automation build report includes a custom post provenance warning",
        then_mcp_carryover_provenance_warning,
    );

    reg.when(
        "I run local automation machinability advisor filtered to the second operation",
        when_mcp_advisor_check_filtered_second_op,
    );
    reg.then(
        "the filtered advisor report contains exactly 1 inspected operation",
        then_mcp_filtered_advisor_single_op,
    );

    reg.when(
        "I attempt to update a missing fixture through local automation",
        when_mcp_update_missing_fixture,
    );
    reg.then(
        "local automation rejects the fixture update with a not-found error",
        then_mcp_missing_fixture_rejected,
    );
}

fn when_mcp_update_vise_clearance(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let new_clearance_mm = args.var_num("clearance")?;
    let out = world.dispatch_surface_command_parity(
        SurfaceCommandParityRequest::McpUpdateViseClearance { new_clearance_mm },
    )?;
    if let SurfaceCommandParityOutcome::McpParity(obs) = out {
        world.surface_command_parity.mcp_obs = Some(obs);
    }
    Ok(())
}

fn then_mcp_fixture_clearance_matches(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected = args.var_num("clearance")?;
    let obs = world
        .surface_command_parity
        .mcp_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 mcp_obs".into()))?;
    verify_mcp_fixture_clearance_matches(obs, expected)
}

pub(crate) fn verify_mcp_fixture_clearance_matches(
    obs: &McpParityObs,
    expected_mm: f64,
) -> Result<(), StepError> {
    let actual = obs
        .fixture_clearance_mm
        .ok_or_else(|| StepError::Assertion("fixture clearance missing from MCP output".into()))?;
    if (actual - expected_mm).abs() > 1e-3 {
        return Err(StepError::Assertion(format!(
            "expected fixture clearance {expected_mm:.3} mm, got {actual:.3} mm"
        )));
    }
    Ok(())
}

fn when_mcp_attach_imported_fixture_default(world: &mut BddWorld) -> Result<(), StepError> {
    let out = world.dispatch_surface_command_parity(
        SurfaceCommandParityRequest::McpAttachImportedFixtureDefaultClearance,
    )?;
    if let SurfaceCommandParityOutcome::McpParity(obs) = out {
        world.surface_command_parity.mcp_obs = Some(obs);
    }
    Ok(())
}

fn then_mcp_imported_fixture_clearance_1mm(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .surface_command_parity
        .mcp_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 mcp_obs".into()))?;
    verify_mcp_fixture_clearance_matches(obs, 1.0)
}

fn given_custom_post_on_carryover_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_count = world.project_doc().map_or(0, |d| d.setups.len());
    if setup_count < 2 {
        return Err(StepError::MissingState("expected at least 2 setups".into()));
    }
    world.execute_project_command(ProjectCommand::SetSetupPostProfile {
        setup_idx: 1,
        post_profile: "custom_proj_grbl".to_string(),
    })?;
    Ok(())
}

fn when_mcp_build_carryover_custom_post(world: &mut BddWorld) -> Result<(), StepError> {
    let out = world.dispatch_surface_command_parity(
        SurfaceCommandParityRequest::McpBuildCarryoverWithCustomPost,
    )?;
    if let SurfaceCommandParityOutcome::McpParity(obs) = out {
        world.surface_command_parity.mcp_obs = Some(obs);
    }
    Ok(())
}

fn then_mcp_carryover_build_passed(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .surface_command_parity
        .mcp_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 mcp_obs".into()))?;
    verify_mcp_carryover_build_passed(obs)
}

pub(crate) fn verify_mcp_carryover_build_passed(obs: &McpParityObs) -> Result<(), StepError> {
    if !obs.carryover_used_tridexel || obs.carryover_setups_passed < 2 {
        return Err(StepError::Assertion(format!(
            "expected carryover volumetric build to pass >= 2 setups (simulated={}, passed={})",
            obs.carryover_used_tridexel, obs.carryover_setups_passed
        )));
    }
    Ok(())
}

fn then_mcp_carryover_provenance_warning(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .surface_command_parity
        .mcp_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 mcp_obs".into()))?;
    verify_mcp_carryover_provenance_warning(obs)
}

pub(crate) fn verify_mcp_carryover_provenance_warning(obs: &McpParityObs) -> Result<(), StepError> {
    let has_warn = obs.provenance_warnings.iter().any(|w| {
        let low = w.to_ascii_lowercase();
        low.contains("custom_proj_grbl") || low.contains("custom") || low.contains("untrusted")
    });
    if !has_warn {
        return Err(StepError::Assertion(format!(
            "expected custom post provenance warning in build warnings, got {:?}",
            obs.provenance_warnings
        )));
    }
    Ok(())
}

fn when_mcp_advisor_check_filtered_second_op(world: &mut BddWorld) -> Result<(), StepError> {
    let out = world.dispatch_surface_command_parity(
        SurfaceCommandParityRequest::McpAdvisorCheckFilteredSecondOp,
    )?;
    if let SurfaceCommandParityOutcome::McpParity(obs) = out {
        world.surface_command_parity.mcp_obs = Some(obs);
    }
    Ok(())
}

fn then_mcp_filtered_advisor_single_op(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .surface_command_parity
        .mcp_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 mcp_obs".into()))?;
    verify_mcp_filtered_advisor_single_op(obs)
}

pub(crate) fn verify_mcp_filtered_advisor_single_op(obs: &McpParityObs) -> Result<(), StepError> {
    if obs.filtered_op_count != Some(1) {
        return Err(StepError::Assertion(format!(
            "expected exactly 1 inspected operation in filtered advisor report, got {:?}",
            obs.filtered_op_count
        )));
    }
    Ok(())
}

fn when_mcp_update_missing_fixture(world: &mut BddWorld) -> Result<(), StepError> {
    let out = world
        .dispatch_surface_command_parity(SurfaceCommandParityRequest::McpUpdateMissingFixture)?;
    if let SurfaceCommandParityOutcome::McpParity(obs) = out {
        world.surface_command_parity.mcp_obs = Some(obs);
    }
    Ok(())
}

fn then_mcp_missing_fixture_rejected(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .surface_command_parity
        .mcp_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("p60 mcp_obs".into()))?;
    verify_mcp_missing_fixture_rejected(obs)
}

pub(crate) fn verify_mcp_missing_fixture_rejected(obs: &McpParityObs) -> Result<(), StepError> {
    let low = obs.error_message.to_ascii_lowercase();
    if !obs.rejected
        || (!low.contains("not found") && !low.contains("unknown") && !low.contains("missing"))
    {
        return Err(StepError::Assertion(format!(
            "expected not-found rejection for missing fixture update, got rejected={} msg='{}'",
            obs.rejected, obs.error_message
        )));
    }
    Ok(())
}
