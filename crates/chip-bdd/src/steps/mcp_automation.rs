//! BDD step definitions for MCP automation and desktop assistant collaboration:
//! - `behavior/automation/mcp_and_cli_automation.feature`

use crate::{
    driver::DriverMcpSecurityUndoOutcome,
    registry::{StepError, StepRegistry},
    workflows::mcp_automation::{
        GuiMcpViewportOutcome, GuiMcpViewportRequest, McpSecurityUndoRequest, McpWorkflowOutcome,
        McpWorkflowRequest, run_gui_mcp_viewport_inspection, run_mcp_project_build_workflow,
        run_mcp_security_and_undo,
    },
    world::BddWorld,
};

/// Mutable state for local CAM automation and desktop assistant collaboration scenarios.
#[derive(Debug, Default)]
pub struct McpAutomationState {
    pub workflow_req: Option<McpWorkflowRequest>,
    pub workflow_out: Option<McpWorkflowOutcome>,
    pub security_req: Option<McpSecurityUndoRequest>,
    pub security_out: Option<DriverMcpSecurityUndoOutcome>,
    pub gui_viewport_req: Option<GuiMcpViewportRequest>,
    pub gui_viewport_out: Option<GuiMcpViewportOutcome>,
}

/// Registers canonical step bindings for MCP automation scenarios.
pub fn register(reg: &mut StepRegistry) {
    // ── Scenario 1: Automated CAM workflow (read-only guard + --allow-write end-to-end) ──
    reg.given(
        "a randomized valid flat-plate machining job specification for automated CAM authoring",
        given_randomized_plate_for_automation,
    );
    reg.when(
        "I verify read-only mode protection and then author, validate, simulate, and post the machining job through the local automation server",
        when_author_verify_and_post_via_automation,
    );
    reg.then(
        "read-only mode refuses project edits while write-enabled automation completes validation and stock simulation with zero rapid crashes or gouges and posts verified G-code",
        then_automation_workflow_verified_and_posted,
    );

    // ── Scenario 2: Security (non-loopback bearer auth, 401, 403) & Undo preservation ──
    reg.given(
        "a local automation server configured with access token protection and an active machining project",
        given_token_protected_automation_server,
    );
    reg.when(
        "I send unauthorized, wrong-token, cross-origin, and unauthenticated network bind requests followed by an authorized edit and Undo",
        when_exercise_security_and_undo,
    );
    reg.then(
        "unauthorized, cross-origin, and unauthenticated network bind attempts are refused without modifying the project while the authorized edit applies cleanly and Undo restores the prior state",
        then_security_enforced_and_undo_restored,
    );

    // ── Scenario 3 (@gui): Live desktop inspection, camera, visibility, & viewport PNG capture ──
    reg.given(
        "a desktop session with an open machining project and the embedded local automation server enabled",
        given_desktop_session_with_automation_server,
    );
    reg.when(
        "I inspect live session state, switch the viewport camera view, toggle display layers, and capture a viewport preview image through the automation server",
        when_inspect_camera_visibility_and_capture_viewport,
    );
    reg.then(
        "the session report matches the open project, the camera and visibility toggles take effect, and the captured viewport preview is a valid non-empty image",
        then_desktop_session_and_viewport_capture_verified,
    );
}

// ── Scenario 1 ───────────────────────────────────────────────────────────────────────────────────

fn given_randomized_plate_for_automation(world: &mut BddWorld) -> Result<(), StepError> {
    let stock_x_mm = world.rng.f64_step("mcp_stock_x_mm", 90.0, 120.0, 10.0);
    let stock_y_mm = world.rng.f64_step("mcp_stock_y_mm", 56.0, 76.0, 4.0);
    let stock_z_mm = world.rng.f64_step("mcp_stock_z_mm", 6.0, 10.0, 2.0);
    let pocket_width_mm = world.rng.f64_step("mcp_pocket_w_mm", 28.0, 40.0, 4.0);
    let pocket_height_mm = world.rng.f64_step("mcp_pocket_h_mm", 18.0, 26.0, 2.0);
    let pocket_depth_mm = world.rng.f64_step("mcp_pocket_depth_mm", 2.0, 4.0, 0.5);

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

fn when_author_verify_and_post_via_automation(world: &mut BddWorld) -> Result<(), StepError> {
    let req = world
        .mcp_automation
        .workflow_req
        .clone()
        .ok_or_else(|| StepError::Execution("missing workflow_req".to_string()))?;
    let out = run_mcp_project_build_workflow(&mut *world.driver, &req)?;
    world.mark_driver_exercised();
    world.mcp_automation.workflow_out = Some(out);
    Ok(())
}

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
    if out.gcode_file_count == 0 || !out.summary_file_exists {
        return Err(StepError::Assertion(format!(
            "verified G-code output and build_summary.json must be written (files={}, summary={})",
            out.gcode_file_count, out.summary_file_exists
        )));
    }
    Ok(())
}

fn then_automation_workflow_verified_and_posted(world: &mut BddWorld) -> Result<(), StepError> {
    let out = world
        .mcp_automation
        .workflow_out
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing workflow_out".to_string()))?;
    verify_mcp_workflow_outcome(out)
}

// ── Scenario 2 ───────────────────────────────────────────────────────────────────────────────────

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

fn when_exercise_security_and_undo(world: &mut BddWorld) -> Result<(), StepError> {
    let req = world
        .mcp_automation
        .security_req
        .clone()
        .ok_or_else(|| StepError::Execution("missing security_req".to_string()))?;
    let out = run_mcp_security_and_undo(&mut *world.driver, &req)?;
    world.mark_driver_exercised();
    world.mcp_automation.security_out = Some(out);
    Ok(())
}

pub(crate) fn verify_mcp_security_and_undo_outcome(
    out: &DriverMcpSecurityUndoOutcome,
) -> Result<(), StepError> {
    if !out.unauthenticated_network_bind_refused {
        return Err(StepError::Assertion(
            "non-loopback 0.0.0.0 bind without a bearer token must be strictly refused".to_string(),
        ));
    }
    if out.missing_token_status != 401 {
        return Err(StepError::Assertion(format!(
            "missing bearer token must return HTTP 401, got {}",
            out.missing_token_status
        )));
    }
    if out.wrong_token_status != 401 {
        return Err(StepError::Assertion(format!(
            "wrong bearer token must return HTTP 401, got {}",
            out.wrong_token_status
        )));
    }
    if out.cross_origin_status != 403 {
        return Err(StepError::Assertion(format!(
            "cross-origin Origin header must return HTTP 403, got {}",
            out.cross_origin_status
        )));
    }
    if !out.project_untouched_after_rejections {
        return Err(StepError::Assertion(
            "rejected unauthorized/cross-origin requests must not modify the project".to_string(),
        ));
    }
    if !out.authorized_edit_applied {
        return Err(StepError::Assertion(
            "authorized edit with valid bearer token must apply cleanly".to_string(),
        ));
    }
    if !out.undo_restored_prior_state {
        return Err(StepError::Assertion(
            "Undo must restore the exact prior project state after an automated edit".to_string(),
        ));
    }
    Ok(())
}

fn then_security_enforced_and_undo_restored(world: &mut BddWorld) -> Result<(), StepError> {
    let out = world
        .mcp_automation
        .security_out
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing security_out".to_string()))?;
    verify_mcp_security_and_undo_outcome(out)
}

// ── Scenario 3 (@gui) ────────────────────────────────────────────────────────────────────────────

fn given_desktop_session_with_automation_server(world: &mut BddWorld) -> Result<(), StepError> {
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

fn when_inspect_camera_visibility_and_capture_viewport(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let req = world
        .mcp_automation
        .gui_viewport_req
        .clone()
        .ok_or_else(|| StepError::Execution("missing gui_viewport_req".to_string()))?;
    let out = run_gui_mcp_viewport_inspection(&mut *world.driver, &req)?;
    world.mark_driver_exercised();
    world.mcp_automation.gui_viewport_out = Some(out);
    Ok(())
}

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
    if !out.png_valid_header
        || out.captured_width != req.width
        || out.captured_height != req.height
        || !out.has_nonzero_pixels
    {
        return Err(StepError::Assertion(format!(
            "viewport preview must be a valid non-empty {}x{} PNG (header={}, got {}x{}, nonzero={})",
            req.width,
            req.height,
            out.png_valid_header,
            out.captured_width,
            out.captured_height,
            out.has_nonzero_pixels
        )));
    }
    Ok(())
}

fn then_desktop_session_and_viewport_capture_verified(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let req = world
        .mcp_automation
        .gui_viewport_req
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing gui_viewport_req".to_string()))?;
    let out = world
        .mcp_automation
        .gui_viewport_out
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing gui_viewport_out".to_string()))?;
    verify_gui_mcp_viewport_outcome(req, out)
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
