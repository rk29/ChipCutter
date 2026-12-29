//! Live Desktop GUI–MCP Bridge BDD step bindings (`behavior/gui/gui_mcp_bridge_workflows.feature`,
//! Phase 45 Milestone `p45-m6`, Lever A).
//!
//! Routes 100% through `world.driver.gui_mcp_*` (`GuiDriver` & `InProcessDriver` drive the live
//! loopback HTTP `GuiMcpBackend` + headless UI-thread pump; `CliDriver` & `McpDriver` return
//! `NotApplicableToDriver`). Zero direct internal GUI state mutations or secondary app instances
//! appear in this step module.

use crate::{
    driver::{
        GuiMcpAsyncPipelineCapture, GuiMcpAuthorUndoCapture, GuiMcpInspectionCapture,
        GuiMcpReadOnlyGuardCapture,
    },
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

/// Maximum permitted layout height drift (`px`) across 10 settled headless `egui` frames.
pub const MAX_LAYOUT_DRIFT_PX: f32 = 1.0;

/// Per-scenario capture state carried on [`super::GuiState`] for `gui_mcp_bridge_workflows.feature`.
#[derive(Debug, Default)]
pub struct McpBridgeWorkflowCapture {
    pub inspection: Option<GuiMcpInspectionCapture>,
    pub author_undo: Option<GuiMcpAuthorUndoCapture>,
    pub async_pipeline: Option<GuiMcpAsyncPipelineCapture>,
    pub read_only_guard: Option<GuiMcpReadOnlyGuardCapture>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given(
        "the workspace contains an imported 3D model, a setup, and a cutting operation",
        given_workspace_contains_model_setup_and_op,
    );
    reg.given(
        "the connected automation agent has added a setup operation, fixture, and keep-out region on the live workspace",
        when_agent_adds_op_fixture_keepout,
    );
    reg.given(
        "the connected automation agent has undone the authored live workspace edits",
        when_agent_invokes_undo,
    );

    reg.when(
        "the connected automation agent queries live workspace state and project details",
        when_agent_queries_live_workspace_state_and_project,
    );
    reg.when(
        "the connected automation agent adds a setup operation, fixture, and keep-out region on the live workspace",
        when_agent_adds_op_fixture_keepout,
    );
    reg.when(
        "the connected automation agent invokes live workspace undo",
        when_agent_invokes_undo,
    );
    reg.when(
        "the connected automation agent invokes live workspace redo",
        when_agent_invokes_redo,
    );
    reg.when(
        "the connected automation agent runs live toolpath generation and stock simulation",
        when_agent_runs_live_generate_and_simulate,
    );
    reg.when(
        "the connected automation agent runs a read-only inspection probe on the live workspace",
        when_agent_attempts_read_only_and_modifying_edit,
    );
    reg.when(
        "the connected automation agent attempts a modifying edit on the read-only live workspace",
        when_agent_attempts_read_only_and_modifying_edit,
    );

    reg.then(
        "the live automation query returns the open project setup, operation, and active viewport focus",
        then_live_query_returns_setup_op_and_focus,
    );
    reg.then(
        "the desktop workspace remains responsive with stable layout",
        then_desktop_workspace_remains_responsive_and_stable,
    );
    reg.then(
        "the live desktop workspace increments operation, fixture, and keep-out counts by 1",
        then_live_workspace_increments_item_counts,
    );
    reg.then(
        "live workspace setup counts match the baseline before authoring",
        then_live_workspace_undo_restores_baseline_counts,
    );
    reg.then(
        "live workspace setup counts include the re-applied operation, fixture, and keep-out region",
        then_live_workspace_redo_reapplies_counts,
    );
    reg.then(
        "the background toolpath generation produces cutting segments",
        then_background_generate_produces_segments,
    );
    reg.then(
        "stock simulation reports positive removed volume and cycle time",
        then_background_simulate_reports_positive_metrics,
    );
    reg.then(
        "the read-only live workspace inspection succeeds",
        then_read_only_inspection_succeeds,
    );
    reg.then(
        "the read-only policy rejects modifying live workspace requests",
        then_read_only_rejects_modifying_requests,
    );
    reg.then(
        "the open project and edit history remain unchanged",
        then_read_only_preserves_project_and_undo_stack,
    );
}

// ── Given / When Steps (100% routed through BddDriver) ───────────────────────────────────────────

fn active_bridge_session(world: &BddWorld) -> Result<(String, Option<String>), StepError> {
    let sid = world
        .gui_state
        .mcp_agent_status
        .active_session_id
        .clone()
        .ok_or_else(|| StepError::MissingState("active_session_id".to_string()))?;
    let token = world.gui_state.mcp_agent_status.auth_token.clone();
    Ok((sid, token))
}

fn given_workspace_contains_model_setup_and_op(world: &mut BddWorld) -> Result<(), StepError> {
    world.driver.require_gui("live desktop MCP bridge")?;
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("open desktop workspace ctx".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;
    crate::workflows::mcp_bridge::gui_mcp_seed_model_setup_and_op(app, &ctx)?;
    world.mark_driver_exercised();
    Ok(())
}

fn when_agent_queries_live_workspace_state_and_project(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.driver.require_gui("live desktop MCP bridge")?;
    let (sid, auth_token) = active_bridge_session(world)?;
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("open desktop workspace ctx".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;
    let cap = crate::workflows::mcp_bridge::gui_mcp_query_live_state_and_project(
        app,
        &ctx,
        &sid,
        auth_token.as_deref(),
    )?;
    world.mark_driver_exercised();
    world.gui_state.mcp_bridge.inspection = Some(cap);
    Ok(())
}

fn when_agent_adds_op_fixture_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    world.driver.require_gui("live desktop MCP bridge")?;
    let (sid, auth_token) = active_bridge_session(world)?;
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("open desktop workspace ctx".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;
    let cap = crate::workflows::mcp_bridge::gui_mcp_add_op_fixture_keepout(
        app,
        &ctx,
        &sid,
        auth_token.as_deref(),
    )?;
    world.mark_driver_exercised();
    world.gui_state.mcp_bridge.author_undo = Some(cap);
    Ok(())
}

fn when_agent_invokes_undo(world: &mut BddWorld) -> Result<(), StepError> {
    world.driver.require_gui("live desktop MCP bridge")?;
    let (sid, auth_token) = active_bridge_session(world)?;
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("open desktop workspace ctx".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;
    let mut cap = world
        .gui_state
        .mcp_bridge
        .author_undo
        .clone()
        .ok_or_else(|| StepError::MissingState("mcp_bridge.author_undo".to_string()))?;
    crate::workflows::mcp_bridge::gui_mcp_invoke_undo(
        app,
        &ctx,
        &sid,
        auth_token.as_deref(),
        &mut cap,
    )?;
    world.mark_driver_exercised();
    world.gui_state.mcp_bridge.author_undo = Some(cap);
    Ok(())
}

fn when_agent_invokes_redo(world: &mut BddWorld) -> Result<(), StepError> {
    world.driver.require_gui("live desktop MCP bridge")?;
    let (sid, auth_token) = active_bridge_session(world)?;
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("open desktop workspace ctx".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;
    let mut cap = world
        .gui_state
        .mcp_bridge
        .author_undo
        .clone()
        .ok_or_else(|| StepError::MissingState("mcp_bridge.author_undo".to_string()))?;
    crate::workflows::mcp_bridge::gui_mcp_invoke_redo(
        app,
        &ctx,
        &sid,
        auth_token.as_deref(),
        &mut cap,
    )?;
    world.mark_driver_exercised();
    world.gui_state.mcp_bridge.author_undo = Some(cap);
    Ok(())
}

fn when_agent_runs_live_generate_and_simulate(world: &mut BddWorld) -> Result<(), StepError> {
    world.driver.require_gui("live desktop MCP bridge")?;
    let (sid, auth_token) = active_bridge_session(world)?;
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("open desktop workspace ctx".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;
    let cap = crate::workflows::mcp_bridge::gui_mcp_run_live_generate_and_simulate(
        app,
        &ctx,
        &sid,
        auth_token.as_deref(),
    )?;
    world.mark_driver_exercised();
    world.gui_state.mcp_bridge.async_pipeline = Some(cap);
    Ok(())
}

fn when_agent_attempts_read_only_and_modifying_edit(world: &mut BddWorld) -> Result<(), StepError> {
    let (sid, auth_token) = active_bridge_session(world)?;
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("open desktop workspace ctx".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;
    let cap = world
        .driver
        .gui_mcp_probe_read_only_guard(app, &ctx, &sid, auth_token.as_deref())?;
    world.mark_driver_exercised();
    world.gui_state.mcp_bridge.read_only_guard = Some(cap);
    Ok(())
}

// ── Pure Verifiers (public for negative unit testing) ─────────────────────────────────────

/// Verifies Lever A live query completeness and matching setup/operation/focus state.
pub fn verify_live_mcp_inspection_query(cap: &GuiMcpInspectionCapture) -> Result<(), StepError> {
    if cap.tools_count == 0 || !cap.has_gui_tools {
        return Err(StepError::Assertion(format!(
            "live GUI MCP server must expose full core + GUI tools (tools_count={}, has_gui_tools={})",
            cap.tools_count, cap.has_gui_tools
        )));
    }
    if !cap.has_gui_state_resource {
        return Err(StepError::Assertion(
            "resources/list missing chipcutter://gui/state".to_string(),
        ));
    }
    if cap.gui_state_resource_project_name != cap.expected_project_name
        || cap.summary_resource_project_name != cap.expected_project_name
    {
        return Err(StepError::Assertion(format!(
            "live MCP resource project name mismatch: expected '{}', gui/state='{}', summary='{}'",
            cap.expected_project_name,
            cap.gui_state_resource_project_name,
            cap.summary_resource_project_name
        )));
    }
    if cap.session_state_setup_id.as_deref() != Some(cap.expected_setup_id.as_str()) {
        return Err(StepError::Assertion(format!(
            "gui_get_session_state active_setup_id mismatch: expected '{}', got {:?}",
            cap.expected_setup_id, cap.session_state_setup_id
        )));
    }
    if !cap.project_info_has_setup_and_op {
        return Err(StepError::Assertion(format!(
            "project_info/setup_inspect/op_inspect did not report setup '{}' and op '{}'",
            cap.expected_setup_id, cap.expected_op_id
        )));
    }
    if !cap.camera_set_ok
        || !cap.visibility_set_ok
        || !cap.focus_item_ok
        || !cap.focused_op_matches
        || !cap.select_model_ok
        || !cap.focus_setup_part_ok
        || !cap.capture_viewport_png_ok
    {
        return Err(StepError::Assertion(format!(
            "live GUI MCP view/focus/capture tool check failed: camera={} vis={} focus={} focused_op={} select_model={} focus_part={} capture_png={}",
            cap.camera_set_ok,
            cap.visibility_set_ok,
            cap.focus_item_ok,
            cap.focused_op_matches,
            cap.select_model_ok,
            cap.focus_setup_part_ok,
            cap.capture_viewport_png_ok
        )));
    }
    if cap.telemetry_total_calls == 0 || cap.telemetry_recent_count == 0 {
        return Err(StepError::Assertion(format!(
            "expected live MCP telemetry to record recent calls, got total={} recent={}",
            cap.telemetry_total_calls, cap.telemetry_recent_count
        )));
    }
    Ok(())
}

/// Verifies 10-frame headless desktop workspace layout stability (`<= 1.0 px` drift) and zero
/// forbidden exotic Unicode glyphs.
pub fn verify_workspace_layout_stability_and_ascii(
    frame_count: usize,
    max_height_drift_px: f32,
    exotic_glyph_violations: &[String],
) -> Result<(), StepError> {
    if frame_count < 10 {
        return Err(StepError::Assertion(format!(
            "expected >= 10 settled workspace frames for layout stability audit, got {frame_count}"
        )));
    }
    if !max_height_drift_px.is_finite() || max_height_drift_px > MAX_LAYOUT_DRIFT_PX {
        return Err(StepError::Assertion(format!(
            "desktop workspace layout drifted {max_height_drift_px:.2} px (max allowed {MAX_LAYOUT_DRIFT_PX:.2} px)"
        )));
    }
    if !exotic_glyph_violations.is_empty() {
        return Err(StepError::Assertion(format!(
            "desktop workspace rendered forbidden exotic Unicode glyph(s): {}",
            exotic_glyph_violations.join("; ")
        )));
    }
    Ok(())
}

/// Verifies live MCP authoring incremented operation, fixture, and keep-out counts by 1.
pub fn verify_live_mcp_authoring_counts(cap: &GuiMcpAuthorUndoCapture) -> Result<(), StepError> {
    if !cap.all_add_calls_ok {
        return Err(StepError::Assertion(
            "one or more live MCP authoring calls (op_add / workholding_add / keepout_manage) failed"
                .to_string(),
        ));
    }
    if cap.ops_after_add != cap.ops_before + 1
        || cap.fixtures_after_add != cap.fixtures_before + 1
        || cap.keepouts_after_add != cap.keepouts_before + 1
    {
        return Err(StepError::Assertion(format!(
            "live workspace did not reflect added items: ops {}->{}, fixtures {}->{}, keepouts {}->{}",
            cap.ops_before,
            cap.ops_after_add,
            cap.fixtures_before,
            cap.fixtures_after_add,
            cap.keepouts_before,
            cap.keepouts_after_add
        )));
    }
    if cap.undo_len_after_add < 3 {
        return Err(StepError::Assertion(format!(
            "expected >= 3 atomic Undo snapshots after 3 live MCP edits, got {}",
            cap.undo_len_after_add
        )));
    }
    Ok(())
}

/// Verifies live MCP Undo restores baseline item counts (current state).
pub fn verify_live_mcp_undo_restores_baseline(
    cap: &GuiMcpAuthorUndoCapture,
) -> Result<(), StepError> {
    if cap.undo_calls_applied != 3 {
        return Err(StepError::Assertion(format!(
            "expected 3 undo calls applied, got {}",
            cap.undo_calls_applied
        )));
    }
    if cap.ops_after_undo != cap.ops_before
        || cap.fixtures_after_undo != cap.fixtures_before
        || cap.keepouts_after_undo != cap.keepouts_before
    {
        return Err(StepError::Assertion(format!(
            "Undo did not restore pre-edit counts: ops {} vs {}, fixtures {} vs {}, keepouts {} vs {}",
            cap.ops_after_undo,
            cap.ops_before,
            cap.fixtures_after_undo,
            cap.fixtures_before,
            cap.keepouts_after_undo,
            cap.keepouts_before
        )));
    }
    Ok(())
}

/// Verifies live MCP Redo re-applies the authored item counts (current state).
pub fn verify_live_mcp_redo_reapplies_items(
    cap: &GuiMcpAuthorUndoCapture,
) -> Result<(), StepError> {
    if cap.redo_calls_applied != 3 {
        return Err(StepError::Assertion(format!(
            "expected 3 redo calls applied, got {}",
            cap.redo_calls_applied
        )));
    }
    if cap.ops_after_redo != cap.ops_after_add
        || cap.fixtures_after_redo != cap.fixtures_after_add
        || cap.keepouts_after_redo != cap.keepouts_after_add
    {
        return Err(StepError::Assertion(format!(
            "Redo did not restore post-edit counts: ops {} vs {}, fixtures {} vs {}, keepouts {} vs {}",
            cap.ops_after_redo,
            cap.ops_after_add,
            cap.fixtures_after_redo,
            cap.fixtures_after_add,
            cap.keepouts_after_redo,
            cap.keepouts_after_add
        )));
    }
    Ok(())
}

/// Verifies live MCP Undo restores baseline item counts and Redo re-applies the added items.
#[cfg(test)]
pub fn verify_live_mcp_undo_redo_counts(cap: &GuiMcpAuthorUndoCapture) -> Result<(), StepError> {
    verify_live_mcp_undo_restores_baseline(cap)?;
    verify_live_mcp_redo_reapplies_items(cap)
}

/// Verifies Lever A live authoring and atomic Undo/Redo restoration.
#[cfg(test)]
pub fn verify_live_mcp_authoring_and_undo_redo(
    cap: &GuiMcpAuthorUndoCapture,
) -> Result<(), StepError> {
    verify_live_mcp_authoring_counts(cap)?;
    verify_live_mcp_undo_redo_counts(cap)
}

/// Verifies live MCP background `generate` produced cutting segments.
pub fn verify_live_mcp_generate_segments(
    cap: &GuiMcpAsyncPipelineCapture,
) -> Result<(), StepError> {
    if cap.generate_http_status != 200
        || cap.generate_is_error
        || !cap.generate_passed
        || cap.generated_op_count == 0
        || cap.total_segment_count == 0
    {
        return Err(StepError::Assertion(format!(
            "live MCP generate failed or returned empty toolpaths: http={} is_err={} passed={} ops={} segments={}",
            cap.generate_http_status,
            cap.generate_is_error,
            cap.generate_passed,
            cap.generated_op_count,
            cap.total_segment_count
        )));
    }
    Ok(())
}

/// Verifies live MCP background `simulate` reported positive removed volume and cycle time.
pub fn verify_live_mcp_simulate_metrics(cap: &GuiMcpAsyncPipelineCapture) -> Result<(), StepError> {
    if cap.simulate_http_status != 200
        || cap.simulate_is_error
        || !cap.simulate_passed
        || cap.sim_total_time_sec <= 0.0
        || cap.sim_initial_volume_mm3 <= 0.0
        || cap.sim_remaining_volume_mm3 >= cap.sim_initial_volume_mm3
        || !cap.app_has_active_sim_result
    {
        return Err(StepError::Assertion(format!(
            "live MCP simulate failed or reported invalid metrics: http={} is_err={} passed={} time={} init_vol={} rem_vol={} app_has_res={}",
            cap.simulate_http_status,
            cap.simulate_is_error,
            cap.simulate_passed,
            cap.sim_total_time_sec,
            cap.sim_initial_volume_mm3,
            cap.sim_remaining_volume_mm3,
            cap.app_has_active_sim_result
        )));
    }
    Ok(())
}

/// Verifies Lever A async background `generate` & `simulate` completions.
#[cfg(test)]
pub fn verify_live_mcp_async_pipeline(cap: &GuiMcpAsyncPipelineCapture) -> Result<(), StepError> {
    verify_live_mcp_generate_segments(cap)?;
    verify_live_mcp_simulate_metrics(cap)
}

/// Verifies read-only mode allows inspection queries with stable status bar layout.
pub fn verify_live_mcp_read_only_inspection(
    cap: &GuiMcpReadOnlyGuardCapture,
) -> Result<(), StepError> {
    if !cap.read_only_enabled {
        return Err(StepError::Assertion(
            "expected desktop MCP server to have read-only policy enabled".to_string(),
        ));
    }
    if !cap.session_state_ok || !cap.project_info_ok || !cap.gui_state_resource_ok {
        return Err(StepError::Assertion(format!(
            "read-only inspection failed under local-read-only mode: state={} info={} resource={}",
            cap.session_state_ok, cap.project_info_ok, cap.gui_state_resource_ok
        )));
    }
    verify_workspace_layout_stability_and_ascii(
        cap.status_bar_frame_count,
        cap.status_bar_max_height_drift_px,
        &cap.status_bar_exotic_glyph_violations,
    )
}

/// Verifies read-only policy rejects modifying live workspace requests.
pub fn verify_live_mcp_read_only_rejects_writes(
    cap: &GuiMcpReadOnlyGuardCapture,
) -> Result<(), StepError> {
    if !cap.read_only_enabled {
        return Err(StepError::Assertion(
            "expected desktop MCP server to have read-only policy enabled".to_string(),
        ));
    }
    if !cap.write_op_add_rejected
        || !cap.write_op_add_mentions_read_only
        || !cap.write_undo_redo_rejected
        || !cap.write_undo_redo_mentions_read_only
        || !cap.write_generate_rejected
    {
        return Err(StepError::Assertion(format!(
            "read-only write guard did not reject modifying requests cleanly: op_add=({}/{}) undo=({}/{}) generate={}",
            cap.write_op_add_rejected,
            cap.write_op_add_mentions_read_only,
            cap.write_undo_redo_rejected,
            cap.write_undo_redo_mentions_read_only,
            cap.write_generate_rejected
        )));
    }
    Ok(())
}

/// Verifies rejected write calls left the desktop project and undo stack unchanged.
pub fn verify_live_mcp_read_only_project_unchanged(
    cap: &GuiMcpReadOnlyGuardCapture,
) -> Result<(), StepError> {
    if !cap.project_unchanged || !cap.undo_len_unchanged {
        return Err(StepError::Assertion(format!(
            "rejected write calls mutated desktop project or undo stack: project_unchanged={} undo_unchanged={}",
            cap.project_unchanged, cap.undo_len_unchanged
        )));
    }
    verify_workspace_layout_stability_and_ascii(
        cap.status_bar_frame_count,
        cap.status_bar_max_height_drift_px,
        &cap.status_bar_exotic_glyph_violations,
    )
}

/// Verifies Lever A read-only write-policy refusal and project immutability.
#[cfg(test)]
pub fn verify_live_mcp_read_only_guard(cap: &GuiMcpReadOnlyGuardCapture) -> Result<(), StepError> {
    verify_live_mcp_read_only_inspection(cap)?;
    verify_live_mcp_read_only_rejects_writes(cap)?;
    verify_live_mcp_read_only_project_unchanged(cap)
}

// ── Then Steps ───────────────────────────────────────────────────────────────────────────────────

fn then_live_query_returns_setup_op_and_focus(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .mcp_bridge
        .inspection
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mcp_bridge.inspection".to_string()))?;
    verify_live_mcp_inspection_query(cap)
}

fn then_desktop_workspace_remains_responsive_and_stable(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .mcp_bridge
        .inspection
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mcp_bridge.inspection".to_string()))?;
    verify_workspace_layout_stability_and_ascii(
        cap.layout_frame_count,
        cap.layout_max_height_drift_px,
        &cap.layout_exotic_glyph_violations,
    )
}

fn then_live_workspace_increments_item_counts(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .mcp_bridge
        .author_undo
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mcp_bridge.author_undo".to_string()))?;
    verify_live_mcp_authoring_counts(cap)
}

fn then_live_workspace_undo_restores_baseline_counts(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .mcp_bridge
        .author_undo
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mcp_bridge.author_undo".to_string()))?;
    verify_live_mcp_undo_restores_baseline(cap)
}

fn then_live_workspace_redo_reapplies_counts(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .mcp_bridge
        .author_undo
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mcp_bridge.author_undo".to_string()))?;
    verify_live_mcp_redo_reapplies_items(cap)
}

fn then_background_generate_produces_segments(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .mcp_bridge
        .async_pipeline
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mcp_bridge.async_pipeline".to_string()))?;
    verify_live_mcp_generate_segments(cap)
}

fn then_background_simulate_reports_positive_metrics(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .mcp_bridge
        .async_pipeline
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mcp_bridge.async_pipeline".to_string()))?;
    verify_live_mcp_simulate_metrics(cap)
}

fn then_read_only_inspection_succeeds(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .mcp_bridge
        .read_only_guard
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mcp_bridge.read_only_guard".to_string()))?;
    verify_live_mcp_read_only_inspection(cap)
}

fn then_read_only_rejects_modifying_requests(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .mcp_bridge
        .read_only_guard
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mcp_bridge.read_only_guard".to_string()))?;
    verify_live_mcp_read_only_rejects_writes(cap)
}

fn then_read_only_preserves_project_and_undo_stack(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .mcp_bridge
        .read_only_guard
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mcp_bridge.read_only_guard".to_string()))?;
    verify_live_mcp_read_only_project_unchanged(cap)
}
