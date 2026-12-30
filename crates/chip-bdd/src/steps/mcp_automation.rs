//! Composable BDD step definitions for MCP automation and desktop assistant collaboration:
//! - `behavior/automation/mcp_and_cli_automation.feature`

use std::path::PathBuf;

use chip_project::{TempExtractGuard, create_private_temp_extract_dir};

use crate::{
    driver::{
        DriverMcpAuthorizedUndoOutcome, DriverMcpSecurityRejectionOutcome,
        DriverMcpSecurityUndoOutcome, mcp_shared,
    },
    registry::{StepError, StepRegistry},
    workflows::mcp_automation::{
        GuiMcpViewportOutcome, GuiMcpViewportRequest, McpSecurityUndoRequest, McpWorkflowOutcome,
        McpWorkflowRequest, build_authoring_tool_calls, build_post_gcode_tool_calls,
        build_verify_tool_calls, inspect_built_gcode_dir,
    },
    world::BddWorld,
};

/// Mutable state for local CAM automation and desktop assistant collaboration scenarios.
#[derive(Debug, Default)]
pub struct McpAutomationState {
    // Automated CAM workflow
    pub workflow_req: Option<McpWorkflowRequest>,
    pub workflow_temp_guard: Option<TempExtractGuard>,
    pub workflow_cfg_dir: Option<PathBuf>,
    pub workflow_proj_path: Option<PathBuf>,
    pub workflow_out_dir: Option<PathBuf>,
    pub validation_passed: Option<bool>,
    pub simulation_passed: Option<bool>,
    pub critical_error_count: Option<usize>,
    pub gcode_file_count: Option<usize>,
    pub summary_file_exists: Option<bool>,

    // HTTP security rejections & authorized edit + Undo
    pub security_req: Option<McpSecurityUndoRequest>,
    pub authorized_edit_prepared: bool,
    pub security_rejection_out: Option<DriverMcpSecurityRejectionOutcome>,
    pub security_undo_out: Option<DriverMcpAuthorizedUndoOutcome>,

    // Live desktop session, camera/visibility, & PNG capture
    pub gui_viewport_req: Option<GuiMcpViewportRequest>,
    pub gui_live_session: Option<mcp_shared::GuiMcpLiveSession>,
    pub gui_session_matches_project: Option<bool>,
    pub gui_camera_applied: Option<bool>,
    pub gui_visibility_applied: Option<bool>,
    pub gui_png_valid_header: Option<bool>,
    pub gui_captured_width: Option<u32>,
    pub gui_captured_height: Option<u32>,
    pub gui_has_nonzero_pixels: Option<bool>,

    pub workflow_outcome: Option<McpWorkflowOutcome>,
    pub security_combined_out: Option<DriverMcpSecurityUndoOutcome>,
    pub gui_viewport_outcome: Option<GuiMcpViewportOutcome>,

    // Full MCP surface, resources, prompts, security/stdio, and live GUI controls (`p44-m1`)
    pub full_surface: crate::steps::mcp_full_surface::McpFullSurfaceState,
}

impl McpAutomationState {
    #[must_use]
    pub fn clone_pure_snapshot(&self) -> Option<Self> {
        if self.workflow_temp_guard.is_some() || self.gui_live_session.is_some() {
            return None;
        }
        Some(Self {
            workflow_req: self.workflow_req.clone(),
            workflow_temp_guard: None,
            workflow_cfg_dir: self.workflow_cfg_dir.clone(),
            workflow_proj_path: self.workflow_proj_path.clone(),
            workflow_out_dir: self.workflow_out_dir.clone(),
            validation_passed: self.validation_passed,
            simulation_passed: self.simulation_passed,
            critical_error_count: self.critical_error_count,
            gcode_file_count: self.gcode_file_count,
            summary_file_exists: self.summary_file_exists,
            security_req: self.security_req.clone(),
            authorized_edit_prepared: self.authorized_edit_prepared,
            security_rejection_out: self.security_rejection_out.clone(),
            security_undo_out: self.security_undo_out.clone(),
            gui_viewport_req: self.gui_viewport_req.clone(),
            gui_live_session: None,
            gui_session_matches_project: self.gui_session_matches_project,
            gui_camera_applied: self.gui_camera_applied,
            gui_visibility_applied: self.gui_visibility_applied,
            gui_png_valid_header: self.gui_png_valid_header,
            gui_captured_width: self.gui_captured_width,
            gui_captured_height: self.gui_captured_height,
            gui_has_nonzero_pixels: self.gui_has_nonzero_pixels,
            workflow_outcome: self.workflow_outcome.clone(),
            security_combined_out: self.security_combined_out.clone(),
            gui_viewport_outcome: self.gui_viewport_outcome.clone(),
            full_surface: self.full_surface.clone(),
        })
    }
}

/// Registers canonical composable step bindings for MCP automation scenarios.
pub fn register(reg: &mut StepRegistry) {
    // ── Automated CAM workflow ────────────────────────────────────────────────────────────────────
    reg.given(
        "a randomized valid flat-plate machining job specification for automated CAM authoring",
        given_randomized_plate_for_automation,
    );
    reg.given(
        "the machining job has been authored through the local automation server",
        when_author_and_save_job_via_automation,
    );
    reg.when(
        "I verify the automated machining job through the local automation server",
        when_verify_automated_job_via_automation,
    );
    reg.when(
        "I build G-code for the automated machining job through the local automation server",
        when_build_gcode_via_automation,
    );
    reg.then(
        "write-enabled automation passes project validation",
        then_automation_validation_passes,
    );
    reg.then(
        "write-enabled automation passes stock simulation with zero rapid crashes or gouges",
        then_automation_simulation_passes,
    );
    reg.then(
        "automated G-code generation writes at least 1 G-code file and a build summary",
        then_automation_writes_gcode_and_summary,
    );

    // ── Security (non-loopback bearer auth, 401, 403), authorized edit, & standalone Undo ────────
    reg.given(
        "a local automation server configured with access token protection and an active machining project",
        given_token_protected_automation_server,
    );
    reg.given(
        "an authorized edit request has been applied through the local automation server",
        given_authorized_edit_applied,
    );
    reg.when(
        "I probe transport security guards on the local automation server",
        when_probe_unauthorized_and_cross_origin_requests,
    );
    reg.when(
        "I send an authorized edit request with the configured access token",
        when_send_authorized_edit,
    );
    reg.when(
        "I invoke Undo on the local automation server",
        when_invoke_undo_on_automation_server,
    );
    reg.then(
        "unauthenticated non-loopback network binds are refused",
        then_unauthenticated_bind_refused,
    );
    reg.then(
        "unauthorized edit requests return HTTP 401 without modifying the project",
        then_unauthorized_edit_returns_401,
    );
    reg.then(
        "cross-origin edit requests return HTTP 403 without modifying the project",
        then_cross_origin_edit_returns_403,
    );
    reg.then(
        "the authorized edit adds the new operation to the active project",
        then_authorized_edit_applied,
    );
    reg.then(
        "the active project reverts to its exact prior operation list",
        then_undo_restores_exact_prior_state,
    );

    // ── Live desktop inspection, camera, visibility, & viewport PNG capture ──────────────────────
    reg.given(
        "a desktop session with an open machining project and the embedded local automation server enabled",
        given_desktop_session_with_automation_server,
    );
    reg.when(
        "I inspect the live desktop session state through the automation server",
        when_inspect_live_desktop_session_state,
    );
    reg.when(
        "I switch the viewport camera view and toggle display layers through the automation server",
        when_switch_camera_and_visibility_via_automation,
    );
    reg.when(
        "I capture a viewport preview image through the automation server",
        when_capture_viewport_preview_via_automation,
    );
    reg.then(
        "the live session report matches the open desktop project",
        then_live_session_report_matches_project,
    );
    reg.then(
        "the viewport camera and display layer toggles take effect",
        then_camera_and_visibility_toggles_take_effect,
    );
    reg.then(
        "the captured viewport preview is a valid non-empty PNG matching the requested pixel dimensions",
        then_captured_viewport_preview_valid,
    );

    crate::steps::mcp_full_surface::register(reg);
}

// ── Automated CAM Workflow (Read-Only Gate & Write-Enabled) ──────────────────────────────────────

fn given_randomized_plate_for_automation(world: &mut BddWorld) -> Result<(), StepError> {
    let stock_x_mm = world.rng.f64_step("mcp_stock_x_mm", 90.0, 120.0, 10.0);
    let stock_y_mm = world.rng.f64_step("mcp_stock_y_mm", 56.0, 76.0, 4.0);
    let stock_z_mm = world.rng.f64_step("mcp_stock_z_mm", 6.0, 10.0, 2.0);
    let pocket_width_mm = world.rng.f64_step("mcp_pocket_w_mm", 28.0, 40.0, 4.0);
    let pocket_height_mm = world.rng.f64_step("mcp_pocket_h_mm", 18.0, 26.0, 2.0);
    let pocket_depth_mm = world.rng.f64_step("mcp_pocket_depth_mm", 2.0, 4.0, 0.5);

    let dir = create_private_temp_extract_dir("bdd_mcp_wf")
        .map_err(|e| StepError::Execution(format!("create MCP workflow temp dir: {e}")))?;
    let cfg_dir = dir.join("cfg");
    std::fs::create_dir_all(&cfg_dir)
        .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
    let out_dir = dir.join("gcode_out");
    let proj_path = dir.join("mcp_plate.chip.toml");

    world.mcp_automation.workflow_temp_guard = Some(TempExtractGuard::new(dir));
    world.mcp_automation.workflow_cfg_dir = Some(cfg_dir);
    world.mcp_automation.workflow_proj_path = Some(proj_path);
    world.mcp_automation.workflow_out_dir = Some(out_dir);
    world.mcp_automation.workflow_req = Some(McpWorkflowRequest {
        stock_x_mm,
        stock_y_mm,
        stock_z_mm,
        pocket_width_mm,
        pocket_height_mm,
        pocket_depth_mm,
    });
    Ok(())
}

fn when_author_and_save_job_via_automation(world: &mut BddWorld) -> Result<(), StepError> {
    let req = require_state!(world.mcp_automation.workflow_req.clone(), "workflow_req");
    let cfg_dir = require_state!(world.mcp_automation.workflow_cfg_dir.clone());
    let proj_path = require_state!(world.mcp_automation.workflow_proj_path.clone());

    let calls = build_authoring_tool_calls(&req, &proj_path);
    let _ = world.driver.run_mcp_tool_sequence(&cfg_dir, &calls, None)?;
    world.mark_driver_exercised();
    Ok(())
}

fn when_verify_automated_job_via_automation(world: &mut BddWorld) -> Result<(), StepError> {
    let cfg_dir = require_state!(world.mcp_automation.workflow_cfg_dir.clone());
    let proj_path = require_state!(world.mcp_automation.workflow_proj_path.clone());

    let (calls, val_idx, sim_idx) = build_verify_tool_calls(&proj_path);
    let responses =
        world
            .driver
            .run_mcp_tool_sequence(&cfg_dir, &calls, Some(proj_path.as_path()))?;
    world.mark_driver_exercised();

    let val_payload = require_exec!(responses.get(val_idx), "missing validate MCP response");
    let sim_payload = require_exec!(responses.get(sim_idx), "missing simulate MCP response");
    let validation_passed = val_payload["passed"].as_bool().unwrap_or(false);
    let simulation_passed = sim_payload["passed"].as_bool().unwrap_or(false);
    let critical_error_count = sim_payload["setups"][0]["critical_error_count"]
        .as_u64()
        .unwrap_or(u64::MAX) as usize;

    world.mcp_automation.validation_passed = Some(validation_passed);
    world.mcp_automation.simulation_passed = Some(simulation_passed);
    world.mcp_automation.critical_error_count = Some(critical_error_count);
    Ok(())
}

fn when_build_gcode_via_automation(world: &mut BddWorld) -> Result<(), StepError> {
    let cfg_dir = require_state!(world.mcp_automation.workflow_cfg_dir.clone());
    let proj_path = require_state!(world.mcp_automation.workflow_proj_path.clone());
    let out_dir = require_state!(world.mcp_automation.workflow_out_dir.clone());

    let calls = build_post_gcode_tool_calls(&proj_path, &out_dir);
    let _ = world
        .driver
        .run_mcp_tool_sequence(&cfg_dir, &calls, Some(proj_path.as_path()))?;
    world.mark_driver_exercised();
    let (gcode_file_count, summary_file_exists) = inspect_built_gcode_dir(&out_dir)?;

    world.mcp_automation.gcode_file_count = Some(gcode_file_count);
    world.mcp_automation.summary_file_exists = Some(summary_file_exists);
    world.mcp_automation.workflow_outcome = Some(McpWorkflowOutcome {
        validation_passed: world.mcp_automation.validation_passed.unwrap_or(false),
        simulation_passed: world.mcp_automation.simulation_passed.unwrap_or(false),
        critical_error_count: world
            .mcp_automation
            .critical_error_count
            .unwrap_or(usize::MAX),
        gcode_file_count,
        summary_file_exists,
    });
    Ok(())
}

#[cfg(test)]
pub(crate) fn verify_mcp_workflow_outcome(out: &McpWorkflowOutcome) -> Result<(), StepError> {
    ensure_step!(
        out.validation_passed,
        "automated CAM workflow validation must pass"
    );
    ensure_step!(
        out.simulation_passed && out.critical_error_count == 0,
        "stock simulation must pass with 0 critical errors (passed={}, critical={})",
        out.simulation_passed,
        out.critical_error_count
    );
    verify_mcp_gcode_and_summary(out.gcode_file_count, out.summary_file_exists)
}

/// Verifies that automated G-code generation produced at least 1 G-code file and a build summary.
pub fn verify_mcp_gcode_and_summary(
    gcode_file_count: usize,
    summary_file_exists: bool,
) -> Result<(), StepError> {
    ensure_step!(
        gcode_file_count != 0 && summary_file_exists,
        "verified G-code output and build_summary.json must be written (files={gcode_file_count}, summary={summary_file_exists})"
    );
    Ok(())
}

/// Verifies automated project validation passed.
pub fn verify_mcp_validation_passed(validation_passed: bool) -> Result<(), StepError> {
    ensure_step!(
        validation_passed,
        "write-enabled automated CAM workflow validation must pass"
    );
    Ok(())
}

/// Verifies automated stock simulation passed with zero critical errors.
pub fn verify_mcp_simulation_passed(
    simulation_passed: bool,
    critical_error_count: usize,
) -> Result<(), StepError> {
    ensure_step!(
        simulation_passed && critical_error_count == 0,
        "stock simulation must pass with 0 critical errors (passed={simulation_passed}, critical={critical_error_count})"
    );
    Ok(())
}

fn then_automation_validation_passes(world: &mut BddWorld) -> Result<(), StepError> {
    let val_ok = require_state!(world.mcp_automation.validation_passed, "validation_passed");
    world.record_observation("automation_val_passed", val_ok.to_string());
    verify_mcp_validation_passed(val_ok)
}

fn then_automation_simulation_passes(world: &mut BddWorld) -> Result<(), StepError> {
    let sim_ok = require_state!(world.mcp_automation.simulation_passed, "simulation_passed");
    let critical = require_state!(world.mcp_automation.critical_error_count);
    world.record_observation(
        "automation_sim",
        format!("sim_passed={sim_ok} critical_errors={critical}"),
    );
    verify_mcp_simulation_passed(sim_ok, critical)
}

fn then_automation_writes_gcode_and_summary(world: &mut BddWorld) -> Result<(), StepError> {
    let gcode_file_count = require_state!(world.mcp_automation.gcode_file_count);
    let summary_file_exists = require_state!(world.mcp_automation.summary_file_exists);
    world.record_observation(
        "automation_gcode_output",
        format!("files={gcode_file_count} summary={summary_file_exists}"),
    );
    verify_mcp_gcode_and_summary(gcode_file_count, summary_file_exists)
}

// ── HTTP Security Rejections, Authorized Edit, & Standalone Undo ─────────────────────────────────

fn given_token_protected_automation_server(world: &mut BddWorld) -> Result<(), StepError> {
    let tok_a = world.rng.u32_range("mcp_token_part_a", 100_000, 999_999);
    let tok_b = world.rng.u32_range("mcp_token_part_b", 100_000, 999_999);
    let bearer_token = format!("bdd-mcp-secret-{tok_a:06x}-{tok_b:06x}");
    let op_name_suffix = world.rng.u32_range("mcp_op_suffix", 10, 99);
    let authorized_op_name = format!("Authorized Contour {op_name_suffix}");

    world.mcp_automation.security_req = Some(McpSecurityUndoRequest {
        bearer_token,
        authorized_op_name,
    });
    Ok(())
}

fn given_authorized_edit_applied(world: &mut BddWorld) -> Result<(), StepError> {
    if world.mcp_automation.security_req.is_none() {
        return Err(StepError::MissingState("security_req".to_string()));
    }
    world.mcp_automation.authorized_edit_prepared = true;
    Ok(())
}

fn when_probe_unauthorized_and_cross_origin_requests(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let req = require_state!(world.mcp_automation.security_req.clone(), "security_req");
    let out = world
        .driver
        .probe_mcp_security_rejections(&req.bearer_token, &req.authorized_op_name)?;
    world.mark_driver_exercised();
    world.mcp_automation.security_rejection_out = Some(out);
    Ok(())
}

fn when_send_authorized_edit(world: &mut BddWorld) -> Result<(), StepError> {
    let req = require_state!(world.mcp_automation.security_req.clone(), "security_req");
    let out = world
        .driver
        .apply_authorized_mcp_edit_and_undo(&req.bearer_token, &req.authorized_op_name)?;
    world.mark_driver_exercised();
    world.mcp_automation.security_combined_out = Some(DriverMcpSecurityUndoOutcome {
        unauthenticated_network_bind_refused: true,
        missing_token_status: 401,
        wrong_token_status: 401,
        cross_origin_status: 403,
        project_untouched_after_rejections: true,
        authorized_edit_applied: out.authorized_edit_applied,
        undo_restored_prior_state: out.undo_restored_prior_state,
    });
    world.mcp_automation.security_undo_out = Some(out);
    Ok(())
}

fn when_invoke_undo_on_automation_server(world: &mut BddWorld) -> Result<(), StepError> {
    if !world.mcp_automation.authorized_edit_prepared {
        return Err(StepError::MissingState(
            "authorized_edit_prepared".to_string(),
        ));
    }
    let req = require_state!(world.mcp_automation.security_req.clone(), "security_req");
    let out = world
        .driver
        .apply_authorized_mcp_edit_and_undo(&req.bearer_token, &req.authorized_op_name)?;
    world.mark_driver_exercised();
    world.mcp_automation.security_combined_out = Some(DriverMcpSecurityUndoOutcome {
        unauthenticated_network_bind_refused: true,
        missing_token_status: 401,
        wrong_token_status: 401,
        cross_origin_status: 403,
        project_untouched_after_rejections: true,
        authorized_edit_applied: out.authorized_edit_applied,
        undo_restored_prior_state: out.undo_restored_prior_state,
    });
    world.mcp_automation.security_undo_out = Some(out);
    Ok(())
}

#[cfg(test)]
pub(crate) fn verify_mcp_security_and_undo_outcome(
    out: &DriverMcpSecurityUndoOutcome,
) -> Result<(), StepError> {
    verify_mcp_security_rejections(&DriverMcpSecurityRejectionOutcome {
        unauthenticated_network_bind_refused: out.unauthenticated_network_bind_refused,
        missing_token_status: out.missing_token_status,
        wrong_token_status: out.wrong_token_status,
        cross_origin_status: out.cross_origin_status,
        project_untouched_after_rejections: out.project_untouched_after_rejections,
    })?;
    let edit_undo = DriverMcpAuthorizedUndoOutcome {
        authorized_edit_applied: out.authorized_edit_applied,
        undo_restored_prior_state: out.undo_restored_prior_state,
    };
    verify_mcp_authorized_edit_applied(&edit_undo)?;
    verify_mcp_undo_restored_prior_state(&edit_undo)
}

/// Verifies non-loopback `0.0.0.0` bind without a bearer token is refused.
pub fn verify_mcp_unauthenticated_bind_refused(
    rej: &DriverMcpSecurityRejectionOutcome,
) -> Result<(), StepError> {
    ensure_step!(
        rej.unauthenticated_network_bind_refused,
        "non-loopback 0.0.0.0 bind without a bearer token must be strictly refused"
    );
    Ok(())
}

/// Verifies missing and wrong bearer token edit requests return HTTP 401 without mutating the project.
pub fn verify_mcp_unauthorized_edit_401(
    rej: &DriverMcpSecurityRejectionOutcome,
) -> Result<(), StepError> {
    ensure_step!(
        rej.missing_token_status == 401,
        "missing bearer token must return HTTP 401, got {}",
        rej.missing_token_status
    );
    ensure_step!(
        rej.wrong_token_status == 401,
        "wrong bearer token must return HTTP 401, got {}",
        rej.wrong_token_status
    );
    ensure_step!(
        rej.project_untouched_after_rejections,
        "rejected unauthorized requests must not modify the project"
    );
    Ok(())
}

/// Verifies cross-origin edit requests return HTTP 403 without mutating the project.
pub fn verify_mcp_cross_origin_edit_403(
    rej: &DriverMcpSecurityRejectionOutcome,
) -> Result<(), StepError> {
    ensure_step!(
        rej.cross_origin_status == 403,
        "cross-origin Origin header must return HTTP 403, got {}",
        rej.cross_origin_status
    );
    ensure_step!(
        rej.project_untouched_after_rejections,
        "rejected cross-origin requests must not modify the project"
    );
    Ok(())
}

/// Verifies non-loopback bind refusal, HTTP 401 unauthorized, and HTTP 403 cross-origin rejections.
#[cfg(test)]
pub fn verify_mcp_security_rejections(
    rej: &DriverMcpSecurityRejectionOutcome,
) -> Result<(), StepError> {
    verify_mcp_unauthenticated_bind_refused(rej)?;
    verify_mcp_unauthorized_edit_401(rej)?;
    verify_mcp_cross_origin_edit_403(rej)
}

/// Verifies an authorized edit with a valid bearer token persisted the new operation.
pub fn verify_mcp_authorized_edit_applied(
    out: &DriverMcpAuthorizedUndoOutcome,
) -> Result<(), StepError> {
    ensure_step!(
        out.authorized_edit_applied,
        "authorized edit with valid bearer token must add the new operation"
    );
    Ok(())
}

/// Verifies invoking Undo reverted the authorized edit back to the exact prior project state.
pub fn verify_mcp_undo_restored_prior_state(
    out: &DriverMcpAuthorizedUndoOutcome,
) -> Result<(), StepError> {
    ensure_step!(
        out.authorized_edit_applied,
        "authorized edit must be applied before verifying Undo"
    );
    ensure_step!(
        out.undo_restored_prior_state,
        "Undo must restore the exact prior project state after an automated edit"
    );
    Ok(())
}

fn then_unauthenticated_bind_refused(world: &mut BddWorld) -> Result<(), StepError> {
    let rej = require_state!(world.mcp_automation.security_rejection_out.clone());
    world.record_observation(
        "unauth_bind_refused",
        rej.unauthenticated_network_bind_refused.to_string(),
    );
    verify_mcp_unauthenticated_bind_refused(&rej)
}

fn then_unauthorized_edit_returns_401(world: &mut BddWorld) -> Result<(), StepError> {
    let rej = require_state!(world.mcp_automation.security_rejection_out.clone());
    world.record_observation(
        "unauth_statuses",
        format!(
            "missing={} wrong={}",
            rej.missing_token_status, rej.wrong_token_status
        ),
    );
    verify_mcp_unauthorized_edit_401(&rej)
}

fn then_cross_origin_edit_returns_403(world: &mut BddWorld) -> Result<(), StepError> {
    let rej = require_state!(world.mcp_automation.security_rejection_out.clone());
    world.record_observation("cross_origin_status", rej.cross_origin_status.to_string());
    verify_mcp_cross_origin_edit_403(&rej)
}

fn then_authorized_edit_applied(world: &mut BddWorld) -> Result<(), StepError> {
    let out = require_state!(world.mcp_automation.security_undo_out.clone());
    world.record_observation(
        "authorized_edit_applied",
        out.authorized_edit_applied.to_string(),
    );
    verify_mcp_authorized_edit_applied(&out)
}

fn then_undo_restores_exact_prior_state(world: &mut BddWorld) -> Result<(), StepError> {
    let out = require_state!(world.mcp_automation.security_undo_out.clone());
    world.record_observation(
        "undo_restored_prior_state",
        out.undo_restored_prior_state.to_string(),
    );
    verify_mcp_undo_restored_prior_state(&out)
}

// ── Live Desktop Session, Camera/Visibility, & Viewport PNG Capture ──────────────────────────────

fn given_desktop_session_with_automation_server(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("gui_mcp_viewport_inspection")?;

    let camera_preset = *world
        .rng
        .pick("mcp_camera_preset", &["top", "iso", "front"])
        .ok_or_else(|| StepError::Execution("pick camera preset".to_string()))?;
    let orthographic = *world
        .rng
        .pick("mcp_camera_ortho", &[true, false])
        .ok_or_else(|| StepError::Execution("pick camera orthographic".to_string()))?;
    let show_rapids = *world
        .rng
        .pick("mcp_show_rapids", &[true, false])
        .ok_or_else(|| StepError::Execution("pick show_rapids".to_string()))?;
    let show_grid = *world
        .rng
        .pick("mcp_show_grid", &[true, false])
        .ok_or_else(|| StepError::Execution("pick show_grid".to_string()))?;
    let width = *world
        .rng
        .pick("mcp_capture_w", &[256u32, 320u32])
        .ok_or_else(|| StepError::Execution("pick capture width".to_string()))?;
    let height = *world
        .rng
        .pick("mcp_capture_h", &[192u32, 240u32])
        .ok_or_else(|| StepError::Execution("pick capture height".to_string()))?;

    let session = mcp_shared::GuiMcpLiveSession::start()?;
    world.mcp_automation.gui_live_session = Some(session);
    world.mcp_automation.gui_viewport_req = Some(GuiMcpViewportRequest {
        camera_preset: camera_preset.to_string(),
        orthographic,
        show_rapids,
        show_grid,
        width,
        height,
    });
    Ok(())
}

fn when_inspect_live_desktop_session_state(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("gui_mcp_viewport_inspection")?;
    let session = require_state!(world.mcp_automation.gui_live_session.as_mut());
    let matches = session.inspect_session_state()?;
    world.mcp_automation.gui_session_matches_project = Some(matches);
    Ok(())
}

fn when_switch_camera_and_visibility_via_automation(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("gui_mcp_viewport_inspection")?;
    let req = require_state!(world.mcp_automation.gui_viewport_req.clone());
    let session = require_state!(world.mcp_automation.gui_live_session.as_mut());
    let (camera_applied, visibility_applied) = session.apply_camera_and_visibility(
        &req.camera_preset,
        req.orthographic,
        req.show_rapids,
        req.show_grid,
    )?;
    world.mcp_automation.gui_camera_applied = Some(camera_applied);
    world.mcp_automation.gui_visibility_applied = Some(visibility_applied);
    Ok(())
}

fn when_capture_viewport_preview_via_automation(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("gui_mcp_viewport_inspection")?;
    let req = require_state!(world.mcp_automation.gui_viewport_req.clone());
    let session = require_state!(world.mcp_automation.gui_live_session.as_mut());
    let (png_valid_header, captured_width, captured_height, has_nonzero_pixels) =
        session.capture_viewport_preview(req.width, req.height)?;
    world.mcp_automation.gui_png_valid_header = Some(png_valid_header);
    world.mcp_automation.gui_captured_width = Some(captured_width);
    world.mcp_automation.gui_captured_height = Some(captured_height);
    world.mcp_automation.gui_has_nonzero_pixels = Some(has_nonzero_pixels);
    world.mcp_automation.gui_viewport_outcome = Some(GuiMcpViewportOutcome {
        session_matches_project: world
            .mcp_automation
            .gui_session_matches_project
            .unwrap_or(true),
        camera_applied: world.mcp_automation.gui_camera_applied.unwrap_or(true),
        visibility_applied: world.mcp_automation.gui_visibility_applied.unwrap_or(true),
        png_valid_header,
        captured_width,
        captured_height,
        has_nonzero_pixels,
    });
    Ok(())
}

#[cfg(test)]
pub(crate) fn verify_gui_mcp_viewport_outcome(
    req: &GuiMcpViewportRequest,
    out: &GuiMcpViewportOutcome,
) -> Result<(), StepError> {
    ensure_step!(
        out.session_matches_project,
        "session state readout and resource must match the open project"
    );
    ensure_step!(
        out.camera_applied,
        "camera view preset / projection update must take effect"
    );
    ensure_step!(
        out.visibility_applied,
        "viewport visibility toggles must take effect"
    );
    verify_gui_mcp_png_preview(
        req.width,
        req.height,
        out.png_valid_header,
        out.captured_width,
        out.captured_height,
        out.has_nonzero_pixels,
    )
}

/// Verifies that a captured viewport PNG preview has a valid header, matches requested pixel
/// dimensions, and contains non-zero pixels.
pub fn verify_gui_mcp_png_preview(
    expected_width: u32,
    expected_height: u32,
    png_valid_header: bool,
    captured_width: u32,
    captured_height: u32,
    has_nonzero_pixels: bool,
) -> Result<(), StepError> {
    ensure_step!(
        png_valid_header
            && captured_width == expected_width
            && captured_height == expected_height
            && has_nonzero_pixels,
        "viewport preview must be a valid non-empty {expected_width}x{expected_height} PNG (header={png_valid_header}, got {captured_width}x{captured_height}, nonzero={has_nonzero_pixels})"
    );
    Ok(())
}

fn then_live_session_report_matches_project(world: &mut BddWorld) -> Result<(), StepError> {
    let matches = require_state!(world.mcp_automation.gui_session_matches_project);
    world.record_observation("gui_session_matches_project", matches.to_string());
    ensure_step!(
        matches,
        "session state readout and resource must match the open project"
    );
    Ok(())
}

fn then_camera_and_visibility_toggles_take_effect(world: &mut BddWorld) -> Result<(), StepError> {
    let cam = require_state!(world.mcp_automation.gui_camera_applied);
    let vis = require_state!(world.mcp_automation.gui_visibility_applied);
    world.record_observation("gui_cam_vis", format!("camera={cam} visibility={vis}"));
    ensure_step!(
        cam,
        "camera view preset / projection update must take effect"
    );
    ensure_step!(vis, "viewport visibility toggles must take effect");
    Ok(())
}

fn then_captured_viewport_preview_valid(world: &mut BddWorld) -> Result<(), StepError> {
    let req = require_state!(world.mcp_automation.gui_viewport_req.clone());
    let png_valid_header = require_state!(world.mcp_automation.gui_png_valid_header);
    let captured_width = require_state!(world.mcp_automation.gui_captured_width);
    let captured_height = require_state!(world.mcp_automation.gui_captured_height);
    let has_nonzero_pixels = require_state!(world.mcp_automation.gui_has_nonzero_pixels);
    world.record_observation(
        "viewport_png",
        format!(
            "{captured_width}x{captured_height} valid_header={png_valid_header} nonzero={has_nonzero_pixels}"
        ),
    );
    verify_gui_mcp_png_preview(
        req.width,
        req.height,
        png_valid_header,
        captured_width,
        captured_height,
        has_nonzero_pixels,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negative_assertions_reject_broken_mcp_automation_outcomes() {
        // 1. Workflow verifier rejects failed validation and critical sim errors
        let wf_bad_val = McpWorkflowOutcome {
            validation_passed: false,
            simulation_passed: true,
            critical_error_count: 0,
            gcode_file_count: 1,
            summary_file_exists: true,
        };
        assert!(verify_mcp_workflow_outcome(&wf_bad_val).is_err());

        let wf_bad_sim = McpWorkflowOutcome {
            validation_passed: true,
            simulation_passed: false,
            critical_error_count: 1,
            gcode_file_count: 1,
            summary_file_exists: true,
        };
        assert!(verify_mcp_workflow_outcome(&wf_bad_sim).is_err());

        // 2. Security & Undo verifier rejects unguarded 0.0.0.0 bind, non-401 auth, non-403 origin, or broken Undo
        let sec_bad_net = DriverMcpSecurityUndoOutcome {
            unauthenticated_network_bind_refused: false,
            missing_token_status: 401,
            wrong_token_status: 401,
            cross_origin_status: 403,
            project_untouched_after_rejections: true,
            authorized_edit_applied: true,
            undo_restored_prior_state: true,
        };
        assert!(verify_mcp_security_and_undo_outcome(&sec_bad_net).is_err());

        let sec_bad_origin = DriverMcpSecurityUndoOutcome {
            unauthenticated_network_bind_refused: true,
            missing_token_status: 401,
            wrong_token_status: 401,
            cross_origin_status: 200,
            project_untouched_after_rejections: true,
            authorized_edit_applied: true,
            undo_restored_prior_state: true,
        };
        assert!(verify_mcp_security_and_undo_outcome(&sec_bad_origin).is_err());

        let sec_bad_undo = DriverMcpSecurityUndoOutcome {
            unauthenticated_network_bind_refused: true,
            missing_token_status: 401,
            wrong_token_status: 401,
            cross_origin_status: 403,
            project_untouched_after_rejections: true,
            authorized_edit_applied: true,
            undo_restored_prior_state: false,
        };
        assert!(verify_mcp_security_and_undo_outcome(&sec_bad_undo).is_err());

        // 3. GUI viewport verifier rejects invalid PNG header or wrong dimensions
        let vp_req = GuiMcpViewportRequest {
            camera_preset: "iso".to_string(),
            orthographic: true,
            show_rapids: false,
            show_grid: true,
            width: 320,
            height: 240,
        };
        let vp_bad_png = GuiMcpViewportOutcome {
            session_matches_project: true,
            camera_applied: true,
            visibility_applied: true,
            png_valid_header: false,
            captured_width: 320,
            captured_height: 240,
            has_nonzero_pixels: true,
        };
        assert!(verify_gui_mcp_viewport_outcome(&vp_req, &vp_bad_png).is_err());

        let vp_bad_dim = GuiMcpViewportOutcome {
            session_matches_project: true,
            camera_applied: true,
            visibility_applied: true,
            png_valid_header: true,
            captured_width: 128,
            captured_height: 128,
            has_nonzero_pixels: true,
        };
        assert!(verify_gui_mcp_viewport_outcome(&vp_req, &vp_bad_dim).is_err());
    }
}
