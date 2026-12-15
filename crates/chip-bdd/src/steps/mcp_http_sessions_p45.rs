//! Honest MCP HTTP session lifecycle, chunked transfer framing, security rejection, and
//! structured executor error BDD step bindings for
//! `behavior/automation/mcp_http_sessions_and_errors.feature` (`p45-m5`).
//!
//! Routes 100% through `world.driver.mcp_http_*` and `world.driver.mcp_trigger_executor_error`
//! (`McpDriver` executes over real loopback TCP HTTP + `McpSessionRegistry`; `InProcess`, `Cli`,
//! and `Gui` return `StepError::NotApplicableToDriver`).

use chip_project::ProjectDocument;

#[cfg(test)]
pub use crate::driver::{McpExecutorErrorRecord, McpHttpRejectRecord, McpTrackedClientSummary};
pub use crate::driver::{
    McpExecutorErrorsCapture, McpHttpChunkedPingCapture, McpHttpIdleExpiryCapture,
    McpHttpMultiSessionCapture, McpHttpRejectionsCapture,
};
use crate::{
    registry::{StepError, StepRegistry},
    steps::params::{McpExecutorErrorCase, McpHttpRejectCase},
    world::BddWorld,
};

/// Mutable per-scenario state slot on [`BddWorld`] for `mcp_http_sessions_and_errors.feature`.
#[derive(Debug, Default)]
pub struct McpHttpSessionsState {
    pub project_name: String,
    pub multi_session: Option<McpHttpMultiSessionCapture>,
    pub established_session_id: Option<String>,
    pub established_client_name: Option<String>,
    pub established_client_version: Option<String>,
    pub idle_expiry: Option<McpHttpIdleExpiryCapture>,
    pub chunked_ping: McpHttpChunkedPingCapture,
    pub rejections: McpHttpRejectionsCapture,
    pub executor_errors: McpExecutorErrorsCapture,
}

/// Registers all `mcp_http_sessions_and_errors.feature` step bindings on `reg`.
pub fn register(reg: &mut StepRegistry) {
    reg.given(
        "a local automation server running with an active machining project",
        given_local_automation_server_running_with_project,
    );
    reg.given(
        "an automation client has established an active session",
        given_automation_client_established_session,
    );

    reg.when(
        "multiple automation clients connect with distinct client identities",
        when_multiple_clients_connect_with_distinct_identities,
    );
    reg.when(
        "one automation client explicitly disconnects its session",
        when_one_client_explicitly_disconnects,
    );
    reg.when(
        "the idle automation session exceeds the inactivity timeout and the client sends a follow-up request",
        when_idle_session_expires_and_client_follows_up,
    );
    reg.when(
        "an automation client sends a chunked automation message",
        when_client_sends_chunked_message,
    );
    reg.when(
        "the automation client sends a health ping and an initialization notification",
        when_client_sends_health_ping_and_initialized,
    );
    reg.when_param(
        "an automation client sends a request with {case:McpHttpRejectCase} to the local automation server",
        when_client_sends_http_reject_probe,
    );
    reg.when_param(
        "an automation client requests an action with {case:McpExecutorErrorCase}",
        when_client_triggers_executor_error,
    );

    reg.then(
        "the local automation server tracks each active client session with its identity",
        then_tracks_active_sessions_with_identities,
    );
    reg.then(
        "the disconnected session is removed while remaining client sessions stay active",
        then_disconnected_session_removed_others_stay_active,
    );
    reg.then(
        "the idle session is removed from active tracking before the follow-up request revives its original identity cleanly",
        then_idle_session_expired_and_revived_cleanly,
    );
    reg.then(
        "the local automation server accepts the chunked message, acknowledges the health ping, and completes session initialization cleanly",
        then_chunked_ping_and_init_succeed,
    );
    reg.then(
        "the local automation server rejects every malformed, unknown, invalid-session, cross-origin, and non-local request without modifying project state",
        then_http_rejections_enforced_without_mutation,
    );
    reg.then(
        "the local automation server returns a structured error for each invalid automation request without altering state",
        then_executor_errors_structured_without_altering_state,
    );
}

// ── Given ────────────────────────────────────────────────────────────────────────────────────────

fn given_local_automation_server_running_with_project(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("mcp_http_proj_id", 100, 999);
    let project_name = format!("Loopback Automation Job {suffix}");
    let project = ProjectDocument::new(&project_name);
    world.driver.mcp_http_start_server(&project, None, 120)?;
    world.mark_driver_exercised();
    world.project = Some(project);
    world.mcp_http_sessions.project_name = project_name;
    Ok(())
}

fn given_automation_client_established_session(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .driver
        .mcp_http_connect_clients(&[("Shop-Inspector", Some("2.1.0"), None)])?;
    world.mark_driver_exercised();
    let sid = cap
        .connected_session_ids
        .first()
        .cloned()
        .ok_or_else(|| StepError::Execution("expected established session id".to_string()))?;
    world.mcp_http_sessions.established_session_id = Some(sid);
    world.mcp_http_sessions.established_client_name = Some("Shop-Inspector".to_string());
    world.mcp_http_sessions.established_client_version = Some("2.1.0".to_string());
    Ok(())
}

// ── When ─────────────────────────────────────────────────────────────────────────────────────────

fn when_multiple_clients_connect_with_distinct_identities(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    // Client 1 identifies via `clientInfo`; Client 2 identifies via `User-Agent` header fallback!
    let cap = world.driver.mcp_http_connect_clients(&[
        ("Shop-Planner", Some("1.4.0"), None),
        ("", None, Some("Mill-Assistant/3.2.0 (Linux)")),
    ])?;
    world.mark_driver_exercised();
    world.mcp_http_sessions.multi_session = Some(cap);
    Ok(())
}

fn when_one_client_explicitly_disconnects(world: &mut BddWorld) -> Result<(), StepError> {
    let mut cap = world
        .mcp_http_sessions
        .multi_session
        .clone()
        .ok_or_else(|| StepError::MissingState("mcp_http_sessions.multi_session".to_string()))?;
    let to_disconnect = cap
        .connected_session_ids
        .last()
        .cloned()
        .ok_or_else(|| StepError::MissingState("second connected session id".to_string()))?;
    world
        .driver
        .mcp_http_disconnect_session(&to_disconnect, &mut cap)?;
    world.mark_driver_exercised();
    world.mcp_http_sessions.multi_session = Some(cap);
    Ok(())
}

fn when_idle_session_expires_and_client_follows_up(world: &mut BddWorld) -> Result<(), StepError> {
    let sid = world
        .mcp_http_sessions
        .established_session_id
        .clone()
        .ok_or_else(|| StepError::MissingState("established_session_id".to_string()))?;
    let name = world
        .mcp_http_sessions
        .established_client_name
        .clone()
        .unwrap_or_else(|| "Shop-Inspector".to_string());
    let ver = world.mcp_http_sessions.established_client_version.clone();
    let cap = world
        .driver
        .mcp_http_expire_and_followup(&sid, &name, ver.as_deref(), 260)?;
    world.mark_driver_exercised();
    world.mcp_http_sessions.idle_expiry = Some(cap);
    Ok(())
}

fn when_client_sends_chunked_message(world: &mut BddWorld) -> Result<(), StepError> {
    let expected_name = world.mcp_http_sessions.project_name.clone();
    let mut cap = world.mcp_http_sessions.chunked_ping.clone();
    world
        .driver
        .mcp_http_send_chunked_message(&expected_name, &mut cap)?;
    world.mark_driver_exercised();
    world.mcp_http_sessions.chunked_ping = cap;
    Ok(())
}

fn when_client_sends_health_ping_and_initialized(world: &mut BddWorld) -> Result<(), StepError> {
    let mut cap = world.mcp_http_sessions.chunked_ping.clone();
    world
        .driver
        .mcp_http_send_health_ping_and_initialized(&mut cap)?;
    world.mark_driver_exercised();
    world.mcp_http_sessions.chunked_ping = cap;
    Ok(())
}

fn when_client_sends_http_reject_probe(
    world: &mut BddWorld,
    case: McpHttpRejectCase,
) -> Result<(), StepError> {
    let rec = world.driver.mcp_http_send_reject_probe(case)?;
    let unchanged = world.driver.mcp_http_manifest_unchanged()?;
    world.mark_driver_exercised();
    world.mcp_http_sessions.rejections.probes.insert(case, rec);
    world
        .mcp_http_sessions
        .rejections
        .project_manifest_unchanged = unchanged;
    Ok(())
}

fn when_client_triggers_executor_error(
    world: &mut BddWorld,
    case: McpExecutorErrorCase,
) -> Result<(), StepError> {
    let rec = world.driver.mcp_trigger_executor_error(case)?;
    world.mark_driver_exercised();
    world
        .mcp_http_sessions
        .executor_errors
        .records
        .insert(case, rec);
    Ok(())
}

// ── Pure Verifiers (public for Rule 4 negative tests) ────────────────────────────────────────────

/// Verifies Scenario 1 active session identity tracking.
pub fn verify_mcp_http_multi_session_identities(
    cap: &McpHttpMultiSessionCapture,
) -> Result<(), StepError> {
    if cap.active_count_while_connected < 2 || cap.connected_session_ids.len() < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 concurrent tracked MCP HTTP sessions, got active={} connected={}",
            cap.active_count_while_connected,
            cap.connected_session_ids.len()
        )));
    }
    if cap.connected_session_ids[0] == cap.connected_session_ids[1] {
        return Err(StepError::Assertion(
            "concurrent MCP HTTP sessions must receive distinct Mcp-Session-Id values".to_string(),
        ));
    }
    for expected in &cap.expected_client_names {
        let found = cap
            .tracked_while_connected
            .iter()
            .any(|s| s.client_name == *expected && s.tool_call_count >= 1);
        if !found {
            return Err(StepError::Assertion(format!(
                "tracked sessions missing expected client identity '{expected}' with tool_call_count >= 1: {:?}",
                cap.tracked_while_connected
            )));
        }
    }
    if cap.session_change_callbacks == 0 {
        return Err(StepError::Assertion(
            "expected session lifecycle callback to fire on client connection".to_string(),
        ));
    }
    Ok(())
}

/// Verifies Scenario 1 explicit `DELETE /mcp` teardown leaves sibling sessions active.
pub fn verify_mcp_http_disconnect_teardown(
    cap: &McpHttpMultiSessionCapture,
) -> Result<(), StepError> {
    if cap.delete_http_status != 204 {
        return Err(StepError::Assertion(format!(
            "expected HTTP 204 No Content on DELETE /mcp, got {}",
            cap.delete_http_status
        )));
    }
    if cap.disconnected_session_id.trim().is_empty() {
        return Err(StepError::Assertion(
            "disconnected_session_id must be recorded".to_string(),
        ));
    }
    if cap
        .remaining_session_ids
        .contains(&cap.disconnected_session_id)
    {
        return Err(StepError::Assertion(format!(
            "disconnected session '{}' still present in active snapshot",
            cap.disconnected_session_id
        )));
    }
    if cap.active_count_after_delete + 1 != cap.active_count_while_connected
        || cap.active_count_after_delete == 0
    {
        return Err(StepError::Assertion(format!(
            "expected active count to drop by 1 on DELETE (before={}, after={})",
            cap.active_count_while_connected, cap.active_count_after_delete
        )));
    }
    Ok(())
}

/// Verifies Scenario 2 idle TTL expiry sweep and clean identity revival on follow-up request.
pub fn verify_mcp_http_idle_expiry_capture(
    cap: &McpHttpIdleExpiryCapture,
) -> Result<(), StepError> {
    if cap.active_count_before_expiry != 1 {
        return Err(StepError::Assertion(format!(
            "expected 1 active session before expiry, got {}",
            cap.active_count_before_expiry
        )));
    }
    if cap.active_count_after_expiry != 0 {
        return Err(StepError::Assertion(format!(
            "expected idle session to expire (active_count == 0), got {}",
            cap.active_count_after_expiry
        )));
    }
    if !cap.expiry_callback_fired {
        return Err(StepError::Assertion(
            "expected idle expiry sweep to invoke session-change callback".to_string(),
        ));
    }
    if cap.followup_http_status != 200 || cap.followup_returned_session_id != cap.session_id {
        return Err(StepError::Assertion(format!(
            "expected follow-up request to revive session '{}' with HTTP 200, got status={} sid='{}'",
            cap.session_id, cap.followup_http_status, cap.followup_returned_session_id
        )));
    }
    if cap.active_count_after_followup != 1
        || cap.revived_client_name != cap.original_client_name
        || cap.revived_client_version != cap.original_client_version
    {
        return Err(StepError::Assertion(format!(
            "revived session identity mismatch: active={}, name='{}' vs '{}', ver={:?} vs {:?}",
            cap.active_count_after_followup,
            cap.revived_client_name,
            cap.original_client_name,
            cap.revived_client_version,
            cap.original_client_version
        )));
    }
    Ok(())
}

/// Verifies Scenario 3 chunked transfer framing, `/health`, `ping`, and `notifications/initialized`.
pub fn verify_mcp_http_chunked_ping_capture(
    cap: &McpHttpChunkedPingCapture,
) -> Result<(), StepError> {
    if cap.chunked_http_status != 200
        || !cap.chunked_response_has_result
        || !cap.chunked_project_name_matched
    {
        return Err(StepError::Assertion(format!(
            "chunked Transfer-Encoding request failed: status={}, has_result={}, name_matched={}",
            cap.chunked_http_status,
            cap.chunked_response_has_result,
            cap.chunked_project_name_matched
        )));
    }
    if cap.health_http_status != 200 || !cap.health_status_ok {
        return Err(StepError::Assertion(format!(
            "GET /health failed: status={}, ok={}",
            cap.health_http_status, cap.health_status_ok
        )));
    }
    if cap.ping_http_status != 200 || !cap.ping_has_result || cap.stateless_ping_count == 0 {
        return Err(StepError::Assertion(format!(
            "JSON-RPC ping failed: status={}, has_result={}, stateless_count={}",
            cap.ping_http_status, cap.ping_has_result, cap.stateless_ping_count
        )));
    }
    if cap.init_http_status != 200
        || !cap.init_minted_session_id.starts_with("chipmcp-")
        || cap.initialized_notif_http_status != 202
    {
        return Err(StepError::Assertion(format!(
            "initialize/initialized handshake failed: init_status={}, sid='{}', notif_status={}",
            cap.init_http_status, cap.init_minted_session_id, cap.initialized_notif_http_status
        )));
    }
    Ok(())
}

/// Verifies Scenario 4 HTTP security & JSON-RPC protocol rejections across all 5 cases.
pub fn verify_mcp_http_rejections_capture(cap: &McpHttpRejectionsCapture) -> Result<(), StepError> {
    for case in McpHttpRejectCase::ALL {
        let rec = cap.probes.get(&case).ok_or_else(|| {
            StepError::Assertion(format!(
                "missing HTTP rejection probe for '{}'",
                case.as_str()
            ))
        })?;
        match case {
            McpHttpRejectCase::MalformedPayload => {
                let valid_reject = rec.http_status == 400 || rec.jsonrpc_error_code == Some(-32700);
                if !valid_reject {
                    return Err(StepError::Assertion(format!(
                        "malformed-payload must return HTTP 400 or JSON-RPC -32700, got status={} code={:?}",
                        rec.http_status, rec.jsonrpc_error_code
                    )));
                }
            }
            McpHttpRejectCase::UnknownMethod => {
                if rec.jsonrpc_error_code != Some(-32601) {
                    return Err(StepError::Assertion(format!(
                        "unknown-method must return JSON-RPC -32601, got status={} code={:?}",
                        rec.http_status, rec.jsonrpc_error_code
                    )));
                }
            }
            McpHttpRejectCase::InvalidSessionToken => {
                if rec.http_status != 401 {
                    return Err(StepError::Assertion(format!(
                        "invalid-session-token must return HTTP 401 Unauthorized, got {}",
                        rec.http_status
                    )));
                }
            }
            McpHttpRejectCase::DisallowedBrowserOrigin => {
                if rec.http_status != 403 {
                    return Err(StepError::Assertion(format!(
                        "disallowed-browser-origin must return HTTP 403 Forbidden, got {}",
                        rec.http_status
                    )));
                }
            }
            McpHttpRejectCase::NonLocalHostHeader => {
                if rec.http_status != 403 {
                    return Err(StepError::Assertion(format!(
                        "non-local-host-header must return HTTP 403 Forbidden, got {}",
                        rec.http_status
                    )));
                }
            }
        }
        if rec.error_message.trim().is_empty() {
            return Err(StepError::Assertion(format!(
                "rejection probe '{}' returned empty error diagnostic",
                case.as_str()
            )));
        }
    }
    if !cap.project_manifest_unchanged {
        return Err(StepError::Assertion(
            "project manifest changed despite HTTP/protocol rejections".to_string(),
        ));
    }
    Ok(())
}

/// Verifies Scenario 5 structured MCP executor/resource/prompt negative errors across all 5 cases.
pub fn verify_mcp_executor_errors_capture(cap: &McpExecutorErrorsCapture) -> Result<(), StepError> {
    for case in McpExecutorErrorCase::ALL {
        let rec = cap.records.get(&case).ok_or_else(|| {
            StepError::Assertion(format!(
                "missing MCP executor error capture for '{}'",
                case.as_str()
            ))
        })?;
        if rec.total_probes == 0 || rec.rejected_count != rec.total_probes {
            return Err(StepError::Assertion(format!(
                "MCP executor error case '{}' did not reject all probes ({}/{})",
                case.as_str(),
                rec.rejected_count,
                rec.total_probes
            )));
        }
        if rec.error_messages.iter().any(|m| m.trim().is_empty()) {
            return Err(StepError::Assertion(format!(
                "MCP executor error case '{}' returned an empty error message: {:?}",
                case.as_str(),
                rec.error_messages
            )));
        }
        if !rec.state_unchanged {
            return Err(StepError::Assertion(format!(
                "MCP executor error case '{}' altered project state",
                case.as_str()
            )));
        }
    }
    Ok(())
}

// ── Then Steps (strictly read-only) ──────────────────────────────────────────────────────────────

fn then_tracks_active_sessions_with_identities(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_http_sessions
        .multi_session
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mcp_http_sessions.multi_session".to_string()))?;
    verify_mcp_http_multi_session_identities(cap)
}

fn then_disconnected_session_removed_others_stay_active(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .mcp_http_sessions
        .multi_session
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mcp_http_sessions.multi_session".to_string()))?;
    verify_mcp_http_disconnect_teardown(cap)
}

fn then_idle_session_expired_and_revived_cleanly(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_http_sessions
        .idle_expiry
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mcp_http_sessions.idle_expiry".to_string()))?;
    verify_mcp_http_idle_expiry_capture(cap)
}

fn then_chunked_ping_and_init_succeed(world: &mut BddWorld) -> Result<(), StepError> {
    verify_mcp_http_chunked_ping_capture(&world.mcp_http_sessions.chunked_ping)
}

fn then_http_rejections_enforced_without_mutation(world: &mut BddWorld) -> Result<(), StepError> {
    verify_mcp_http_rejections_capture(&world.mcp_http_sessions.rejections)
}

fn then_executor_errors_structured_without_altering_state(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    verify_mcp_executor_errors_capture(&world.mcp_http_sessions.executor_errors)
}
