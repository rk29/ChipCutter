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
#[derive(Debug, Clone, Default)]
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
        "multiple automation clients have connected with distinct client identities",
        when_multiple_clients_connect_with_distinct_identities,
    );
    reg.given(
        "an automation client has established an active session",
        given_automation_client_established_session,
    );
    reg.given(
        "the idle automation session has expired after the inactivity timeout",
        when_idle_session_exceeds_inactivity_timeout,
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
        "the idle automation session exceeds the inactivity timeout",
        when_idle_session_exceeds_inactivity_timeout,
    );
    reg.when(
        "the expired automation client sends a follow-up request",
        when_expired_client_sends_followup,
    );
    reg.when(
        "an automation client sends a chunked automation message",
        when_client_sends_chunked_message,
    );
    reg.when(
        "the automation client sends lifecycle probe requests",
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
        "the disconnected session is removed",
        then_disconnected_session_removed,
    );
    reg.then(
        "remaining client sessions stay active",
        then_remaining_client_sessions_stay_active,
    );
    reg.then(
        "the active session count is 0",
        then_idle_session_count_drops_to_zero,
    );
    reg.then(
        "the follow-up request re-registers the original client identity as 1 active session",
        then_followup_reregisters_original_client_identity,
    );
    reg.then(
        "the chunked automation request returns HTTP 200 with the active project name",
        then_chunked_request_returns_http_200,
    );
    reg.then(
        "the automation health endpoint returns HTTP 200",
        then_health_endpoint_returns_http_200,
    );
    reg.then(
        "the automation JSON-RPC ping returns HTTP 200",
        then_ping_returns_http_200,
    );
    reg.then(
        "session initialization returns HTTP 202",
        then_session_init_returns_http_202,
    );
    reg.then_param(
        "the local automation server refuses {case:McpHttpRejectCase} with its expected status and leaves the project unchanged",
        then_single_http_rejection_enforced_without_mutation,
    );
    reg.then_param(
        "the local automation server returns a structured error for {case:McpExecutorErrorCase} without altering state",
        then_single_executor_error_structured_without_altering_state,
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
    world.install_project(project);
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

fn when_idle_session_exceeds_inactivity_timeout(world: &mut BddWorld) -> Result<(), StepError> {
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
        .mcp_http_expire_idle_session(&sid, &name, ver.as_deref(), 260)?;
    world.mark_driver_exercised();
    world.mcp_http_sessions.idle_expiry = Some(cap);
    Ok(())
}

fn when_expired_client_sends_followup(world: &mut BddWorld) -> Result<(), StepError> {
    let sid = world
        .mcp_http_sessions
        .established_session_id
        .clone()
        .ok_or_else(|| StepError::MissingState("established_session_id".to_string()))?;
    let mut cap = world
        .mcp_http_sessions
        .idle_expiry
        .clone()
        .ok_or_else(|| StepError::MissingState("mcp_http_sessions.idle_expiry".to_string()))?;
    world
        .driver
        .mcp_http_followup_expired_session(&sid, &mut cap)?;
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

// ── Pure Verifiers (public for negative tests) ────────────────────────────────────────────

/// Verifies active session identity tracking.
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

/// Verifies explicit `DELETE /mcp` teardown leaves sibling sessions active.
pub fn verify_mcp_http_disconnected_session_removed(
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
    Ok(())
}

pub fn verify_mcp_http_remaining_sessions_active(
    cap: &McpHttpMultiSessionCapture,
) -> Result<(), StepError> {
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

#[cfg(test)]
pub fn verify_mcp_http_disconnect_teardown(
    cap: &McpHttpMultiSessionCapture,
) -> Result<(), StepError> {
    verify_mcp_http_disconnected_session_removed(cap)?;
    verify_mcp_http_remaining_sessions_active(cap)
}

/// Verifies that an idle HTTP session drops active count to `0` after TTL expiry.
pub fn verify_mcp_http_idle_expiry_drops_to_zero(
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
    Ok(())
}

/// Verifies that a follow-up request revives the expired client identity as `1` active session.
pub fn verify_mcp_http_idle_followup_revives_identity(
    cap: &McpHttpIdleExpiryCapture,
) -> Result<(), StepError> {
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

/// Verifies idle TTL expiry sweep and identity revival on follow-up request.
#[cfg(test)]
pub fn verify_mcp_http_idle_expiry_capture(
    cap: &McpHttpIdleExpiryCapture,
) -> Result<(), StepError> {
    verify_mcp_http_idle_expiry_drops_to_zero(cap)?;
    verify_mcp_http_idle_followup_revives_identity(cap)
}

/// Verifies chunked HTTP `Transfer-Encoding: chunked` JSON-RPC handling.
pub fn verify_mcp_http_chunked_request(cap: &McpHttpChunkedPingCapture) -> Result<(), StepError> {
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
    Ok(())
}

/// Verifies `GET /health` returns HTTP 200 OK.
pub fn verify_mcp_http_health_ok(cap: &McpHttpChunkedPingCapture) -> Result<(), StepError> {
    if cap.health_http_status != 200 || !cap.health_status_ok {
        return Err(StepError::Assertion(format!(
            "GET /health failed: status={}, ok={}",
            cap.health_http_status, cap.health_status_ok
        )));
    }
    Ok(())
}

/// Verifies JSON-RPC `ping` returns HTTP 200 with a valid result payload.
pub fn verify_mcp_http_ping_ok(cap: &McpHttpChunkedPingCapture) -> Result<(), StepError> {
    if cap.ping_http_status != 200 || !cap.ping_has_result || cap.stateless_ping_count == 0 {
        return Err(StepError::Assertion(format!(
            "JSON-RPC ping failed: status={}, has_result={}, stateless_count={}",
            cap.ping_http_status, cap.ping_has_result, cap.stateless_ping_count
        )));
    }
    Ok(())
}

/// Verifies `initialize` mints a session ID and `notifications/initialized` returns HTTP 202.
pub fn verify_mcp_http_init_accepted(cap: &McpHttpChunkedPingCapture) -> Result<(), StepError> {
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

/// Verifies `/health`, JSON-RPC `ping`, and `initialize` / `notifications/initialized` statuses.
#[cfg(test)]
pub fn verify_mcp_http_health_ping_and_init(
    cap: &McpHttpChunkedPingCapture,
) -> Result<(), StepError> {
    verify_mcp_http_health_ok(cap)?;
    verify_mcp_http_ping_ok(cap)?;
    verify_mcp_http_init_accepted(cap)
}

/// Verifies chunked transfer framing, `/health`, `ping`, and `notifications/initialized`.
#[cfg(test)]
pub fn verify_mcp_http_chunked_ping_capture(
    cap: &McpHttpChunkedPingCapture,
) -> Result<(), StepError> {
    verify_mcp_http_chunked_request(cap)?;
    verify_mcp_http_health_ping_and_init(cap)
}

/// Verifies a single HTTP security or JSON-RPC protocol rejection probe.
pub fn verify_single_mcp_http_rejection(
    case: McpHttpRejectCase,
    rec: &crate::driver::McpHttpRejectRecord,
    project_manifest_unchanged: bool,
) -> Result<(), StepError> {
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
    if !project_manifest_unchanged {
        return Err(StepError::Assertion(
            "project manifest changed despite HTTP/protocol rejection".to_string(),
        ));
    }
    Ok(())
}

/// Verifies HTTP security & JSON-RPC protocol rejections across all 5 cases.
#[cfg(test)]
pub fn verify_mcp_http_rejections_capture(cap: &McpHttpRejectionsCapture) -> Result<(), StepError> {
    for case in McpHttpRejectCase::ALL {
        let rec = cap.probes.get(&case).ok_or_else(|| {
            StepError::Assertion(format!(
                "missing HTTP rejection probe for '{}'",
                case.as_str()
            ))
        })?;
        verify_single_mcp_http_rejection(case, rec, cap.project_manifest_unchanged)?;
    }
    Ok(())
}

/// Verifies a single structured MCP executor/resource/prompt negative error probe.
pub fn verify_single_mcp_executor_error(
    case: McpExecutorErrorCase,
    rec: &crate::driver::McpExecutorErrorRecord,
) -> Result<(), StepError> {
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
    Ok(())
}

/// Verifies structured MCP executor/resource/prompt negative errors across all 5 cases.
#[cfg(test)]
pub fn verify_mcp_executor_errors_capture(cap: &McpExecutorErrorsCapture) -> Result<(), StepError> {
    for case in McpExecutorErrorCase::ALL {
        let rec = cap.records.get(&case).ok_or_else(|| {
            StepError::Assertion(format!(
                "missing MCP executor error capture for '{}'",
                case.as_str()
            ))
        })?;
        verify_single_mcp_executor_error(case, rec)?;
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

fn then_disconnected_session_removed(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_http_sessions
        .multi_session
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mcp_http_sessions.multi_session".to_string()))?;
    verify_mcp_http_disconnected_session_removed(cap)
}

fn then_remaining_client_sessions_stay_active(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_http_sessions
        .multi_session
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mcp_http_sessions.multi_session".to_string()))?;
    verify_mcp_http_remaining_sessions_active(cap)
}

fn then_idle_session_count_drops_to_zero(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_http_sessions
        .idle_expiry
        .clone()
        .ok_or_else(|| StepError::MissingState("mcp_http_sessions.idle_expiry".to_string()))?;
    world.record_observation(
        "active_sessions_after_expiry",
        cap.active_count_after_expiry.to_string(),
    );
    verify_mcp_http_idle_expiry_drops_to_zero(&cap)
}

fn then_followup_reregisters_original_client_identity(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .mcp_http_sessions
        .idle_expiry
        .clone()
        .ok_or_else(|| StepError::MissingState("mcp_http_sessions.idle_expiry".to_string()))?;
    world.record_observation(
        "revived_client",
        format!(
            "{} (active={})",
            cap.revived_client_name, cap.active_count_after_followup
        ),
    );
    verify_mcp_http_idle_followup_revives_identity(&cap)
}

fn then_chunked_request_returns_http_200(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world.mcp_http_sessions.chunked_ping.clone();
    world.record_observation("chunked_http_status", cap.chunked_http_status.to_string());
    verify_mcp_http_chunked_request(&cap)
}

fn then_health_endpoint_returns_http_200(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world.mcp_http_sessions.chunked_ping.clone();
    world.record_observation("health_http_status", cap.health_http_status.to_string());
    verify_mcp_http_health_ok(&cap)
}

fn then_ping_returns_http_200(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world.mcp_http_sessions.chunked_ping.clone();
    world.record_observation("ping_http_status", cap.ping_http_status.to_string());
    verify_mcp_http_ping_ok(&cap)
}

fn then_session_init_returns_http_202(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world.mcp_http_sessions.chunked_ping.clone();
    world.record_observation(
        "init_notif_http_status",
        cap.initialized_notif_http_status.to_string(),
    );
    verify_mcp_http_init_accepted(&cap)
}

fn then_single_http_rejection_enforced_without_mutation(
    world: &mut BddWorld,
    case: McpHttpRejectCase,
) -> Result<(), StepError> {
    let rec = world
        .mcp_http_sessions
        .rejections
        .probes
        .get(&case)
        .cloned()
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "missing HTTP rejection probe for '{}'",
                case.as_str()
            ))
        })?;
    let unchanged = world
        .mcp_http_sessions
        .rejections
        .project_manifest_unchanged;
    world.record_observation(
        format!("http_reject.{}", case.as_str()),
        format!(
            "status={} jsonrpc_code={:?}",
            rec.http_status, rec.jsonrpc_error_code
        ),
    );
    verify_single_mcp_http_rejection(case, &rec, unchanged)
}

fn then_single_executor_error_structured_without_altering_state(
    world: &mut BddWorld,
    case: McpExecutorErrorCase,
) -> Result<(), StepError> {
    let rec = world
        .mcp_http_sessions
        .executor_errors
        .records
        .get(&case)
        .cloned()
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "missing MCP executor error capture for '{}'",
                case.as_str()
            ))
        })?;
    world.record_observation(
        format!("executor_error.{}", case.as_str()),
        format!("rejected={}/{}", rec.rejected_count, rec.total_probes),
    );
    verify_single_mcp_executor_error(case, &rec)
}
