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
        McpWorkflowRequest, build_authoring_tool_calls, build_verify_and_post_tool_calls,
        inspect_built_gcode_dir,
    },
    world::BddWorld,
};

/// Mutable state for local CAM automation and desktop assistant collaboration scenarios.
#[derive(Debug, Default)]
pub struct McpAutomationState {
    // Read-only gate + write-enabled CAM workflow
    pub workflow_req: Option<McpWorkflowRequest>,
    pub workflow_temp_guard: Option<TempExtractGuard>,
    pub workflow_cfg_dir: Option<PathBuf>,
    pub workflow_proj_path: Option<PathBuf>,
    pub workflow_out_dir: Option<PathBuf>,
    pub readonly_allowed_reads: Option<bool>,
    pub readonly_blocked_writes: Option<bool>,
    pub readonly_guided_allow_write: Option<bool>,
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
            readonly_allowed_reads: self.readonly_allowed_reads,
            readonly_blocked_writes: self.readonly_blocked_writes,
            readonly_guided_allow_write: self.readonly_guided_allow_write,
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
    // ── Automated CAM workflow (read-only guard + --allow-write end-to-end) ──────────────────────
    reg.given(
        "a randomized valid flat-plate machining job specification for automated CAM authoring",
        given_randomized_plate_for_automation,
    );
    reg.when(
        "I probe the local automation server in default read-only mode",
        when_probe_automation_readonly_mode,
    );
    reg.when(
        "I author and save the machining job through the write-enabled local automation server",
        when_author_and_save_job_via_automation,
    );
    reg.when(
        "I validate, simulate, and build G-code for the automated machining job through the local automation server",
        when_validate_simulate_and_build_via_automation,
    );
    reg.then(
        "read-only mode serves catalog inspection queries",
        then_readonly_mode_serves_catalog_queries,
    );
    reg.then(
        "read-only mode refuses mutating project edits with --allow-write guidance",
        then_readonly_mode_refuses_edits_with_guidance,
    );
    reg.then(
        "write-enabled automation passes project validation and stock simulation with zero rapid crashes or gouges",
        then_automation_validation_and_sim_pass,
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
        "I attempt an unauthenticated network bind and send unauthorized and cross-origin edit requests",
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
        "unauthenticated network binds, HTTP 401 unauthorized requests, and HTTP 403 cross-origin requests are refused without modifying the project",
        then_unauthorized_and_cross_origin_refused,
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

fn when_probe_automation_readonly_mode(world: &mut BddWorld) -> Result<(), StepError> {
    let cfg_dir = world
        .mcp_automation
        .workflow_cfg_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("workflow_cfg_dir".to_string()))?;
    let outcome = world.driver.probe_standalone_mcp_readonly_mode(&cfg_dir)?;
    world.mark_driver_exercised();
    world.mcp_automation.readonly_allowed_reads = Some(outcome.allowed_reads);
    world.mcp_automation.readonly_blocked_writes = Some(outcome.blocked_writes);
    world.mcp_automation.readonly_guided_allow_write = Some(outcome.guided_allow_write);
    Ok(())
}

fn when_author_and_save_job_via_automation(world: &mut BddWorld) -> Result<(), StepError> {
    let req = world
        .mcp_automation
        .workflow_req
        .clone()
        .ok_or_else(|| StepError::MissingState("workflow_req".to_string()))?;
    let cfg_dir = world
        .mcp_automation
        .workflow_cfg_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("workflow_cfg_dir".to_string()))?;
    let proj_path = world
        .mcp_automation
        .workflow_proj_path
        .clone()
        .ok_or_else(|| StepError::MissingState("workflow_proj_path".to_string()))?;

    let calls = build_authoring_tool_calls(&req, &proj_path);
    let _ = world.driver.run_mcp_tool_sequence(&cfg_dir, &calls, None)?;
    world.mark_driver_exercised();
    Ok(())
}

fn when_validate_simulate_and_build_via_automation(world: &mut BddWorld) -> Result<(), StepError> {
    let cfg_dir = world
        .mcp_automation
        .workflow_cfg_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("workflow_cfg_dir".to_string()))?;
    let proj_path = world
        .mcp_automation
        .workflow_proj_path
        .clone()
        .ok_or_else(|| StepError::MissingState("workflow_proj_path".to_string()))?;
    let out_dir = world
        .mcp_automation
        .workflow_out_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("workflow_out_dir".to_string()))?;

    let (calls, val_idx, sim_idx) = build_verify_and_post_tool_calls(&proj_path, &out_dir);
    let responses =
        world
            .driver
            .run_mcp_tool_sequence(&cfg_dir, &calls, Some(proj_path.as_path()))?;
    world.mark_driver_exercised();

    let val_payload = responses
        .get(val_idx)
        .ok_or_else(|| StepError::Execution("missing validate MCP response".to_string()))?;
    let sim_payload = responses
        .get(sim_idx)
        .ok_or_else(|| StepError::Execution("missing simulate MCP response".to_string()))?;
    let validation_passed = val_payload["passed"].as_bool().unwrap_or(false);
    let simulation_passed = sim_payload["passed"].as_bool().unwrap_or(false);
    let critical_error_count = sim_payload["setups"][0]["critical_error_count"]
        .as_u64()
        .unwrap_or(u64::MAX) as usize;
    let (gcode_file_count, summary_file_exists) = inspect_built_gcode_dir(&out_dir)?;

    world.mcp_automation.validation_passed = Some(validation_passed);
    world.mcp_automation.simulation_passed = Some(simulation_passed);
    world.mcp_automation.critical_error_count = Some(critical_error_count);
    world.mcp_automation.gcode_file_count = Some(gcode_file_count);
    world.mcp_automation.summary_file_exists = Some(summary_file_exists);
    world.mcp_automation.workflow_outcome = Some(McpWorkflowOutcome {
        readonly_allowed_reads: world.mcp_automation.readonly_allowed_reads.unwrap_or(true),
        readonly_blocked_writes: world.mcp_automation.readonly_blocked_writes.unwrap_or(true),
        readonly_guided_allow_write: world
            .mcp_automation
            .readonly_guided_allow_write
            .unwrap_or(true),
        validation_passed,
        simulation_passed,
        critical_error_count,
        gcode_file_count,
        summary_file_exists,
    });
    Ok(())
}

#[cfg(test)]
pub(crate) fn verify_mcp_workflow_outcome(out: &McpWorkflowOutcome) -> Result<(), StepError> {
    if !out.readonly_allowed_reads {
        return Err(StepError::Assertion(
            "read-only mode must allow read-only inspection/catalog tools".to_string(),
        ));
    }
    if !out.readonly_blocked_writes || !out.readonly_guided_allow_write {
        return Err(StepError::Assertion(format!(
            "read-only mode must refuse mutating edits and guide --allow-write (blocked={}, guided={})",
            out.readonly_blocked_writes, out.readonly_guided_allow_write
        )));
    }
    if !out.validation_passed {
        return Err(StepError::Assertion(
            "write-enabled automated CAM workflow validation must pass".to_string(),
        ));
    }
    if !out.simulation_passed || out.critical_error_count != 0 {
        return Err(StepError::Assertion(format!(
            "stock simulation must pass with 0 critical errors (passed={}, critical={})",
            out.simulation_passed, out.critical_error_count
        )));
    }
    verify_mcp_gcode_and_summary(out.gcode_file_count, out.summary_file_exists)
}

/// Verifies that automated G-code generation produced at least 1 G-code file and a build summary.
pub fn verify_mcp_gcode_and_summary(
    gcode_file_count: usize,
    summary_file_exists: bool,
) -> Result<(), StepError> {
    if gcode_file_count == 0 || !summary_file_exists {
        return Err(StepError::Assertion(format!(
            "verified G-code output and build_summary.json must be written (files={gcode_file_count}, summary={summary_file_exists})"
        )));
    }
    Ok(())
}

/// Verifies that read-only MCP mode served catalog queries.
pub fn verify_mcp_readonly_allowed_reads(allowed_reads: bool) -> Result<(), StepError> {
    if !allowed_reads {
        return Err(StepError::Assertion(
            "read-only mode must allow read-only inspection/catalog tools".to_string(),
        ));
    }
    Ok(())
}

/// Verifies that read-only MCP mode refused mutations with `--allow-write` guidance.
pub fn verify_mcp_readonly_refused_writes(
    blocked_writes: bool,
    guided_allow_write: bool,
) -> Result<(), StepError> {
    if !blocked_writes || !guided_allow_write {
        return Err(StepError::Assertion(format!(
            "read-only mode must refuse mutating edits and guide --allow-write (blocked={blocked_writes}, guided={guided_allow_write})"
        )));
    }
    Ok(())
}

fn then_readonly_mode_serves_catalog_queries(world: &mut BddWorld) -> Result<(), StepError> {
    let allowed = world
        .mcp_automation
        .readonly_allowed_reads
        .ok_or_else(|| StepError::MissingState("readonly_allowed_reads".to_string()))?;
    world.record_observation("readonly_allowed_reads", allowed.to_string());
    verify_mcp_readonly_allowed_reads(allowed)
}

fn then_readonly_mode_refuses_edits_with_guidance(world: &mut BddWorld) -> Result<(), StepError> {
    let blocked = world
        .mcp_automation
        .readonly_blocked_writes
        .ok_or_else(|| StepError::MissingState("readonly_blocked_writes".to_string()))?;
    let guided = world
        .mcp_automation
        .readonly_guided_allow_write
        .ok_or_else(|| StepError::MissingState("readonly_guided_allow_write".to_string()))?;
    world.record_observation(
        "readonly_write_gate",
        format!("blocked={blocked} guided_allow_write={guided}"),
    );
    verify_mcp_readonly_refused_writes(blocked, guided)
}

fn then_automation_validation_and_sim_pass(world: &mut BddWorld) -> Result<(), StepError> {
    let val_ok = world
        .mcp_automation
        .validation_passed
        .ok_or_else(|| StepError::MissingState("validation_passed".to_string()))?;
    let sim_ok = world
        .mcp_automation
        .simulation_passed
        .ok_or_else(|| StepError::MissingState("simulation_passed".to_string()))?;
    let critical = world
        .mcp_automation
        .critical_error_count
        .ok_or_else(|| StepError::MissingState("critical_error_count".to_string()))?;
    world.record_observation(
        "automation_val_sim",
        format!("val_passed={val_ok} sim_passed={sim_ok} critical_errors={critical}"),
    );
    if !val_ok {
        return Err(StepError::Assertion(
            "write-enabled automated CAM workflow validation must pass".to_string(),
        ));
    }
    if !sim_ok || critical != 0 {
        return Err(StepError::Assertion(format!(
            "stock simulation must pass with 0 critical errors (passed={sim_ok}, critical={critical})"
        )));
    }
    Ok(())
}

fn then_automation_writes_gcode_and_summary(world: &mut BddWorld) -> Result<(), StepError> {
    let gcode_file_count = world
        .mcp_automation
        .gcode_file_count
        .ok_or_else(|| StepError::MissingState("gcode_file_count".to_string()))?;
    let summary_file_exists = world
        .mcp_automation
        .summary_file_exists
        .ok_or_else(|| StepError::MissingState("summary_file_exists".to_string()))?;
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
    let req = world
        .mcp_automation
        .security_req
        .clone()
        .ok_or_else(|| StepError::MissingState("security_req".to_string()))?;
    let out = world
        .driver
        .probe_mcp_security_rejections(&req.bearer_token, &req.authorized_op_name)?;
    world.mark_driver_exercised();
    world.mcp_automation.security_rejection_out = Some(out);
    Ok(())
}

fn when_send_authorized_edit(world: &mut BddWorld) -> Result<(), StepError> {
    let req = world
        .mcp_automation
        .security_req
        .clone()
        .ok_or_else(|| StepError::MissingState("security_req".to_string()))?;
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
    let req = world
        .mcp_automation
        .security_req
        .clone()
        .ok_or_else(|| StepError::MissingState("security_req".to_string()))?;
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

/// Verifies non-loopback bind refusal, HTTP 401 unauthorized, and HTTP 403 cross-origin rejections.
pub fn verify_mcp_security_rejections(
    rej: &DriverMcpSecurityRejectionOutcome,
) -> Result<(), StepError> {
    if !rej.unauthenticated_network_bind_refused {
        return Err(StepError::Assertion(
            "non-loopback 0.0.0.0 bind without a bearer token must be strictly refused".to_string(),
        ));
    }
    if rej.missing_token_status != 401 {
        return Err(StepError::Assertion(format!(
            "missing bearer token must return HTTP 401, got {}",
            rej.missing_token_status
        )));
    }
    if rej.wrong_token_status != 401 {
        return Err(StepError::Assertion(format!(
            "wrong bearer token must return HTTP 401, got {}",
            rej.wrong_token_status
        )));
    }
    if rej.cross_origin_status != 403 {
        return Err(StepError::Assertion(format!(
            "cross-origin Origin header must return HTTP 403, got {}",
            rej.cross_origin_status
        )));
    }
    if !rej.project_untouched_after_rejections {
        return Err(StepError::Assertion(
            "rejected unauthorized/cross-origin requests must not modify the project".to_string(),
        ));
    }
    Ok(())
}

/// Verifies an authorized edit with a valid bearer token persisted the new operation.
pub fn verify_mcp_authorized_edit_applied(
    out: &DriverMcpAuthorizedUndoOutcome,
) -> Result<(), StepError> {
    if !out.authorized_edit_applied {
        return Err(StepError::Assertion(
            "authorized edit with valid bearer token must add the new operation".to_string(),
        ));
    }
    Ok(())
}

/// Verifies invoking Undo reverted the authorized edit back to the exact prior project state.
pub fn verify_mcp_undo_restored_prior_state(
    out: &DriverMcpAuthorizedUndoOutcome,
) -> Result<(), StepError> {
    if !out.authorized_edit_applied {
        return Err(StepError::Assertion(
            "authorized edit must be applied before verifying Undo".to_string(),
        ));
    }
    if !out.undo_restored_prior_state {
        return Err(StepError::Assertion(
            "Undo must restore the exact prior project state after an automated edit".to_string(),
        ));
    }
    Ok(())
}

fn then_unauthorized_and_cross_origin_refused(world: &mut BddWorld) -> Result<(), StepError> {
    let rej = world
        .mcp_automation
        .security_rejection_out
        .clone()
        .ok_or_else(|| StepError::MissingState("security_rejection_out".to_string()))?;
    world.record_observation(
        "mcp_security_statuses",
        format!(
            "missing={} wrong={} cross_origin={} untouched={}",
            rej.missing_token_status,
            rej.wrong_token_status,
            rej.cross_origin_status,
            rej.project_untouched_after_rejections
        ),
    );
    verify_mcp_security_rejections(&rej)
}

fn then_authorized_edit_applied(world: &mut BddWorld) -> Result<(), StepError> {
    let out = world
        .mcp_automation
        .security_undo_out
        .clone()
        .ok_or_else(|| StepError::MissingState("security_undo_out".to_string()))?;
    world.record_observation(
        "authorized_edit_applied",
        out.authorized_edit_applied.to_string(),
    );
    verify_mcp_authorized_edit_applied(&out)
}

fn then_undo_restores_exact_prior_state(world: &mut BddWorld) -> Result<(), StepError> {
    let out = world
        .mcp_automation
        .security_undo_out
        .clone()
        .ok_or_else(|| StepError::MissingState("security_undo_out".to_string()))?;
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
    let session = world
        .mcp_automation
        .gui_live_session
        .as_mut()
        .ok_or_else(|| StepError::MissingState("gui_live_session".to_string()))?;
    let matches = session.inspect_session_state()?;
    world.mcp_automation.gui_session_matches_project = Some(matches);
    Ok(())
}

fn when_switch_camera_and_visibility_via_automation(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("gui_mcp_viewport_inspection")?;
    let req = world
        .mcp_automation
        .gui_viewport_req
        .clone()
        .ok_or_else(|| StepError::MissingState("gui_viewport_req".to_string()))?;
    let session = world
        .mcp_automation
        .gui_live_session
        .as_mut()
        .ok_or_else(|| StepError::MissingState("gui_live_session".to_string()))?;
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
    let req = world
        .mcp_automation
        .gui_viewport_req
        .clone()
        .ok_or_else(|| StepError::MissingState("gui_viewport_req".to_string()))?;
    let session = world
        .mcp_automation
        .gui_live_session
        .as_mut()
        .ok_or_else(|| StepError::MissingState("gui_live_session".to_string()))?;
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
    if !out.session_matches_project {
        return Err(StepError::Assertion(
            "session state readout and resource must match the open project".to_string(),
        ));
    }
    if !out.camera_applied {
        return Err(StepError::Assertion(
            "camera view preset / projection update must take effect".to_string(),
        ));
    }
    if !out.visibility_applied {
        return Err(StepError::Assertion(
            "viewport visibility toggles must take effect".to_string(),
        ));
    }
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
    if !png_valid_header
        || captured_width != expected_width
        || captured_height != expected_height
        || !has_nonzero_pixels
    {
        return Err(StepError::Assertion(format!(
            "viewport preview must be a valid non-empty {expected_width}x{expected_height} PNG (header={png_valid_header}, got {captured_width}x{captured_height}, nonzero={has_nonzero_pixels})"
        )));
    }
    Ok(())
}

fn then_live_session_report_matches_project(world: &mut BddWorld) -> Result<(), StepError> {
    let matches = world
        .mcp_automation
        .gui_session_matches_project
        .ok_or_else(|| StepError::MissingState("gui_session_matches_project".to_string()))?;
    world.record_observation("gui_session_matches_project", matches.to_string());
    if !matches {
        return Err(StepError::Assertion(
            "session state readout and resource must match the open project".to_string(),
        ));
    }
    Ok(())
}

fn then_camera_and_visibility_toggles_take_effect(world: &mut BddWorld) -> Result<(), StepError> {
    let cam = world
        .mcp_automation
        .gui_camera_applied
        .ok_or_else(|| StepError::MissingState("gui_camera_applied".to_string()))?;
    let vis = world
        .mcp_automation
        .gui_visibility_applied
        .ok_or_else(|| StepError::MissingState("gui_visibility_applied".to_string()))?;
    world.record_observation("gui_cam_vis", format!("camera={cam} visibility={vis}"));
    if !cam {
        return Err(StepError::Assertion(
            "camera view preset / projection update must take effect".to_string(),
        ));
    }
    if !vis {
        return Err(StepError::Assertion(
            "viewport visibility toggles must take effect".to_string(),
        ));
    }
    Ok(())
}

fn then_captured_viewport_preview_valid(world: &mut BddWorld) -> Result<(), StepError> {
    let req = world
        .mcp_automation
        .gui_viewport_req
        .clone()
        .ok_or_else(|| StepError::MissingState("gui_viewport_req".to_string()))?;
    let png_valid_header = world
        .mcp_automation
        .gui_png_valid_header
        .ok_or_else(|| StepError::MissingState("gui_png_valid_header".to_string()))?;
    let captured_width = world
        .mcp_automation
        .gui_captured_width
        .ok_or_else(|| StepError::MissingState("gui_captured_width".to_string()))?;
    let captured_height = world
        .mcp_automation
        .gui_captured_height
        .ok_or_else(|| StepError::MissingState("gui_captured_height".to_string()))?;
    let has_nonzero_pixels = world
        .mcp_automation
        .gui_has_nonzero_pixels
        .ok_or_else(|| StepError::MissingState("gui_has_nonzero_pixels".to_string()))?;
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
        // 1. Workflow verifier rejects unblocked read-only writes and critical sim errors
        let wf_bad_ro = McpWorkflowOutcome {
            readonly_allowed_reads: true,
            readonly_blocked_writes: false,
            readonly_guided_allow_write: false,
            validation_passed: true,
            simulation_passed: true,
            critical_error_count: 0,
            gcode_file_count: 1,
            summary_file_exists: true,
        };
        assert!(verify_mcp_workflow_outcome(&wf_bad_ro).is_err());

        let wf_bad_sim = McpWorkflowOutcome {
            readonly_allowed_reads: true,
            readonly_blocked_writes: true,
            readonly_guided_allow_write: true,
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
