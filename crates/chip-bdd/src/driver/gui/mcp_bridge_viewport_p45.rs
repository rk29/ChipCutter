//! Live Desktop GUI–MCP Bridge (`Lever A`) and Headless Offscreen `wgpu` 3D Viewport & Gizmo
//! Rendering (`Lever B`) driver helpers for Phase 45 Milestone `p45-m6`.
//!
//! Shared by [`super::GuiDriver`] and [`crate::driver::InProcessDriver`]; `CliDriver` and
//! `McpDriver` inherit `BddDriver`'s `NotApplicableToDriver` defaults.

use std::{
    collections::HashSet,
    io::{Read as _, Write as _},
    net::{SocketAddr, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use chip_cad::PartKey;
use chip_cam::TabMarker3D;
use chip_demos::SampleId;
use chip_gui::{
    PartGizmoMode,
    app::{ChipCutterApp, URI_GUI_STATE, headless_api::HeadlessSimOptions},
    panels::{InspectorFocus, OperationTab, SetupTab},
};
use chip_math::{ArcPolyline2D, ArcSegment2D, DVec2, DVec3, ParamLength};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution, SimVerificationConfig};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use serde_json::{Value, json};

use crate::{
    builders::gui_harness::{collect_texts, find_exotic_glyph_violations, pump_ui_frame},
    driver::{
        GuiMcpAsyncPipelineCapture, GuiMcpAuthorUndoCapture, GuiMcpInspectionCapture,
        GuiMcpReadOnlyGuardCapture, GuiViewportCaptureAudit, GuiViewportRenderStats,
    },
    registry::StepError,
    steps::params::ViewportCaptureScene,
};

const BRIDGE_HTTP_TIMEOUT: Duration = Duration::from_secs(90);
const OFFSCREEN_WIDTH: u32 = 320;
const OFFSCREEN_HEIGHT: u32 = 240;

// ── Loopback HTTP JSON-RPC + UI-Thread Pump Helpers ──────────────────────────────────────────────

fn send_http_mcp_request(
    addr: SocketAddr,
    host_header: &str,
    auth_token: Option<&str>,
    session_id: &str,
    body: &str,
) -> Result<(u16, String), StepError> {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
        .map_err(|e| StepError::Execution(format!("connect to GUI MCP HTTP server {addr}: {e}")))?;
    stream
        .set_read_timeout(Some(BRIDGE_HTTP_TIMEOUT))
        .map_err(|e| StepError::Execution(format!("set_read_timeout: {e}")))?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| StepError::Execution(format!("set_write_timeout: {e}")))?;

    let mut req = format!(
        "POST /mcp HTTP/1.1\r\nHost: {host_header}\r\nContent-Type: application/json\r\nMcp-Session-Id: {session_id}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    if let Some(tok) = auth_token {
        req.push_str(&format!("Authorization: Bearer {tok}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);

    stream
        .write_all(req.as_bytes())
        .map_err(|e| StepError::Execution(format!("write GUI MCP HTTP request: {e}")))?;
    stream
        .flush()
        .map_err(|e| StepError::Execution(format!("flush GUI MCP HTTP request: {e}")))?;

    let mut raw = String::new();
    stream
        .read_to_string(&mut raw)
        .map_err(|e| StepError::Execution(format!("read GUI MCP HTTP response: {e}")))?;

    let (head, resp_body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    Ok((status, resp_body.to_string()))
}

fn post_rpc_with_ui_pump(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
    payload: &Value,
) -> Result<(u16, Value), StepError> {
    let bound = app
        .mcp_bound_addr()
        .ok_or_else(|| StepError::Execution("embedded MCP server is not running".to_string()))?;
    let connect_addr = SocketAddr::from(([127, 0, 0, 1], bound.port()));
    let host_header = format!("127.0.0.1:{}", bound.port());
    let auth_owned = auth_token.map(str::to_string);
    let sid_owned = session_id.to_string();
    let body = payload.to_string();

    let done = Arc::new(AtomicBool::new(false));
    let done_worker = Arc::clone(&done);
    let handle = std::thread::spawn(move || {
        let res = send_http_mcp_request(
            connect_addr,
            &host_header,
            auth_owned.as_deref(),
            &sid_owned,
            &body,
        );
        done_worker.store(true, Ordering::Release);
        res
    });

    let deadline = Instant::now() + BRIDGE_HTTP_TIMEOUT;
    while !done.load(Ordering::Acquire) {
        if Instant::now() >= deadline {
            return Err(StepError::Execution(format!(
                "timed out pumping headless UI thread for live GUI MCP request: {}",
                payload
                    .get("method")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown")
            )));
        }
        app.step_mcp_headless(ctx);
        std::thread::sleep(Duration::from_millis(2));
    }
    app.step_mcp_headless(ctx);

    let (status, resp_body) = handle
        .join()
        .map_err(|_| StepError::Execution("GUI MCP HTTP client thread panicked".to_string()))??;
    let parsed = serde_json::from_str::<Value>(&resp_body)
        .unwrap_or_else(|_| Value::String(resp_body.clone()));
    Ok((status, parsed))
}

struct ParsedToolCall {
    http_status: u16,
    is_error: bool,
    text: String,
    json_payload: Option<Value>,
    has_png_image_block: bool,
}

fn call_gui_mcp_tool(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
    req_id: u64,
    tool_name: &str,
    arguments: Value,
) -> Result<ParsedToolCall, StepError> {
    let payload = json!({
        "jsonrpc": "2.0",
        "id": req_id,
        "method": "tools/call",
        "params": {
            "name": tool_name,
            "arguments": arguments,
        }
    });
    let (http_status, resp) = post_rpc_with_ui_pump(app, ctx, session_id, auth_token, &payload)?;
    let result = resp.get("result");
    let is_error = result
        .and_then(|r| r.get("isError"))
        .and_then(Value::as_bool)
        .unwrap_or_else(|| resp.get("error").is_some());

    let mut text = String::new();
    let mut has_png_image_block = false;
    if let Some(items) = result
        .and_then(|r| r.get("content"))
        .and_then(Value::as_array)
    {
        for item in items {
            match item.get("type").and_then(Value::as_str) {
                Some("text") => {
                    if text.is_empty()
                        && let Some(t) = item.get("text").and_then(Value::as_str)
                    {
                        text = t.to_string();
                    }
                }
                Some("image") => {
                    let mime_ok = item
                        .get("mimeType")
                        .and_then(Value::as_str)
                        .is_some_and(|m| m == "image/png");
                    let data_ok = item
                        .get("data")
                        .and_then(Value::as_str)
                        .is_some_and(|d| d.starts_with("iVBORw0KGgo") && d.len() > 64);
                    if mime_ok && data_ok {
                        has_png_image_block = true;
                    }
                }
                _ => {}
            }
        }
    }
    if text.is_empty()
        && let Some(err_msg) = resp
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
    {
        text = err_msg.to_string();
    }
    let json_payload = serde_json::from_str::<Value>(&text).ok();

    Ok(ParsedToolCall {
        http_status,
        is_error,
        text,
        json_payload,
        has_png_image_block,
    })
}

fn read_gui_mcp_resource(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
    req_id: u64,
    uri: &str,
) -> Result<(u16, Option<Value>), StepError> {
    let payload = json!({
        "jsonrpc": "2.0",
        "id": req_id,
        "method": "resources/read",
        "params": { "uri": uri }
    });
    let (status, resp) = post_rpc_with_ui_pump(app, ctx, session_id, auth_token, &payload)?;
    let text = resp
        .get("result")
        .and_then(|r| r.get("contents"))
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("text"))
        .and_then(Value::as_str);
    let parsed = text.and_then(|t| serde_json::from_str::<Value>(t).ok());
    Ok((status, parsed))
}

fn audit_10_frame_workspace_stability(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    full_workspace: bool,
) -> (usize, f32, Vec<String>) {
    let mut frame_time = ctx.input(|i| i.time).max(1.0);
    // Warm up 2 frames before the 10-frame stability window so initial layout settles.
    for _ in 0..2 {
        frame_time += 0.05;
        let _ = pump_ui_frame(
            ctx,
            egui::vec2(1280.0, 800.0),
            frame_time,
            Vec::new(),
            |ui| {
                if full_workspace {
                    app.render_headless_workspace_frame(ui);
                } else {
                    app.draw_bottom_status_bar(ui);
                    let _ = egui::CentralPanel::default().show(ui, |_ui| {});
                }
            },
        );
    }

    let mut heights = Vec::with_capacity(10);
    let mut violations = Vec::new();
    for _ in 0..10 {
        frame_time += 0.05;
        let mut central_bottom = 0.0_f32;
        let shapes = pump_ui_frame(
            ctx,
            egui::vec2(1280.0, 800.0),
            frame_time,
            Vec::new(),
            |ui| {
                if full_workspace {
                    app.render_headless_workspace_frame(ui);
                } else {
                    app.draw_bottom_status_bar(ui);
                    let resp = egui::CentralPanel::default().show(ui, |_ui| {});
                    central_bottom = resp.response.rect.bottom();
                }
            },
        );
        if full_workspace {
            let status_h = app.status_bar_snapshot().mcp_pill_label.len();
            // Also measure status bar panel rect via bottom panel height (exact `STATUS_BAR_HEIGHT`).
            let _ = status_h;
            let bar_h = ctx
                .memory(|m| {
                    m.area_rect(egui::Id::unique("bottom_status_bar"))
                        .map(|r| r.height())
                })
                .unwrap_or(chip_gui::app::status_bar::STATUS_BAR_HEIGHT);
            heights.push(bar_h);
        } else {
            heights.push(800.0 - central_bottom);
        }
        let mut texts = Vec::new();
        for cs in &shapes {
            collect_texts(&cs.shape, &mut texts);
        }
        violations.extend(find_exotic_glyph_violations(&texts));
    }

    let min_h = heights.iter().copied().fold(f32::INFINITY, f32::min);
    let max_h = heights.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let drift = if heights.is_empty() {
        0.0
    } else {
        (max_h - min_h).abs()
    };
    (heights.len(), drift, violations)
}

// ── Lever A: Live Desktop GUI–MCP Bridge Workflows ───────────────────────────────────────────────

pub(crate) fn gui_mcp_seed_model_setup_and_op_impl(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<(), StepError> {
    app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
        .map_err(|e| StepError::Execution(format!("load MachinedPlate sample: {e}")))?;
    app.sync_viewport_scene_state();
    if app.project().setups.is_empty() || app.project().setups[0].operations.is_empty() {
        return Err(StepError::Execution(
            "MachinedPlate sample missing setup or cutting operation".to_string(),
        ));
    }
    Ok(())
}

pub(crate) fn gui_mcp_query_live_state_and_project_impl(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
) -> Result<GuiMcpInspectionCapture, StepError> {
    let expected_project_name = app.project().project_name.clone();
    let expected_setup_id = app
        .project()
        .setups
        .first()
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("setup_0".to_string()))?;
    let expected_op_id = app
        .project()
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .map(|o| o.id.clone())
        .ok_or_else(|| StepError::MissingState("op_0".to_string()))?;
    let primary_model_id = app
        .project()
        .primary_part_model()
        .map(|m| m.id.clone())
        .ok_or_else(|| StepError::MissingState("primary_part_model".to_string()))?;

    // 1. tools/list
    let (st_tools, tools_resp) = post_rpc_with_ui_pump(
        app,
        ctx,
        session_id,
        auth_token,
        &json!({ "jsonrpc": "2.0", "id": 10, "method": "tools/list", "params": {} }),
    )?;
    if st_tools != 200 {
        return Err(StepError::Assertion(format!(
            "tools/list expected HTTP 200, got {st_tools}"
        )));
    }
    let tool_names: HashSet<String> = tools_resp
        .get("result")
        .and_then(|r| r.get("tools"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|t| t.get("name").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let has_gui_tools = [
        "gui_get_session_state",
        "gui_set_camera",
        "gui_set_visibility",
        "gui_focus_item",
        "gui_capture_viewport",
        "gui_undo_redo",
        "gui_select_model",
        "gui_focus_setup_part",
    ]
    .iter()
    .all(|name| tool_names.contains(*name));

    // 2. resources/list & resources/read (`chipcutter://gui/state` and `chipcutter://project/summary`)
    let (st_res_list, res_list_resp) = post_rpc_with_ui_pump(
        app,
        ctx,
        session_id,
        auth_token,
        &json!({ "jsonrpc": "2.0", "id": 11, "method": "resources/list", "params": {} }),
    )?;
    if st_res_list != 200 {
        return Err(StepError::Assertion(format!(
            "resources/list expected HTTP 200, got {st_res_list}"
        )));
    }
    let has_gui_state_resource = res_list_resp
        .get("result")
        .and_then(|r| r.get("resources"))
        .and_then(Value::as_array)
        .is_some_and(|arr| {
            arr.iter()
                .any(|r| r.get("uri").and_then(Value::as_str) == Some(URI_GUI_STATE))
        });

    let (st_gui_res, gui_res_json) =
        read_gui_mcp_resource(app, ctx, session_id, auth_token, 12, URI_GUI_STATE)?;
    if st_gui_res != 200 {
        return Err(StepError::Assertion(format!(
            "resources/read {URI_GUI_STATE} expected HTTP 200, got {st_gui_res}"
        )));
    }
    let gui_state_resource_project_name = gui_res_json
        .as_ref()
        .and_then(|v| v.get("project_name"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    let (st_sum_res, sum_res_json) = read_gui_mcp_resource(
        app,
        ctx,
        session_id,
        auth_token,
        13,
        "chipcutter://project/summary",
    )?;
    if st_sum_res != 200 {
        return Err(StepError::Assertion(format!(
            "resources/read project/summary expected HTTP 200, got {st_sum_res}"
        )));
    }
    let summary_resource_project_name = sum_res_json
        .as_ref()
        .and_then(|v| v.get("project_name"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    // 3. gui_get_session_state & project_info & setup_inspect & op_inspect
    let sess_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        14,
        "gui_get_session_state",
        json!({}),
    )?;
    let session_state_setup_id = sess_res
        .json_payload
        .as_ref()
        .and_then(|v| v.get("active_setup_id"))
        .and_then(Value::as_str)
        .map(str::to_string);

    let proj_info = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        15,
        "project_info",
        json!({}),
    )?;
    let setup_insp = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        16,
        "setup_inspect",
        json!({ "setup": expected_setup_id }),
    )?;
    let op_insp = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        17,
        "op_inspect",
        json!({ "setup": expected_setup_id, "op": expected_op_id }),
    )?;
    let project_info_has_setup_and_op = proj_info.http_status == 200
        && !proj_info.is_error
        && setup_insp.http_status == 200
        && !setup_insp.is_error
        && op_insp.http_status == 200
        && !op_insp.is_error
        && setup_insp.text.contains(&expected_setup_id)
        && op_insp.text.contains(&expected_op_id);

    // 4. Live GUI inspection/view tools: camera, visibility, select_model, focus_setup_part, focus_item, capture_viewport
    let cam_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        18,
        "gui_set_camera",
        json!({ "view": "iso", "fit": true, "orthographic": true }),
    )?;
    let vis_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        19,
        "gui_set_visibility",
        json!({
            "toolpaths": true,
            "rapids": true,
            "stock": true,
            "fixtures": true,
            "z_planes": true,
            "grid": true
        }),
    )?;
    let sel_model_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        20,
        "gui_select_model",
        json!({ "model_id": primary_model_id }),
    )?;
    let focus_part_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        21,
        "gui_focus_setup_part",
        json!({ "setup": expected_setup_id, "model_id": primary_model_id, "enable_gizmo": false }),
    )?;
    let focus_op_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        22,
        "gui_focus_item",
        json!({
            "kind": "operation",
            "setup": expected_setup_id,
            "id": expected_op_id,
            "tab": "geometry"
        }),
    )?;
    let focused_op_matches = focus_op_res
        .json_payload
        .as_ref()
        .and_then(|v| v.get("inspector_focus"))
        .and_then(|f| f.get("op_id"))
        .and_then(Value::as_str)
        .is_some_and(|id| id == expected_op_id);

    let cap_vp_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        23,
        "gui_capture_viewport",
        json!({ "width": 256, "height": 192 }),
    )?;

    let telemetry = app.mcp_telemetry_snapshot();
    let (layout_frame_count, layout_max_height_drift_px, layout_exotic_glyph_violations) =
        audit_10_frame_workspace_stability(app, ctx, true);

    Ok(GuiMcpInspectionCapture {
        tools_count: tool_names.len(),
        has_gui_tools,
        has_gui_state_resource,
        expected_project_name,
        expected_setup_id,
        expected_op_id,
        gui_state_resource_project_name,
        summary_resource_project_name,
        session_state_setup_id,
        project_info_has_setup_and_op,
        camera_set_ok: cam_res.http_status == 200 && !cam_res.is_error,
        visibility_set_ok: vis_res.http_status == 200 && !vis_res.is_error,
        focus_item_ok: focus_op_res.http_status == 200 && !focus_op_res.is_error,
        focused_op_matches,
        select_model_ok: sel_model_res.http_status == 200 && !sel_model_res.is_error,
        focus_setup_part_ok: focus_part_res.http_status == 200 && !focus_part_res.is_error,
        capture_viewport_png_ok: cap_vp_res.http_status == 200
            && !cap_vp_res.is_error
            && cap_vp_res.has_png_image_block,
        telemetry_total_calls: telemetry.total_calls,
        telemetry_recent_count: telemetry.recent_calls.len(),
        layout_frame_count,
        layout_max_height_drift_px,
        layout_exotic_glyph_violations,
    })
}

pub(crate) fn gui_mcp_add_op_fixture_keepout_impl(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
) -> Result<GuiMcpAuthorUndoCapture, StepError> {
    let setup_id = app
        .project()
        .setups
        .first()
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("setup_0".to_string()))?;

    let ops_before = app.project().setups[0].operations.len();
    let fixtures_before = app.project().setups[0].fixtures.len();
    let keepouts_before = app.project().avoid_regions.len();

    let op_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        30,
        "op_add",
        json!({
            "setup": setup_id,
            "strategy": "facing",
            "name": "Live Bridge Facing"
        }),
    )?;
    let fix_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        31,
        "workholding_add",
        json!({
            "setup": setup_id,
            "kind": "vise",
            "vise_preset": "generic"
        }),
    )?;
    let ko_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        32,
        "keepout_manage",
        json!({
            "action": "add",
            "name": "Live Bridge Keep-Out"
        }),
    )?;

    let all_add_calls_ok = op_res.http_status == 200
        && !op_res.is_error
        && fix_res.http_status == 200
        && !fix_res.is_error
        && ko_res.http_status == 200
        && !ko_res.is_error;

    Ok(GuiMcpAuthorUndoCapture {
        ops_before,
        fixtures_before,
        keepouts_before,
        ops_after_add: app.project().setups[0].operations.len(),
        fixtures_after_add: app.project().setups[0].fixtures.len(),
        keepouts_after_add: app.project().avoid_regions.len(),
        undo_len_after_add: app.undo_len(),
        all_add_calls_ok,
        ..Default::default()
    })
}

pub(crate) fn gui_mcp_invoke_undo_impl(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
    cap: &mut GuiMcpAuthorUndoCapture,
) -> Result<(), StepError> {
    let mut undo_applied = 0usize;
    for step in 0..3_u64 {
        let res = call_gui_mcp_tool(
            app,
            ctx,
            session_id,
            auth_token,
            40 + step,
            "gui_undo_redo",
            json!({ "action": "undo" }),
        )?;
        if res.http_status == 200
            && !res.is_error
            && res
                .json_payload
                .as_ref()
                .and_then(|v| v.get("applied"))
                .and_then(Value::as_bool)
                .unwrap_or(false)
        {
            undo_applied += 1;
        }
    }
    cap.ops_after_undo = app.project().setups[0].operations.len();
    cap.fixtures_after_undo = app.project().setups[0].fixtures.len();
    cap.keepouts_after_undo = app.project().avoid_regions.len();
    cap.undo_calls_applied = undo_applied;
    Ok(())
}

pub(crate) fn gui_mcp_invoke_redo_impl(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
    cap: &mut GuiMcpAuthorUndoCapture,
) -> Result<(), StepError> {
    let mut redo_applied = 0usize;
    for step in 0..3_u64 {
        let res = call_gui_mcp_tool(
            app,
            ctx,
            session_id,
            auth_token,
            50 + step,
            "gui_undo_redo",
            json!({ "action": "redo" }),
        )?;
        if res.http_status == 200
            && !res.is_error
            && res
                .json_payload
                .as_ref()
                .and_then(|v| v.get("applied"))
                .and_then(Value::as_bool)
                .unwrap_or(false)
        {
            redo_applied += 1;
        }
    }
    cap.ops_after_redo = app.project().setups[0].operations.len();
    cap.fixtures_after_redo = app.project().setups[0].fixtures.len();
    cap.keepouts_after_redo = app.project().avoid_regions.len();
    cap.redo_calls_applied = redo_applied;
    Ok(())
}

pub(crate) fn gui_mcp_run_live_generate_and_simulate_impl(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
) -> Result<GuiMcpAsyncPipelineCapture, StepError> {
    let setup_id = app
        .project()
        .setups
        .first()
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("setup_0".to_string()))?;

    let gen_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        60,
        "generate",
        json!({ "setup": setup_id }),
    )?;
    let generate_passed = gen_res
        .json_payload
        .as_ref()
        .and_then(|v| v.get("passed"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let generated_op_count = gen_res
        .json_payload
        .as_ref()
        .and_then(|v| v.get("generated_count"))
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(0);
    let total_segment_count = gen_res
        .json_payload
        .as_ref()
        .and_then(|v| v.get("operations"))
        .and_then(Value::as_array)
        .map(|ops| {
            ops.iter()
                .filter_map(|o| o.get("segment_count").and_then(Value::as_u64))
                .map(|n| usize::try_from(n).unwrap_or(0))
                .sum()
        })
        .unwrap_or(0);

    let sim_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        61,
        "simulate",
        json!({
            "setup": setup_id,
            "engine": "heightmap",
            "resolution": "standard",
            "backend": "cpu"
        }),
    )?;
    let simulate_passed = sim_res
        .json_payload
        .as_ref()
        .and_then(|v| v.get("passed"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let first_setup_sim = sim_res
        .json_payload
        .as_ref()
        .and_then(|v| v.get("setups"))
        .and_then(Value::as_array)
        .and_then(|a| a.first());
    let sim_total_time_sec = first_setup_sim
        .and_then(|s| s.get("total_time_sec"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let sim_initial_volume_mm3 = first_setup_sim
        .and_then(|s| s.get("initial_stock_volume_mm3"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let sim_remaining_volume_mm3 = first_setup_sim
        .and_then(|s| s.get("remaining_stock_volume_mm3"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);

    Ok(GuiMcpAsyncPipelineCapture {
        generate_http_status: gen_res.http_status,
        generate_is_error: gen_res.is_error,
        generate_passed,
        generated_op_count,
        total_segment_count,
        simulate_http_status: sim_res.http_status,
        simulate_is_error: sim_res.is_error,
        simulate_passed,
        sim_total_time_sec,
        sim_initial_volume_mm3,
        sim_remaining_volume_mm3,
        app_has_active_sim_result: app.sim_panel_mut().active_result.is_some(),
    })
}

pub(crate) fn gui_mcp_probe_read_only_guard_impl(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
) -> Result<GuiMcpReadOnlyGuardCapture, StepError> {
    let before_project = app.project().clone();
    let before_undo_len = app.undo_len();
    let setup_id = app
        .project()
        .setups
        .first()
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("setup_0".to_string()))?;

    // 1. Read-only inspection queries must succeed cleanly.
    let state_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        70,
        "gui_get_session_state",
        json!({}),
    )?;
    let info_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        71,
        "project_info",
        json!({}),
    )?;
    let (res_status, gui_res_json) =
        read_gui_mcp_resource(app, ctx, session_id, auth_token, 72, URI_GUI_STATE)?;

    // 2. Modifying requests (core CAM write + GUI undo/redo + generate) must be refused.
    let op_write = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        73,
        "op_add",
        json!({
            "setup": setup_id,
            "strategy": "facing",
            "name": "Must Be Refused"
        }),
    )?;
    let undo_write = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        74,
        "gui_undo_redo",
        json!({ "action": "undo" }),
    )?;
    let gen_write = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        75,
        "generate",
        json!({ "setup": setup_id }),
    )?;

    let project_unchanged = *app.project() == before_project;
    let undo_len_unchanged = app.undo_len() == before_undo_len;

    let (
        status_bar_frame_count,
        status_bar_max_height_drift_px,
        status_bar_exotic_glyph_violations,
    ) = audit_10_frame_workspace_stability(app, ctx, false);

    Ok(GuiMcpReadOnlyGuardCapture {
        read_only_enabled: app.is_mcp_read_only(),
        session_state_ok: state_res.http_status == 200 && !state_res.is_error,
        project_info_ok: info_res.http_status == 200 && !info_res.is_error,
        gui_state_resource_ok: res_status == 200 && gui_res_json.is_some(),
        write_op_add_rejected: op_write.http_status == 200 && op_write.is_error,
        write_op_add_mentions_read_only: op_write.text.to_ascii_lowercase().contains("read-only"),
        write_undo_redo_rejected: undo_write.http_status == 200 && undo_write.is_error,
        write_undo_redo_mentions_read_only: undo_write
            .text
            .to_ascii_lowercase()
            .contains("read-only"),
        write_generate_rejected: gen_write.http_status == 200 && gen_write.is_error,
        project_unchanged,
        undo_len_unchanged,
        status_bar_frame_count,
        status_bar_max_height_drift_px,
        status_bar_exotic_glyph_violations,
    })
}

// ── Lever B: Headless Offscreen wgpu 3D Viewport & All 7 Gizmos ──────────────────────────────────

/// Decodes a rendered PNG + RGBA buffer and computes non-background coverage, color diversity,
/// and optional baseline pixel delta. Exposed publicly for negative unit tests.
pub fn analyze_offscreen_render_stats(
    rgba: &[u8],
    png_bytes: &[u8],
    width: u32,
    height: u32,
    baseline_rgba: Option<&[u8]>,
) -> Result<GuiViewportRenderStats, StepError> {
    if png_bytes.len() < 8 {
        return Err(StepError::Assertion(
            "offscreen viewport PNG buffer is empty or truncated".to_string(),
        ));
    }
    let decoded = image::load_from_memory_with_format(png_bytes, image::ImageFormat::Png)
        .map_err(|e| StepError::Assertion(format!("invalid PNG output: {e}")))?
        .to_rgba8();
    let (decoded_width, decoded_height) = decoded.dimensions();
    let expected_len = (width as usize) * (height as usize) * 4;
    if rgba.len() != expected_len || decoded.as_raw().len() != expected_len {
        return Err(StepError::Assertion(format!(
            "offscreen RGBA/PNG size mismatch: expected {width}x{height} ({expected_len} bytes), decoded {decoded_width}x{decoded_height}"
        )));
    }

    let w = width as usize;
    let h = height as usize;
    let total_pixels = w * h;
    // Reference top-left and bottom-left pixels to account for studio vertical background gradient.
    let top_bg = [rgba[0], rgba[1], rgba[2]];
    let bot_off = (h.saturating_sub(1) * w) * 4;
    let bot_bg = [rgba[bot_off], rgba[bot_off + 1], rgba[bot_off + 2]];

    let mut non_background_pixels = 0usize;
    let mut quantized: HashSet<(u8, u8, u8)> = HashSet::new();
    let mut diff_pixels_vs_baseline = 0usize;
    let mut abs_rgb_delta_sum = 0u64;

    for y in 0..h {
        let t = if h > 1 {
            y as f32 / (h - 1) as f32
        } else {
            0.0
        };
        let bg_r = (f32::from(top_bg[0]) * (1.0 - t) + f32::from(bot_bg[0]) * t) as i32;
        let bg_g = (f32::from(top_bg[1]) * (1.0 - t) + f32::from(bot_bg[1]) * t) as i32;
        let bg_b = (f32::from(top_bg[2]) * (1.0 - t) + f32::from(bot_bg[2]) * t) as i32;

        for x in 0..w {
            let idx = (y * w + x) * 4;
            let (r, g, b) = (rgba[idx], rgba[idx + 1], rgba[idx + 2]);
            quantized.insert((r >> 4, g >> 4, b >> 4));

            let bg_dist = (i32::from(r) - bg_r).abs()
                + (i32::from(g) - bg_g).abs()
                + (i32::from(b) - bg_b).abs();
            if bg_dist > 14 {
                non_background_pixels += 1;
            }

            if let Some(base) = baseline_rgba
                && base.len() == expected_len
            {
                let delta = (i32::from(r) - i32::from(base[idx])).abs()
                    + (i32::from(g) - i32::from(base[idx + 1])).abs()
                    + (i32::from(b) - i32::from(base[idx + 2])).abs();
                abs_rgb_delta_sum += delta as u64;
                if delta > 12 {
                    diff_pixels_vs_baseline += 1;
                }
            }
        }
    }

    let mean_abs_rgb_delta_vs_baseline = if baseline_rgba.is_some() && total_pixels > 0 {
        abs_rgb_delta_sum as f64 / (total_pixels as f64 * 3.0)
    } else {
        0.0
    };

    Ok(GuiViewportRenderStats {
        width,
        height,
        png_byte_len: png_bytes.len(),
        decoded_width,
        decoded_height,
        total_pixels,
        non_background_pixels,
        distinct_quantized_colors: quantized.len(),
        diff_pixels_vs_baseline,
        mean_abs_rgb_delta_vs_baseline,
    })
}

pub(crate) fn gui_viewport_prepare_scene_impl(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    scene: ViewportCaptureScene,
) -> Result<(), StepError> {
    match scene {
        ViewportCaptureScene::PartStockAndFixtures => {
            app.load_catalog_sample_headless(ctx, SampleId::FixturePlateDowelFlip)
                .map_err(|e| {
                    StepError::Execution(format!("load FixturePlateDowelFlip sample: {e}"))
                })?;
            app.set_active_setup_idx(0);
            app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
            app.set_setup_tab(SetupTab::Fixtures);
            app.set_viewport_visibility_headless(
                Some(true),
                Some(true),
                Some(false),
                Some(false),
                Some(false),
            );
            app.reset_and_fit_isometric_workspace_camera();
            app.sync_viewport_scene_state();
        }
        ViewportCaptureScene::ToolpathsCutterAndSimulatedStock => {
            app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
                .map_err(|e| StepError::Execution(format!("load MachinedPlate sample: {e}")))?;
            // Attach shared headless GpuSimContext when Lavapipe/Vulkan compute is available so
            // `sim_gpu_render` direct GPU stock rendering is exercised cleanly on the same device.
            let has_gpu = app.attach_shared_headless_gpu_sim_ctx();
            let gen_outcome = app
                .generate_filtered_and_wait_headless(ctx, None, None, Duration::from_secs(120))
                .map_err(|e| StepError::Execution(format!("headless generate failed: {e}")))?;
            if gen_outcome.generated.is_empty() || !gen_outcome.errors.is_empty() {
                return Err(StepError::Execution(format!(
                    "expected clean generated toolpaths, got {} generated / {} errors",
                    gen_outcome.generated.len(),
                    gen_outcome.errors.len()
                )));
            }
            let opts = HeadlessSimOptions {
                engine: SimEngineKind::TriDexel,
                resolution: SimResolution::Standard,
                backend_choice: if has_gpu {
                    SimComputeBackendChoice::Auto
                } else {
                    SimComputeBackendChoice::Cpu
                },
                verify_config: SimVerificationConfig::default(),
                initial_stock_from_part: false,
                tolerance_mm: None,
                cl_override: None,
                auto_generate_if_needed: false,
            };
            let _sim = app
                .simulate_setup_with_options_headless(ctx, 0, &opts, Duration::from_secs(120))
                .map_err(|e| StepError::Execution(format!("headless simulation failed: {e}")))?;
            if !app.scrub_sim_progress_headless(0.45) {
                return Err(StepError::Execution(
                    "failed to scrub completed simulation to midpoint".to_string(),
                ));
            }
            app.set_viewport_visibility_headless(
                Some(false),
                Some(false),
                Some(true),
                Some(true),
                Some(false),
            );
            app.reset_and_fit_isometric_workspace_camera();
            app.sync_viewport_scene_state();
        }
        ViewportCaptureScene::BoundariesKeepoutsReachAndMeasure => {
            app.load_catalog_sample_headless(ctx, SampleId::KeepOutClamps)
                .map_err(|e| StepError::Execution(format!("load KeepOutClamps sample: {e}")))?;
            app.set_active_setup_idx(0);
            if app.project().setups.is_empty() || app.project().setups[0].operations.is_empty() {
                return Err(StepError::Execution(
                    "KeepOutClamps sample missing setup or operation".to_string(),
                ));
            }
            app.set_inspector_focus(InspectorFocus::Operation {
                setup_idx: 0,
                op_idx: 0,
            });
            app.set_operation_tab(OperationTab::Geometry);

            // Run real reach analysis using the active operation's tool (or first project tool).
            let tool = app.project().setups[0].operations[0]
                .tool_id
                .as_ref()
                .and_then(|tid| app.project().tool(tid).cloned())
                .or_else(|| app.project().tools.first().cloned())
                .ok_or_else(|| {
                    StepError::Execution("missing tool for reach analysis".to_string())
                })?;
            let _reach = app
                .run_reach_analysis_headless(0, &tool)
                .map_err(|e| StepError::Execution(format!("run_reach_analysis_headless: {e}")))?;
            app.set_show_reach_heatmap(true);

            // Activate a real face-to-face measurement between two distinct B-Rep faces.
            let face_ids: Vec<chip_cad::FaceId> = app
                .effective_cad_doc_and_rev()
                .map(|(doc, _)| doc.faces.iter().map(|f| f.id).collect())
                .unwrap_or_default();
            if face_ids.len() < 2 {
                return Err(StepError::Execution(
                    "expected >= 2 B-Rep faces for viewport measurement".to_string(),
                ));
            }
            let face_a = face_ids[0];
            let face_b = face_ids[face_ids.len() / 2];
            let _meas = app
                .activate_measure_face_pair_headless(face_a, face_b)
                .map_err(|e| StepError::Execution(format!("activate measure face pair: {e}")))?;

            // Add a live holding-tab marker preview at the setup stock perimeter.
            let resolved = app
                .resolve_active_setup_headless()
                .map_err(|e| StepError::Execution(format!("resolve setup: {e}")))?;
            let stock_bb = resolved.stock.aabb_wcs();
            app.set_preview_tab_marker_headless(Some(TabMarker3D {
                contour_index: 0,
                s_norm: 0.5,
                center_wcs: DVec3::new(
                    0.5 * (stock_bb.min.x + stock_bb.max.x),
                    stock_bb.min.y + 4.0,
                    stock_bb.min.z,
                ),
                tangent_xy: DVec2::X,
                width_mm: 6.0,
                height_mm: 2.5,
                is_triangular: false,
                is_shared_bridge: false,
            }));

            app.set_viewport_visibility_headless(
                Some(true),
                Some(true),
                Some(false),
                Some(false),
                Some(true),
            );
            app.reset_and_fit_isometric_workspace_camera();
            app.sync_viewport_scene_state();
        }
        ViewportCaptureScene::TransformWcsRotaryAndSketchGuides => {
            app.load_catalog_sample_headless(ctx, SampleId::RotaryCrankshaftFixture)
                .map_err(|e| {
                    StepError::Execution(format!("load RotaryCrankshaftFixture sample: {e}"))
                })?;
            app.set_active_setup_idx(0);

            let setup_id = app
                .project()
                .setups
                .first()
                .map(|s| s.id.clone())
                .ok_or_else(|| StepError::Execution("missing rotary setup".to_string()))?;
            let primary_model_id = app
                .project()
                .primary_part_model()
                .map(|m| m.id.clone())
                .ok_or_else(|| StepError::Execution("missing rotary part model".to_string()))?;

            // Author a visible 2D sketch with rectangle (lines + arc corners), circle, and arc polyline.
            let mut sketch = SketchLayer::new("sk_vp_guides", "Guide Sketch", &setup_id);
            sketch.entities.push(SketchEntityEntry {
                id: "ent_rect".to_string(),
                name: "Guide Frame".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::Rectangle {
                    anchor: RectAnchorMode::Center,
                    x: ParamLength::from_mm(0.0),
                    y: ParamLength::from_mm(0.0),
                    width: ParamLength::from_mm(44.0),
                    height: ParamLength::from_mm(26.0),
                    corner_radius: ParamLength::from_mm(4.0),
                    rotation_deg: 0.0,
                },
            });
            sketch.entities.push(SketchEntityEntry {
                id: "ent_circle".to_string(),
                name: "Guide Bore".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_circle(
                    ParamLength::from_mm(10.0),
                    ParamLength::from_mm(0.0),
                    ParamLength::from_mm(12.0),
                ),
            });
            let arc_poly = ArcPolyline2D {
                segments: vec![
                    ArcSegment2D::Line {
                        start: DVec2::new(-18.0, -8.0),
                        end: DVec2::new(0.0, -8.0),
                    },
                    ArcSegment2D::from_bulge(
                        DVec2::new(0.0, -8.0),
                        DVec2::new(14.0, 6.0),
                        0.414_213_56,
                    ),
                ],
                closed: false,
            };
            sketch.entities.push(SketchEntityEntry {
                id: "ent_arc".to_string(),
                name: "Guide Arc".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_polyline(arc_poly),
            });
            sketch.rebuild_regions(None);
            let _sk_idx = app.add_sketch_headless(sketch);

            // Focus setup + select part + activate Part Transform Gizmo.
            app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
            app.set_setup_tab(SetupTab::Wcs);
            app.set_selected_setup_part(Some(PartKey::whole_model(primary_model_id)));
            app.set_part_gizmo_mode_headless(true, PartGizmoMode::Translate);
            app.set_viewport_visibility_headless(
                Some(true),
                Some(true),
                Some(false),
                Some(false),
                Some(false),
            );
            app.reset_and_fit_isometric_workspace_camera();
            app.sync_viewport_scene_state();
        }
    }
    Ok(())
}

pub(crate) fn gui_viewport_capture_scene_impl(
    app: &mut ChipCutterApp,
    _ctx: &egui::Context,
    scene: ViewportCaptureScene,
) -> Result<GuiViewportCaptureAudit, StepError> {
    match scene {
        ViewportCaptureScene::PartStockAndFixtures => {
            // Baseline: part + WCS triad only (stock & fixtures hidden).
            app.set_viewport_visibility_headless(
                Some(false),
                Some(false),
                Some(false),
                Some(false),
                Some(false),
            );
            let (base_rgba, _base_png) = app
                .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                .map_err(StepError::Execution)?;

            // Full scene: part + raw stock + WCS triad + enabled fixtures + probed pin datum.
            app.set_viewport_visibility_headless(
                Some(true),
                Some(true),
                Some(false),
                Some(false),
                Some(false),
            );
            let (full_rgba, full_png) = app
                .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                .map_err(StepError::Execution)?;
            let primary = analyze_offscreen_render_stats(
                &full_rgba,
                &full_png,
                OFFSCREEN_WIDTH,
                OFFSCREEN_HEIGHT,
                Some(&base_rgba),
            )?;
            let (fixture_count, _, fixture_triangle_count) = app.viewport_fixture_geometry_counts();

            Ok(GuiViewportCaptureAudit {
                scene,
                primary,
                has_stock_visual: app.viewport_has_stock_visual(),
                fixture_count,
                fixture_triangle_count,
                has_probed_pin_datum: app.highlight().probed_pin_datum.is_some(),
                ..Default::default()
            })
        }
        ViewportCaptureScene::ToolpathsCutterAndSimulatedStock => {
            // Baseline: part only (simulation & toolpaths hidden).
            app.sim_panel_mut().show_simulation = false;
            app.set_viewport_visibility_headless(
                Some(false),
                Some(false),
                Some(false),
                Some(false),
                Some(false),
            );
            let (base_rgba, _base_png) = app
                .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                .map_err(StepError::Execution)?;

            // Full scene: generated toolpaths + animated 3D cutter assembly + simulated stock.
            app.sim_panel_mut().show_simulation = true;
            app.sim_panel_mut().show_machined_stock = true;
            app.sim_panel_mut().show_cutter_assembly = true;
            app.set_viewport_visibility_headless(
                Some(false),
                Some(false),
                Some(true),
                Some(true),
                Some(false),
            );
            let _ = app.scrub_sim_progress_headless(0.45);
            let (full_rgba, full_png) = app
                .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                .map_err(StepError::Execution)?;
            let primary = analyze_offscreen_render_stats(
                &full_rgba,
                &full_png,
                OFFSCREEN_WIDTH,
                OFFSCREEN_HEIGHT,
                Some(&base_rgba),
            )?;

            let used_gpu_direct_stock = app.is_gpu_direct_stock_active();
            let hl = app.highlight();

            Ok(GuiViewportCaptureAudit {
                scene,
                primary,
                toolpath_entry_count: hl.toolpaths.len(),
                has_sim_stock_source: hl.sim_stock_source.is_some(),
                used_gpu_direct_stock,
                has_sim_cutter_mesh: hl.sim_tool_mesh.is_some(),
                ..Default::default()
            })
        }
        ViewportCaptureScene::BoundariesKeepoutsReachAndMeasure => {
            // Capture active overlays first while reach, measure, boundary preview, and tab marker are set.
            let saved_tab = app.highlight().preview_tab_marker_wcs;
            let face_ids: Vec<chip_cad::FaceId> = app
                .effective_cad_doc_and_rev()
                .map(|(doc, _)| doc.faces.iter().map(|f| f.id).collect())
                .unwrap_or_default();

            // Baseline: part-only (no boundary preview, no reach heatmap, no measure, no tab marker).
            app.set_inspector_focus(InspectorFocus::Project);
            app.set_show_reach_heatmap(false);
            app.clear_measure_mode_headless();
            app.set_preview_tab_marker_headless(None);
            app.set_viewport_visibility_headless(
                Some(false),
                Some(false),
                Some(false),
                Some(false),
                Some(false),
            );
            let (base_rgba, _base_png) = app
                .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                .map_err(StepError::Execution)?;

            // Restore full overlay scene: boundary preview + keep-out + reach heatmap + measurement + tab marker.
            app.set_inspector_focus(InspectorFocus::Operation {
                setup_idx: 0,
                op_idx: 0,
            });
            app.set_operation_tab(OperationTab::Geometry);
            app.set_show_reach_heatmap(true);
            if face_ids.len() >= 2 {
                let _ = app
                    .activate_measure_face_pair_headless(face_ids[0], face_ids[face_ids.len() / 2]);
            }
            app.set_preview_tab_marker_headless(saved_tab);
            app.set_viewport_visibility_headless(
                Some(true),
                Some(true),
                Some(false),
                Some(false),
                Some(true),
            );
            let (full_rgba, full_png) = app
                .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                .map_err(StepError::Execution)?;
            let primary = analyze_offscreen_render_stats(
                &full_rgba,
                &full_png,
                OFFSCREEN_WIDTH,
                OFFSCREEN_HEIGHT,
                Some(&base_rgba),
            )?;

            let has_boundary_preview = app.highlight().boundary_preview.is_some();
            let has_keepout_regions = !app.project().avoid_regions.is_empty();
            let has_reach_analysis = app.highlight().reach_analysis.is_some();
            let has_measure_state = app.highlight().measure_state.is_some();
            let has_tab_marker = app.highlight().preview_tab_marker_wcs.is_some();

            // Secondary capture: Operation Heights Z-planes overlay (`emit_z_planes_visuals`).
            app.set_operation_tab(OperationTab::Heights);
            let (zp_rgba, zp_png) = app
                .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                .map_err(StepError::Execution)?;
            let secondary = analyze_offscreen_render_stats(
                &zp_rgba,
                &zp_png,
                OFFSCREEN_WIDTH,
                OFFSCREEN_HEIGHT,
                Some(&base_rgba),
            )?;

            Ok(GuiViewportCaptureAudit {
                scene,
                primary,
                secondary: Some(secondary),
                has_boundary_preview,
                has_keepout_regions,
                has_reach_analysis,
                has_measure_state,
                has_tab_marker,
                ..Default::default()
            })
        }
        ViewportCaptureScene::TransformWcsRotaryAndSketchGuides => {
            let sketch_idx = app.project().sketches.len().saturating_sub(1);

            // Unguided baseline: hide part gizmo, hide sketch, hide stock & fixtures.
            app.set_part_gizmo_mode_headless(false, PartGizmoMode::Translate);
            if !app.project().sketches.is_empty() {
                app.set_sketch_visibility_headless(sketch_idx, false)
                    .map_err(StepError::Execution)?;
            }
            app.set_viewport_visibility_headless(
                Some(false),
                Some(false),
                Some(false),
                Some(false),
                Some(false),
            );
            let (base_rgba, _base_png) = app
                .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                .map_err(StepError::Execution)?;

            // Guided primary capture: Part Transform Gizmo (Translate arrows) + WCS triad + rotary axis + 2D sketch.
            if !app.project().sketches.is_empty() {
                app.set_sketch_visibility_headless(sketch_idx, true)
                    .map_err(StepError::Execution)?;
            }
            app.set_viewport_visibility_headless(
                Some(true),
                Some(true),
                Some(false),
                Some(false),
                Some(false),
            );
            app.set_part_gizmo_mode_headless(true, PartGizmoMode::Translate);
            let (tr_rgba, tr_png) = app
                .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                .map_err(StepError::Execution)?;
            let primary = analyze_offscreen_render_stats(
                &tr_rgba,
                &tr_png,
                OFFSCREEN_WIDTH,
                OFFSCREEN_HEIGHT,
                Some(&base_rgba),
            )?;

            let has_part_transform_gizmo = app.highlight().part_transform_gizmo.is_some();
            let has_rotary_gizmo = app.highlight().rotary.is_some();
            let sketch_visual_count = app.highlight().sketch_visuals.len();

            // Guided secondary capture: Part Transform Gizmo (Rotate rings) exercising rotate-handle emission.
            app.set_part_gizmo_mode_headless(true, PartGizmoMode::Rotate);
            let (rot_rgba, rot_png) = app
                .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                .map_err(StepError::Execution)?;
            let secondary = analyze_offscreen_render_stats(
                &rot_rgba,
                &rot_png,
                OFFSCREEN_WIDTH,
                OFFSCREEN_HEIGHT,
                Some(&base_rgba),
            )?;

            Ok(GuiViewportCaptureAudit {
                scene,
                primary,
                secondary: Some(secondary),
                has_part_transform_gizmo,
                has_rotary_gizmo,
                sketch_visual_count,
                ..Default::default()
            })
        }
    }
}
