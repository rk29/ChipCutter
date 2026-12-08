//! Bottom status bar connected-automation-agent indicator BDD steps
//! (`behavior/gui/mcp_agent_status_indicator.feature` and
//! `behavior/gui/mcp_multi_agent_connections.feature`).

use std::{
    io::{Read as _, Write as _},
    net::{SocketAddr, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use chip_gui::app::{
    ChipCutterApp,
    status_bar::{STATUS_BAR_HEIGHT, StatusBarMcpPillState, StatusBarSnapshot},
};
use chip_mcp::{MCP_PROTOCOL_VERSION, generate_bearer_token};
use serde_json::{Value, json};

use crate::{
    builders::gui_harness::{collect_texts, find_text_rect_containing, pump_ui_frame},
    registry::{StepError, StepRegistry},
    steps::params::AutomationServerMode,
    template::StepArgs,
    world::BddWorld,
};

/// Single concurrently connected external MCP agent tracked by [`McpAgentStatusCapture`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedAgentSession {
    pub session_id: String,
    pub sanitized_name: String,
    pub sanitized_version: String,
}

/// Scenario state for `behavior/gui/mcp_agent_status_indicator.feature` and
/// `behavior/gui/mcp_multi_agent_connections.feature`.
#[derive(Debug, Default)]
pub struct McpAgentStatusCapture {
    pub frame_time: f64,
    pub status_bar_heights: Vec<f32>,
    pub bound_port: Option<u16>,
    pub auth_token: Option<String>,
    pub active_session_id: Option<String>,
    pub active_sessions: Vec<TrackedAgentSession>,
    pub next_agent_variant_idx: usize,
    pub expected_sanitized_name: Option<String>,
    pub expected_sanitized_version: Option<String>,
    pub last_snapshot: Option<StatusBarSnapshot>,
    pub last_rendered_texts: Vec<String>,
    pub unauthenticated_rejected_401: bool,
    pub count_after_explicit_delete: Option<usize>,
    pub running_after_explicit_delete: bool,
    pub count_after_idle_expiry: Option<usize>,
    pub running_after_idle_expiry: bool,
}

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given_param(
        "the local automation server is configured for {mode:AutomationServerMode} mode",
        given_mcp_configured_for_mode,
    );
    reg.given(
        "the local automation server is running",
        given_local_automation_server_is_running,
    );
    reg.given_template(
        "the local automation server has {count:usize} active connection(s)",
        given_mcp_has_active_connections,
    );
    reg.given(
        "an external automation agent is connected",
        given_external_automation_agent_is_connected,
    );

    reg.when(
        "an external automation agent connects to the running automation server",
        when_external_agent_connects,
    );
    reg.when_template(
        "I connect {count:usize} external automation agent(s) to the running automation server",
        when_connect_external_agents,
    );
    reg.when_template(
        "I disconnect {count:usize} connected automation agent(s)",
        when_disconnect_connected_agents,
    );
    reg.when(
        "the connected automation agent disconnects or its idle session expires",
        when_connected_agent_disconnects_or_idle_expires,
    );

    reg.then(
        "the bottom status bar displays the local automation server in listening state with zero connected agents",
        then_status_bar_listening_with_zero_agents,
    );
    reg.then_template(
        "the bottom status bar displays {count:usize} active connection(s)",
        then_status_bar_displays_active_connections,
    );
    reg.then(
        "the bottom status bar displays a plural multi-agent indicator with sanitized details for all connected agents and stable layout",
        then_status_bar_displays_plural_multi_agent_details_and_stable_layout,
    );
    reg.then(
        "the bottom status bar displays an active connected-agent indicator with sanitized client details and stable layout",
        then_status_bar_displays_active_agent_sanitized_and_stable,
    );
    reg.then(
        "the bottom status bar reverts to the listening indicator with zero connected agents while the automation server remains running",
        then_status_bar_reverts_to_listening_while_running,
    );
    reg.then(
        "the bottom status bar shows an active authenticated connected-agent indicator without exposing the access token in its label or details",
        then_status_bar_authenticated_connected_agent_without_token_leak,
    );
}

fn step_status_bar_frame(
    ctx: &egui::Context,
    app: &mut ChipCutterApp,
    cap: &mut McpAgentStatusCapture,
) -> Vec<String> {
    cap.frame_time = cap.frame_time.max(ctx.input(|i| i.time)) + 0.05;
    let mut central_bottom = 0.0_f32;
    let shapes = pump_ui_frame(
        ctx,
        egui::vec2(1280.0, 800.0),
        cap.frame_time,
        Vec::new(),
        |ui| {
            app.draw_bottom_status_bar(ui);
            let resp = egui::CentralPanel::default().show(ui, |_ui| {});
            central_bottom = resp.response.rect.bottom();
        },
    );
    cap.status_bar_heights.push(800.0 - central_bottom);
    let mut texts = Vec::new();
    for cs in &shapes {
        collect_texts(&cs.shape, &mut texts);
    }
    texts
}

fn send_http_mcp(
    addr: SocketAddr,
    method: &str,
    host_header: &str,
    extra_headers: &[(&str, &str)],
    body: &str,
) -> Result<(u16, String, String), StepError> {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
        .map_err(|e| StepError::Execution(format!("connect to MCP HTTP server {addr}: {e}")))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let mut req = format!(
        "{method} /mcp HTTP/1.1\r\nHost: {host_header}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in extra_headers {
        req.push_str(k);
        req.push_str(": ");
        req.push_str(v);
        req.push_str("\r\n");
    }
    req.push_str("\r\n");
    req.push_str(body);

    stream
        .write_all(req.as_bytes())
        .map_err(|e| StepError::Execution(format!("write MCP HTTP request: {e}")))?;
    stream
        .flush()
        .map_err(|e| StepError::Execution(format!("flush MCP HTTP request: {e}")))?;

    let mut raw = String::new();
    stream
        .read_to_string(&mut raw)
        .map_err(|e| StepError::Execution(format!("read MCP HTTP response: {e}")))?;
    let (head, resp_body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    Ok((status, head.to_string(), resp_body.to_string()))
}

fn extract_session_id(head: &str) -> Option<String> {
    head.lines().find_map(|line| {
        let (k, v) = line.split_once(':')?;
        if k.trim().eq_ignore_ascii_case("mcp-session-id") {
            Some(v.trim().to_string())
        } else {
            None
        }
    })
}

fn initialize_agent(
    addr: SocketAddr,
    host_header: &str,
    auth_token: Option<&str>,
    client_name: &str,
    client_version: &str,
) -> Result<(u16, Option<String>), StepError> {
    let body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "clientInfo": {
                "name": client_name,
                "version": client_version
            }
        }
    })
    .to_string();
    let auth_val = auth_token.map(|t| format!("Bearer {t}"));
    let mut headers: Vec<(&str, &str)> = vec![("Content-Type", "application/json")];
    if let Some(a) = auth_val.as_deref() {
        headers.push(("Authorization", a));
    }
    let (status, head, _) = send_http_mcp(addr, "POST", host_header, &headers, &body)?;
    Ok((status, extract_session_id(&head)))
}

fn call_tool_with_ui_pump(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    addr: SocketAddr,
    host_header: &str,
    auth_token: Option<&str>,
    session_id: &str,
    tool_name: &str,
) -> Result<u16, StepError> {
    let done = Arc::new(AtomicBool::new(false));
    let done_w = Arc::clone(&done);
    let host_owned = host_header.to_string();
    let auth_owned = auth_token.map(|t| format!("Bearer {t}"));
    let sid_owned = session_id.to_string();
    let payload: Value = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": { "name": tool_name, "arguments": {} }
    });
    let body = payload.to_string();

    let handle = std::thread::spawn(move || {
        let mut headers: Vec<(&str, &str)> = vec![
            ("Content-Type", "application/json"),
            ("Mcp-Session-Id", sid_owned.as_str()),
        ];
        if let Some(a) = auth_owned.as_deref() {
            headers.push(("Authorization", a));
        }
        let res = send_http_mcp(addr, "POST", &host_owned, &headers, &body);
        done_w.store(true, Ordering::Release);
        res
    });

    let deadline = Instant::now() + Duration::from_secs(15);
    while !done.load(Ordering::Acquire) {
        if Instant::now() >= deadline {
            return Err(StepError::Execution(
                "timed out pumping headless UI thread for MCP tool call".to_string(),
            ));
        }
        app.step_mcp_headless(ctx);
        std::thread::sleep(Duration::from_millis(2));
    }
    app.step_mcp_headless(ctx);

    let (status, _, _) = handle
        .join()
        .map_err(|_| StepError::Execution("MCP client thread panicked".to_string()))??;
    Ok(status)
}

fn given_mcp_configured_for_mode(
    world: &mut BddWorld,
    mode: AutomationServerMode,
) -> Result<(), StepError> {
    let app =
        world.gui_state.app.as_mut().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;
    match mode {
        AutomationServerMode::Local => {
            app.configure_mcp_prefs_headless("127.0.0.1", 0, None);
            world.gui_state.mcp_agent_status.auth_token = None;
        }
        AutomationServerMode::AuthenticatedNetwork => {
            let token = generate_bearer_token();
            app.configure_mcp_prefs_headless("0.0.0.0", 0, Some(token.clone()));
            world.gui_state.mcp_agent_status.auth_token = Some(token);
        }
    }
    Ok(())
}

fn given_local_automation_server_is_running(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app =
        world.gui_state.app.as_mut().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;
    let auth_token = world.gui_state.mcp_agent_status.auth_token.clone();

    let mut cap = McpAgentStatusCapture {
        frame_time: 1.0,
        auth_token: auth_token.clone(),
        ..Default::default()
    };

    if let Some(token) = auth_token {
        let bound = app
            .start_embedded_mcp_server_with_idle_ttl(
                &ctx,
                "0.0.0.0",
                0,
                Some(token),
                Duration::from_secs(60),
            )
            .map_err(StepError::Execution)?;
        cap.bound_port = Some(bound.port());
    } else {
        app.configure_mcp_prefs_headless("127.0.0.1", 0, None);
        let _ = step_status_bar_frame(&ctx, app, &mut cap);
        if !app.toggle_mcp_server_from_status_bar(&ctx) {
            return Err(StepError::Assertion(
                "expected local embedded MCP server to start cleanly".to_string(),
            ));
        }
        let bound = app.mcp_bound_addr().ok_or_else(|| {
            StepError::Assertion("running MCP server missing bound addr".to_string())
        })?;
        cap.bound_port = Some(bound.port());
    }

    for _ in 0..3 {
        let _ = step_status_bar_frame(&ctx, app, &mut cap);
    }

    let snap = app.status_bar_snapshot();
    if snap.connected_agent_count != 0 {
        return Err(StepError::Assertion(format!(
            "newly started server must report 0 connected agents, got {}",
            snap.connected_agent_count
        )));
    }

    world.gui_state.mcp_agent_status = cap;
    Ok(())
}

fn given_external_automation_agent_is_connected(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app =
        world.gui_state.app.as_mut().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;
    if app.is_mcp_server_running() {
        let _ = app.toggle_mcp_server_from_status_bar(&ctx);
    }
    let bound = app
        .start_embedded_mcp_server_with_idle_ttl(
            &ctx,
            "127.0.0.1",
            0,
            None,
            Duration::from_millis(120),
        )
        .map_err(StepError::Execution)?;

    let host = format!("127.0.0.1:{}", bound.port());
    let (st, sid) = initialize_agent(bound, &host, None, "ShopFloorBot", "1.4")?;
    if st != 200 {
        return Err(StepError::Assertion(format!(
            "expected initialize HTTP 200, got {st}"
        )));
    }
    let sid = sid.ok_or_else(|| {
        StepError::Assertion("initialize response missing Mcp-Session-Id header".to_string())
    })?;

    let mut cap = McpAgentStatusCapture {
        frame_time: 1.0,
        bound_port: Some(bound.port()),
        active_session_id: Some(sid),
        ..Default::default()
    };
    for _ in 0..3 {
        let _ = step_status_bar_frame(&ctx, app, &mut cap);
    }
    if app.status_bar_snapshot().connected_agent_count != 1 {
        return Err(StepError::Assertion(
            "expected 1 active connected agent after initialize".to_string(),
        ));
    }

    world.gui_state.mcp_agent_status = cap;
    Ok(())
}

fn when_external_agent_connects(world: &mut BddWorld) -> Result<(), StepError> {
    if world.gui_state.mcp_agent_status.auth_token.is_some() {
        return when_external_agent_connects_with_access_token(world);
    }
    when_external_agent_connects_local(world)
}

fn when_external_agent_connects_local(world: &mut BddWorld) -> Result<(), StepError> {
    let variants = [
        (
            "  Antigravity\r\n\t\u{202E}✓☑Agent  ",
            "2.5.0\t▾",
            "Antigravity Agent",
            "2.5.0",
        ),
        (
            "Claude\x07\nCode\u{200F}↳",
            "1.9\r\n✓",
            "Claude Code",
            "1.9",
        ),
    ];
    let picked = variants[world
        .rng
        .usize_range("mcp_hostile_client_idx", 0, variants.len() - 1)];

    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app =
        world.gui_state.app.as_mut().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;
    let addr = app
        .mcp_bound_addr()
        .ok_or_else(|| StepError::Execution("MCP server is not running".to_string()))?;
    let host = format!("127.0.0.1:{}", addr.port());

    let (st, sid) = initialize_agent(addr, &host, None, picked.0, picked.1)?;
    if st != 200 {
        return Err(StepError::Assertion(format!(
            "expected initialize HTTP 200, got {st}"
        )));
    }
    let sid = sid.ok_or_else(|| {
        StepError::Assertion("initialize response missing Mcp-Session-Id header".to_string())
    })?;

    let call_status =
        call_tool_with_ui_pump(app, &ctx, addr, &host, None, &sid, "gui_get_session_state")?;
    if call_status != 200 {
        return Err(StepError::Assertion(format!(
            "expected tools/call HTTP 200, got {call_status}"
        )));
    }

    let cap = &mut world.gui_state.mcp_agent_status;
    cap.active_session_id = Some(sid);
    cap.expected_sanitized_name = Some(picked.2.to_string());
    cap.expected_sanitized_version = Some(picked.3.to_string());

    let mut rendered = Vec::new();
    for _ in 0..4 {
        rendered = step_status_bar_frame(&ctx, app, cap);
    }
    cap.last_snapshot = Some(app.status_bar_snapshot());
    cap.last_rendered_texts = rendered;
    Ok(())
}

fn when_connected_agent_disconnects_or_idle_expires(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app =
        world.gui_state.app.as_mut().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;
    let addr = app
        .mcp_bound_addr()
        .ok_or_else(|| StepError::Execution("MCP server is not running".to_string()))?;
    let host = format!("127.0.0.1:{}", addr.port());
    let sid = world
        .gui_state
        .mcp_agent_status
        .active_session_id
        .clone()
        .ok_or_else(|| StepError::MissingState("active_session_id".to_string()))?;

    // 1. Explicit DELETE /mcp teardown.
    let (st_del, _, _) = send_http_mcp(
        addr,
        "DELETE",
        &host,
        &[("Mcp-Session-Id", sid.as_str())],
        "",
    )?;
    if st_del != 204 {
        return Err(StepError::Assertion(format!(
            "expected DELETE /mcp HTTP 204, got {st_del}"
        )));
    }
    let snap_del = app.status_bar_snapshot();
    world.gui_state.mcp_agent_status.count_after_explicit_delete =
        Some(snap_del.connected_agent_count);
    world
        .gui_state
        .mcp_agent_status
        .running_after_explicit_delete = app.is_mcp_server_running();

    // 2. Reconnect a second session and let its short idle TTL (120 ms) expire automatically.
    let (st_reinit, _) = initialize_agent(addr, &host, None, "IdleExpiryBot", "0.9")?;
    if st_reinit != 200 {
        return Err(StepError::Assertion(format!(
            "expected reconnect initialize HTTP 200, got {st_reinit}"
        )));
    }
    if app.status_bar_snapshot().connected_agent_count != 1 {
        return Err(StepError::Assertion(
            "expected 1 active connected agent before idle expiry wait".to_string(),
        ));
    }
    std::thread::sleep(Duration::from_millis(200));

    let rendered = step_status_bar_frame(&ctx, app, &mut world.gui_state.mcp_agent_status);
    let snap_exp = app.status_bar_snapshot();
    world.gui_state.mcp_agent_status.count_after_idle_expiry = Some(snap_exp.connected_agent_count);
    world.gui_state.mcp_agent_status.running_after_idle_expiry = app.is_mcp_server_running();
    world.gui_state.mcp_agent_status.last_snapshot = Some(snap_exp);
    world.gui_state.mcp_agent_status.last_rendered_texts = rendered;
    Ok(())
}

fn when_external_agent_connects_with_access_token(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app =
        world.gui_state.app.as_mut().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;
    let bound = app
        .mcp_bound_addr()
        .ok_or_else(|| StepError::Execution("MCP server is not running".to_string()))?;
    let token = world
        .gui_state
        .mcp_agent_status
        .auth_token
        .clone()
        .ok_or_else(|| StepError::MissingState("auth_token".to_string()))?;

    let connect_addr = SocketAddr::from(([127, 0, 0, 1], bound.port()));
    let host_hdr = format!("192.168.50.10:{}", bound.port());

    // Confirm unauthenticated connection is rejected (401) without creating a session.
    let (st_unauth, _) = initialize_agent(connect_addr, &host_hdr, None, "RogueAgent", "0.1")?;
    world
        .gui_state
        .mcp_agent_status
        .unauthenticated_rejected_401 = st_unauth == 401;

    // Connect with the configured bearer token.
    let (st_ok, sid) = initialize_agent(
        connect_addr,
        &host_hdr,
        Some(&token),
        "LanMachinistAgent",
        "3.0",
    )?;
    if st_ok != 200 {
        return Err(StepError::Assertion(format!(
            "expected authenticated initialize HTTP 200, got {st_ok}"
        )));
    }
    let sid = sid.ok_or_else(|| {
        StepError::Assertion("authenticated initialize missing Mcp-Session-Id header".to_string())
    })?;

    let cap = &mut world.gui_state.mcp_agent_status;
    cap.active_session_id = Some(sid);
    cap.expected_sanitized_name = Some("LanMachinistAgent".to_string());
    cap.expected_sanitized_version = Some("3.0".to_string());

    let mut rendered = Vec::new();
    for _ in 0..4 {
        rendered = step_status_bar_frame(&ctx, app, cap);
    }
    cap.last_snapshot = Some(app.status_bar_snapshot());
    cap.last_rendered_texts = rendered;
    Ok(())
}

fn then_status_bar_listening_with_zero_agents(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app =
        world.gui_state.app.as_mut().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;

    let click = world
        .gui_state
        .workspace_polish
        .status_bar_clicks
        .last()
        .ok_or_else(|| StepError::Assertion("missing status bar click observation".to_string()))?;
    let port = click
        .bound_port_after
        .ok_or_else(|| StepError::Assertion("started server missing bound port".to_string()))?;

    let snap = app.status_bar_snapshot();
    let expected_label = format!("MCP: 127.0.0.1:{port}");
    if !app.is_mcp_server_running()
        || snap.connected_agent_count != 0
        || !matches!(snap.mcp_state, StatusBarMcpPillState::RunningLoopback { port: p, .. } if p == port)
        || !snap.mcp_state.is_listening()
        || snap.mcp_pill_label != expected_label
        || !snap.mcp_tooltip.contains("Connected agents: 0")
    {
        return Err(StepError::Assertion(format!(
            "expected listening status bar indicator with 0 connected agents ('{expected_label}'), got: {snap:?}"
        )));
    }

    let shapes = pump_ui_frame(&ctx, egui::vec2(1280.0, 800.0), 2.0, Vec::new(), |ui| {
        app.draw_bottom_status_bar(ui);
        egui::CentralPanel::default().show(ui, |_ui| {});
    });
    if find_text_rect_containing(&shapes, &expected_label).is_none() {
        return Err(StepError::Assertion(format!(
            "rendered status bar did not display '{expected_label}'"
        )));
    }
    Ok(())
}

fn then_status_bar_displays_active_agent_sanitized_and_stable(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = &world.gui_state.mcp_agent_status;
    let port = cap
        .bound_port
        .ok_or_else(|| StepError::MissingState("bound_port".to_string()))?;
    let expected_name = cap
        .expected_sanitized_name
        .as_deref()
        .ok_or_else(|| StepError::MissingState("expected_sanitized_name".to_string()))?;
    let expected_ver = cap
        .expected_sanitized_version
        .as_deref()
        .ok_or_else(|| StepError::MissingState("expected_sanitized_version".to_string()))?;
    let snap = cap
        .last_snapshot
        .as_ref()
        .ok_or_else(|| StepError::MissingState("last_snapshot".to_string()))?;

    if snap.connected_agent_count != 1
        || !snap.mcp_state.is_connected()
        || !matches!(
            snap.mcp_state,
            StatusBarMcpPillState::ConnectedAgents {
                active_agent_count: 1,
                is_network_auth: false,
                ..
            }
        )
    {
        return Err(StepError::Assertion(format!(
            "expected active connected-agent state, got {snap:?}"
        )));
    }

    let expected_label = format!("MCP: {expected_name} ({port})");
    if snap.mcp_pill_label != expected_label || !snap.mcp_pill_label.is_ascii() {
        return Err(StepError::Assertion(format!(
            "expected sanitized ASCII pill label '{expected_label}', got '{}'",
            snap.mcp_pill_label
        )));
    }
    if !cap.last_rendered_texts.iter().any(|t| t == &expected_label) {
        return Err(StepError::Assertion(format!(
            "rendered status bar texts did not contain '{expected_label}': {:?}",
            cap.last_rendered_texts
        )));
    }
    let expected_detail = format!("{expected_name} {expected_ver}");
    if !snap.mcp_tooltip.contains(&expected_detail)
        || !snap
            .mcp_tooltip
            .bytes()
            .all(|b| b == b'\n' || (0x20..=0x7E).contains(&b))
    {
        return Err(StepError::Assertion(format!(
            "hover tooltip must contain sanitized '{expected_detail}' using printable ASCII only: {:?}",
            snap.mcp_tooltip
        )));
    }

    if cap.status_bar_heights.len() < 4 {
        return Err(StepError::Assertion(
            "expected >= 4 status bar frames recorded for stability check".to_string(),
        ));
    }
    let base = cap.status_bar_heights[1];
    if (base - STATUS_BAR_HEIGHT).abs() > 2.0 {
        return Err(StepError::Assertion(format!(
            "baseline status bar height {base:.2} px diverged from {STATUS_BAR_HEIGHT:.2} px"
        )));
    }
    for (idx, &h) in cap.status_bar_heights.iter().enumerate().skip(1) {
        let dh = (h - base).abs();
        if dh > 1.0 {
            return Err(StepError::Assertion(format!(
                "status bar height drifted by {dh:.2} px on frame {idx} ({h:.2} vs {base:.2})"
            )));
        }
    }
    Ok(())
}

fn then_status_bar_reverts_to_listening_while_running(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let app =
        world.gui_state.app.as_ref().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;
    let cap = &world.gui_state.mcp_agent_status;
    let port = cap
        .bound_port
        .ok_or_else(|| StepError::MissingState("bound_port".to_string()))?;
    let snap = cap
        .last_snapshot
        .as_ref()
        .ok_or_else(|| StepError::MissingState("last_snapshot".to_string()))?;

    if cap.count_after_explicit_delete != Some(0) || !cap.running_after_explicit_delete {
        return Err(StepError::Assertion(format!(
            "DELETE /mcp must revert active count to 0 while keeping server running (count={:?}, running={})",
            cap.count_after_explicit_delete, cap.running_after_explicit_delete
        )));
    }
    if cap.count_after_idle_expiry != Some(0) || !cap.running_after_idle_expiry {
        return Err(StepError::Assertion(format!(
            "idle TTL expiry must revert active count to 0 while keeping server running (count={:?}, running={})",
            cap.count_after_idle_expiry, cap.running_after_idle_expiry
        )));
    }

    let expected_label = format!("MCP: 127.0.0.1:{port}");
    if !app.is_mcp_server_running()
        || snap.connected_agent_count != 0
        || !snap.mcp_state.is_listening()
        || snap.mcp_pill_label != expected_label
        || !cap.last_rendered_texts.iter().any(|t| t == &expected_label)
    {
        return Err(StepError::Assertion(format!(
            "expected listening status bar indicator '{expected_label}' after disconnect/expiry, got {snap:?}"
        )));
    }
    Ok(())
}

fn then_status_bar_authenticated_connected_agent_without_token_leak(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let app =
        world.gui_state.app.as_ref().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;
    let cap = &world.gui_state.mcp_agent_status;
    let token = cap
        .auth_token
        .as_deref()
        .ok_or_else(|| StepError::MissingState("auth_token".to_string()))?;
    let port = cap
        .bound_port
        .ok_or_else(|| StepError::MissingState("bound_port".to_string()))?;
    let snap = cap
        .last_snapshot
        .as_ref()
        .ok_or_else(|| StepError::MissingState("last_snapshot".to_string()))?;

    if !cap.unauthenticated_rejected_401 {
        return Err(StepError::Assertion(
            "network-bound server must reject unauthenticated initialize with HTTP 401".to_string(),
        ));
    }
    if snap.connected_agent_count != 1
        || !snap.mcp_state.is_connected()
        || !matches!(
            snap.mcp_state,
            StatusBarMcpPillState::ConnectedAgents {
                active_agent_count: 1,
                is_network_auth: true,
                ..
            }
        )
    {
        return Err(StepError::Assertion(format!(
            "expected authenticated network ConnectedAgents state, got {snap:?}"
        )));
    }

    let expected_label = format!("MCP: LanMachinistAgent ({port}) [Auth]");
    if snap.mcp_pill_label != expected_label || !snap.mcp_tooltip.contains("Bearer auth active") {
        return Err(StepError::Assertion(format!(
            "expected authenticated label '{expected_label}' and bearer-active hover details, got label='{}' tooltip={:?}",
            snap.mcp_pill_label, snap.mcp_tooltip
        )));
    }

    // Strict zero-leakage check against full token and prefix/suffix slices.
    let prefix = &token[..12];
    let suffix = &token[token.len() - 12..];
    let sessions_dbg = format!("{:?}", app.mcp_telemetry_snapshot().sessions);
    for (surface, text) in [
        ("mcp_pill_label", snap.mcp_pill_label.as_str()),
        ("mcp_tooltip", snap.mcp_tooltip.as_str()),
        ("sessions_snapshot", sessions_dbg.as_str()),
    ] {
        if text.contains(token) || text.contains(prefix) || text.contains(suffix) {
            return Err(StepError::Assertion(format!(
                "bearer access token leaked into {surface}!"
            )));
        }
    }
    for rendered in &cap.last_rendered_texts {
        if rendered.contains(token) || rendered.contains(prefix) || rendered.contains(suffix) {
            return Err(StepError::Assertion(
                "bearer access token leaked into rendered status bar text!".to_string(),
            ));
        }
    }
    Ok(())
}

// ── Multi-agent concurrent session helpers & parameterized steps ─────────────────────────────────

const MULTI_AGENT_PAYLOADS: [(&str, &str, &str, &str); 4] = [
    (
        "  Antigravity\r\n\t\u{202E}✓Bot  ",
        "2.5.0\t▾",
        "Antigravity Bot",
        "2.5.0",
    ),
    (
        "Claude\x07\nCode\u{200F}↳",
        "1.9\r\n✓",
        "Claude Code",
        "1.9",
    ),
    (
        "  ShopFloor\x1bPilot\t✓  ",
        "3.1\r\n",
        "ShopFloor Pilot",
        "3.1",
    ),
    ("Cnc\x00Helper\u{202E}☑", "4.0\t\x07", "Cnc Helper", "4.0"),
];

fn connect_additional_agents(world: &mut BddWorld, count: usize) -> Result<(), StepError> {
    let start_offset = if world.gui_state.mcp_agent_status.active_sessions.is_empty()
        && world.gui_state.mcp_agent_status.next_agent_variant_idx == 0
    {
        world.rng.usize_range(
            "mcp_multi_agent_seed_offset",
            0,
            MULTI_AGENT_PAYLOADS.len() - 1,
        )
    } else {
        0
    };

    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app =
        world.gui_state.app.as_mut().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;
    let bound = app
        .mcp_bound_addr()
        .ok_or_else(|| StepError::Execution("MCP server is not running".to_string()))?;
    let connect_addr = SocketAddr::from(([127, 0, 0, 1], bound.port()));
    let auth_token = world.gui_state.mcp_agent_status.auth_token.clone();
    let host_hdr = if auth_token.is_some() {
        format!("192.168.50.10:{}", bound.port())
    } else {
        format!("127.0.0.1:{}", bound.port())
    };

    let cap = &mut world.gui_state.mcp_agent_status;
    cap.bound_port = Some(bound.port());
    if cap.next_agent_variant_idx == 0 {
        cap.next_agent_variant_idx = start_offset;
    }

    for _ in 0..count {
        let variant_idx = cap.next_agent_variant_idx % MULTI_AGENT_PAYLOADS.len();
        cap.next_agent_variant_idx += 1;
        let (raw_name, raw_ver, expected_name, expected_ver) = MULTI_AGENT_PAYLOADS[variant_idx];

        let (st, sid) = initialize_agent(
            connect_addr,
            &host_hdr,
            auth_token.as_deref(),
            raw_name,
            raw_ver,
        )?;
        if st != 200 {
            return Err(StepError::Assertion(format!(
                "expected initialize HTTP 200 for '{expected_name}', got {st}"
            )));
        }
        let sid = sid.ok_or_else(|| {
            StepError::Assertion("initialize response missing Mcp-Session-Id header".to_string())
        })?;

        let call_status = call_tool_with_ui_pump(
            app,
            &ctx,
            connect_addr,
            &host_hdr,
            auth_token.as_deref(),
            &sid,
            "gui_get_session_state",
        )?;
        if call_status != 200 {
            return Err(StepError::Assertion(format!(
                "expected tools/call HTTP 200 for '{expected_name}', got {call_status}"
            )));
        }

        cap.active_session_id = Some(sid.clone());
        cap.active_sessions.push(TrackedAgentSession {
            session_id: sid,
            sanitized_name: expected_name.to_string(),
            sanitized_version: expected_ver.to_string(),
        });
    }

    let mut rendered = Vec::new();
    for _ in 0..4 {
        rendered = step_status_bar_frame(&ctx, app, cap);
    }
    cap.last_snapshot = Some(app.status_bar_snapshot());
    cap.last_rendered_texts = rendered;
    Ok(())
}

fn given_mcp_has_active_connections(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let target_count = args.usize("count")?;
    let current = world.gui_state.mcp_agent_status.active_sessions.len();
    if target_count > current {
        connect_additional_agents(world, target_count - current)?;
    }

    let app =
        world.gui_state.app.as_ref().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;
    let snap = app.status_bar_snapshot();
    if snap.connected_agent_count != target_count {
        return Err(StepError::Assertion(format!(
            "expected server setup to have {target_count} active connection(s), got {}",
            snap.connected_agent_count
        )));
    }
    world.gui_state.mcp_agent_status.last_snapshot = Some(snap);
    Ok(())
}

fn when_connect_external_agents(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let count = args.usize("count")?;
    connect_additional_agents(world, count)
}

fn when_disconnect_connected_agents(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let count = args.usize("count")?;
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app =
        world.gui_state.app.as_mut().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;
    let bound = app
        .mcp_bound_addr()
        .ok_or_else(|| StepError::Execution("MCP server is not running".to_string()))?;
    let connect_addr = SocketAddr::from(([127, 0, 0, 1], bound.port()));
    let auth_token = world.gui_state.mcp_agent_status.auth_token.clone();
    let host_hdr = if auth_token.is_some() {
        format!("192.168.50.10:{}", bound.port())
    } else {
        format!("127.0.0.1:{}", bound.port())
    };
    let auth_val = auth_token.as_deref().map(|t| format!("Bearer {t}"));

    let cap = &mut world.gui_state.mcp_agent_status;
    if cap.active_sessions.len() < count {
        return Err(StepError::MissingState(format!(
            "cannot disconnect {count} agent(s): only {} tracked active session(s)",
            cap.active_sessions.len()
        )));
    }

    for _ in 0..count {
        let Some(sess) = cap.active_sessions.pop() else {
            return Err(StepError::MissingState("active_sessions".to_string()));
        };
        let mut headers: Vec<(&str, &str)> = vec![("Mcp-Session-Id", sess.session_id.as_str())];
        if let Some(a) = auth_val.as_deref() {
            headers.push(("Authorization", a));
        }
        let (st_del, _, _) = send_http_mcp(connect_addr, "DELETE", &host_hdr, &headers, "")?;
        if st_del != 204 {
            return Err(StepError::Assertion(format!(
                "expected DELETE /mcp HTTP 204 disconnecting '{}', got {st_del}",
                sess.sanitized_name
            )));
        }
    }
    cap.active_session_id = cap.active_sessions.last().map(|s| s.session_id.clone());

    let mut rendered = Vec::new();
    for _ in 0..4 {
        rendered = step_status_bar_frame(&ctx, app, cap);
    }
    cap.last_snapshot = Some(app.status_bar_snapshot());
    cap.last_rendered_texts = rendered;
    Ok(())
}

/// Verifies that `snap` and `rendered_texts` reflect exactly `expected_count` active MCP
/// connections on `bound_port`, with listening/singular/plural status bar formatting matching
/// `specs/13-mcp-automation.md` §8. Exposed for Rule 4 negative unit testing.
pub fn verify_status_bar_active_connections(
    snap: &StatusBarSnapshot,
    rendered_texts: &[String],
    expected_count: usize,
    bound_port: u16,
    expected_single_agent_name: Option<&str>,
) -> Result<(), StepError> {
    if snap.connected_agent_count != expected_count {
        return Err(StepError::Assertion(format!(
            "expected bottom status bar to display {expected_count} active connection(s), got {} (state={:?}, label='{}')",
            snap.connected_agent_count, snap.mcp_state, snap.mcp_pill_label
        )));
    }

    match expected_count {
        0 => {
            if !snap.mcp_state.is_listening() || snap.mcp_state.is_connected() {
                return Err(StepError::Assertion(format!(
                    "expected listening MCP pill state for 0 active connections, got {:?}",
                    snap.mcp_state
                )));
            }
            let expected_label = match &snap.mcp_state {
                StatusBarMcpPillState::RunningLoopback { port, .. } if *port == bound_port => {
                    format!("MCP: 127.0.0.1:{bound_port}")
                }
                StatusBarMcpPillState::RunningNetwork { host, port, .. } if *port == bound_port => {
                    format!("MCP: {host}:{bound_port} [Auth]")
                }
                other => {
                    return Err(StepError::Assertion(format!(
                        "expected running listening state on port {bound_port}, got {other:?}"
                    )));
                }
            };
            if snap.mcp_pill_label != expected_label
                || !snap.mcp_tooltip.contains("Connected agents: 0")
            {
                return Err(StepError::Assertion(format!(
                    "expected 0-connection pill '{expected_label}' with 'Connected agents: 0' tooltip, got label='{}' tooltip={:?}",
                    snap.mcp_pill_label, snap.mcp_tooltip
                )));
            }
            if !rendered_texts.iter().any(|t| t == &expected_label) {
                return Err(StepError::Assertion(format!(
                    "rendered status bar texts did not display '{expected_label}': {rendered_texts:?}"
                )));
            }
        }
        1 => {
            let (is_network_auth, primary_label) = match &snap.mcp_state {
                StatusBarMcpPillState::ConnectedAgents {
                    port,
                    active_agent_count: 1,
                    primary_agent_label,
                    is_network_auth,
                    ..
                } if *port == bound_port => (*is_network_auth, primary_agent_label.as_str()),
                other => {
                    return Err(StepError::Assertion(format!(
                        "expected ConnectedAgents(active_agent_count=1, port={bound_port}), got {other:?}"
                    )));
                }
            };
            if let Some(expected_name) = expected_single_agent_name
                && primary_label != expected_name
            {
                return Err(StepError::Assertion(format!(
                    "expected single connected agent label '{expected_name}', got '{primary_label}'"
                )));
            }
            let auth_suffix = if is_network_auth { " [Auth]" } else { "" };
            let expected_label = format!("MCP: {primary_label} ({bound_port}){auth_suffix}");
            if snap.mcp_pill_label != expected_label
                || !snap.mcp_pill_label.is_ascii()
                || snap.mcp_pill_label.contains("Agents")
            {
                return Err(StepError::Assertion(format!(
                    "expected singular ASCII pill '{expected_label}', got '{}'",
                    snap.mcp_pill_label
                )));
            }
            if !rendered_texts.iter().any(|t| t == &expected_label) {
                return Err(StepError::Assertion(format!(
                    "rendered status bar texts did not display singular pill '{expected_label}': {rendered_texts:?}"
                )));
            }
            if !snap
                .mcp_tooltip
                .contains("Embedded MCP Server connected (1 active,")
            {
                return Err(StepError::Assertion(format!(
                    "expected tooltip header for 1 active connection, got {:?}",
                    snap.mcp_tooltip
                )));
            }
        }
        plural_count => {
            let is_network_auth = match &snap.mcp_state {
                StatusBarMcpPillState::ConnectedAgents {
                    port,
                    active_agent_count,
                    is_network_auth,
                    ..
                } if *port == bound_port && *active_agent_count == plural_count => *is_network_auth,
                other => {
                    return Err(StepError::Assertion(format!(
                        "expected ConnectedAgents(active_agent_count={plural_count}, port={bound_port}), got {other:?}"
                    )));
                }
            };
            let auth_suffix = if is_network_auth { " [Auth]" } else { "" };
            let expected_label = format!("MCP: {plural_count} Agents ({bound_port}){auth_suffix}");
            if snap.mcp_pill_label != expected_label || !snap.mcp_pill_label.is_ascii() {
                return Err(StepError::Assertion(format!(
                    "expected plural ASCII pill '{expected_label}', got '{}'",
                    snap.mcp_pill_label
                )));
            }
            if !rendered_texts.iter().any(|t| t == &expected_label) {
                return Err(StepError::Assertion(format!(
                    "rendered status bar texts did not display plural pill '{expected_label}': {rendered_texts:?}"
                )));
            }
            let expected_header = format!("Embedded MCP Server connected ({plural_count} active,");
            if !snap.mcp_tooltip.contains(&expected_header) {
                return Err(StepError::Assertion(format!(
                    "expected tooltip header '{expected_header}', got {:?}",
                    snap.mcp_tooltip
                )));
            }
        }
    }

    Ok(())
}

/// Verifies plural multi-agent pill formatting, printable-ASCII sanitized tooltip listing for
/// every tracked agent, zero bearer-token leakage, and `<= 1.0 px` status bar layout stability.
/// Exposed for Rule 4 negative unit testing.
pub fn verify_status_bar_plural_multi_agent(
    snap: &StatusBarSnapshot,
    rendered_texts: &[String],
    bound_port: u16,
    sessions: &[TrackedAgentSession],
    status_bar_heights: &[f32],
    auth_token: Option<&str>,
) -> Result<(), StepError> {
    if sessions.len() < 2 {
        return Err(StepError::Assertion(format!(
            "plural multi-agent check requires >= 2 tracked sessions, got {}",
            sessions.len()
        )));
    }
    verify_status_bar_active_connections(snap, rendered_texts, sessions.len(), bound_port, None)?;

    if !snap
        .mcp_tooltip
        .bytes()
        .all(|b| b == b'\n' || (0x20..=0x7E).contains(&b))
    {
        return Err(StepError::Assertion(format!(
            "multi-agent hover tooltip must contain printable ASCII only: {:?}",
            snap.mcp_tooltip
        )));
    }

    for sess in sessions {
        let detail = format!("{} {}", sess.sanitized_name, sess.sanitized_version);
        if !snap.mcp_tooltip.contains(&detail) {
            return Err(StepError::Assertion(format!(
                "multi-agent hover tooltip missing sanitized details '{detail}': {:?}",
                snap.mcp_tooltip
            )));
        }
    }

    if let Some(token) = auth_token {
        let prefix = &token[..token.len().min(12)];
        let suffix = &token[token.len().saturating_sub(12)..];
        for (surface, text) in [
            ("mcp_pill_label", snap.mcp_pill_label.as_str()),
            ("mcp_tooltip", snap.mcp_tooltip.as_str()),
        ] {
            if text.contains(token) || text.contains(prefix) || text.contains(suffix) {
                return Err(StepError::Assertion(format!(
                    "bearer access token leaked into {surface}!"
                )));
            }
        }
    }

    if status_bar_heights.len() < 4 {
        return Err(StepError::Assertion(format!(
            "expected >= 4 status bar frames recorded for stability check, got {}",
            status_bar_heights.len()
        )));
    }
    let base = status_bar_heights[1];
    if (base - STATUS_BAR_HEIGHT).abs() > 1.0 {
        return Err(StepError::Assertion(format!(
            "baseline status bar height {base:.2} px diverged from {STATUS_BAR_HEIGHT:.2} px by more than 1.0 px"
        )));
    }
    for (idx, &h) in status_bar_heights.iter().enumerate().skip(1) {
        if (h - STATUS_BAR_HEIGHT).abs() > 1.0 || (h - base).abs() > 1.0 {
            return Err(StepError::Assertion(format!(
                "status bar height drifted on frame {idx} ({h:.2} px vs base {base:.2} px / target {STATUS_BAR_HEIGHT:.2} px)"
            )));
        }
    }
    Ok(())
}

fn then_status_bar_displays_active_connections(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected_count = args.usize("count")?;

    if world.gui_state.app.is_some() {
        let ctx = world
            .gui_state
            .app_ctx
            .clone()
            .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
        let app = world.gui_state.app.as_mut().ok_or_else(|| {
            StepError::Execution("missing open desktop workspace app".to_string())
        })?;
        if !app.is_mcp_server_running() {
            return Err(StepError::Assertion(format!(
                "expected MCP server to be running when asserting {expected_count} active connection(s)"
            )));
        }
        let port = app
            .mcp_bound_addr()
            .map(|a| a.port())
            .or(world.gui_state.mcp_agent_status.bound_port)
            .or_else(|| {
                world
                    .gui_state
                    .workspace_polish
                    .status_bar_clicks
                    .last()
                    .and_then(|c| c.bound_port_after)
            })
            .ok_or_else(|| StepError::MissingState("bound_port".to_string()))?;

        let cap = &mut world.gui_state.mcp_agent_status;
        cap.bound_port = Some(port);
        let mut rendered = Vec::new();
        for _ in 0..2 {
            rendered = step_status_bar_frame(&ctx, app, cap);
        }
        cap.last_snapshot = Some(app.status_bar_snapshot());
        cap.last_rendered_texts = rendered;
    }

    let cap = &world.gui_state.mcp_agent_status;
    let port = cap
        .bound_port
        .ok_or_else(|| StepError::MissingState("bound_port".to_string()))?;
    let snap = cap
        .last_snapshot
        .as_ref()
        .ok_or_else(|| StepError::MissingState("last_snapshot".to_string()))?;
    let single_name = if expected_count == 1 && cap.active_sessions.len() == 1 {
        Some(cap.active_sessions[0].sanitized_name.as_str())
    } else {
        None
    };

    verify_status_bar_active_connections(
        snap,
        &cap.last_rendered_texts,
        expected_count,
        port,
        single_name,
    )
}

fn then_status_bar_displays_plural_multi_agent_details_and_stable_layout(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = &world.gui_state.mcp_agent_status;
    let port = cap
        .bound_port
        .ok_or_else(|| StepError::MissingState("bound_port".to_string()))?;
    let snap = cap
        .last_snapshot
        .as_ref()
        .ok_or_else(|| StepError::MissingState("last_snapshot".to_string()))?;
    verify_status_bar_plural_multi_agent(
        snap,
        &cap.last_rendered_texts,
        port,
        &cap.active_sessions,
        &cap.status_bar_heights,
        cap.auth_token.as_deref(),
    )
}
