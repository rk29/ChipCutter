//! Local automation fixture update, canonical clearance, carryover build, and filtered advisor
//! steps (`behavior/automation/mcp_fixture_update_and_carryover_build.feature`).

use chip_project::ProjectCommand;

use super::dispatch_mcp_parity;
use crate::{
    driver::surface_command_parity_types::{McpParityObs, McpParityRequest as Req},
    registry::{StepError, StepRegistry},
    template::StepArgs,
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    reg.when_template(
        "I update the vise fixture clearance to {clearance:VarNum} mm through local automation",
        |w: &mut BddWorld, args: &StepArgs| {
            dispatch_mcp_parity(
                w,
                Req::UpdateViseClearance {
                    new_clearance_mm: args.var_num("clearance")?,
                },
            )
        },
    );
    reg.then_template(
        "local automation workholding listing shows fixture clearance {clearance:VarNum} mm",
        |w: &mut BddWorld, args: &StepArgs| {
            let obs = require_state!(w.surface_command_parity.mcp_obs.as_ref(), "p60 mcp_obs");
            verify_mcp_fixture_clearance_matches(obs, args.var_num("clearance")?)
        },
    );

    reg.when(
        "I attach an imported fixture model with default clearance through local automation",
        |w| dispatch_mcp_parity(w, Req::AttachImportedFixtureDefaultClearance),
    );
    reg.then(
        "local automation workholding listing shows imported fixture clearance 1 mm",
        then_slot!(surface_command_parity.mcp_obs, "p60 mcp_obs" => |o| verify_mcp_fixture_clearance_matches(o, 1.0)),
    );

    reg.given(
        "a custom project-local post profile is assigned to the carryover setup",
        |w| {
            let setup_count = w.project_doc().map_or(0, |d| d.setups.len());
            if setup_count < 2 {
                return Err(StepError::MissingState("expected at least 2 setups".into()));
            }
            w.execute_project_command(ProjectCommand::SetSetupPostProfile {
                setup_idx: 1,
                post_profile: "custom_proj_grbl".to_string(),
                post_profile_file: None,
            })?;
            Ok(())
        },
    );
    reg.when(
        "I build G-code for all setups through local automation",
        |w| dispatch_mcp_parity(w, Req::BuildCarryoverWithCustomPost),
    );
    reg.then(
        "the local automation build report confirms volumetric carryover simulation passed for both setups",
        then_slot!(surface_command_parity.mcp_obs, "p60 mcp_obs" => verify_mcp_carryover_build_passed),
    );
    reg.then(
        "the local automation build report includes a custom post provenance warning",
        then_slot!(surface_command_parity.mcp_obs, "p60 mcp_obs" => verify_mcp_carryover_provenance_warning),
    );

    reg.when(
        "I run local automation machinability advisor filtered to the second operation",
        |w| dispatch_mcp_parity(w, Req::AdvisorCheckFilteredSecondOp),
    );
    reg.then(
        "the filtered advisor report contains exactly 1 inspected operation",
        then_slot!(surface_command_parity.mcp_obs, "p60 mcp_obs" => verify_mcp_filtered_advisor_single_op),
    );

    reg.when(
        "I attempt to update a missing fixture through local automation",
        |w| dispatch_mcp_parity(w, Req::UpdateMissingFixture),
    );
    reg.then(
        "local automation rejects the fixture update with a not-found error",
        then_slot!(surface_command_parity.mcp_obs, "p60 mcp_obs" => verify_mcp_missing_fixture_rejected),
    );
}

pub(crate) fn verify_mcp_fixture_clearance_matches(
    obs: &McpParityObs,
    expected_mm: f64,
) -> Result<(), StepError> {
    let actual = require_step!(
        obs.fixture_clearance_mm,
        "fixture clearance missing from MCP output"
    );
    ensure_approx_eq!(
        actual,
        expected_mm,
        1e-3,
        "expected fixture clearance {expected_mm:.3} mm, got {actual:.3} mm"
    );
    Ok(())
}

define_capture_verifiers! {
    pub(crate) fn verify_mcp_carryover_build_passed(obs: &McpParityObs) =>
        obs.carryover_used_tridexel && obs.carryover_setups_passed >= 2,
        "expected carryover volumetric build to pass >= 2 setups (simulated={}, passed={})",
        obs.carryover_used_tridexel, obs.carryover_setups_passed;
    pub(crate) fn verify_mcp_filtered_advisor_single_op(obs: &McpParityObs) =>
        obs.filtered_op_count == Some(1),
        "expected exactly 1 inspected operation in filtered advisor report, got {:?}",
        obs.filtered_op_count;
}

pub(crate) fn verify_mcp_carryover_provenance_warning(obs: &McpParityObs) -> Result<(), StepError> {
    let has_warn = obs.provenance_warnings.iter().any(|w| {
        let low = w.to_ascii_lowercase();
        low.contains("custom_proj_grbl") || low.contains("custom") || low.contains("untrusted")
    });
    ensure_step!(
        has_warn,
        "expected custom post provenance warning in build warnings, got {:?}",
        obs.provenance_warnings
    );
    Ok(())
}

pub(crate) fn verify_mcp_missing_fixture_rejected(obs: &McpParityObs) -> Result<(), StepError> {
    let low = obs.error_message.to_ascii_lowercase();
    ensure_step!(
        obs.rejected
            && (low.contains("not found") || low.contains("unknown") || low.contains("missing")),
        "expected not-found rejection for missing fixture update, got rejected={} msg='{}'",
        obs.rejected,
        obs.error_message
    );
    Ok(())
}
