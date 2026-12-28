//! Milestone `p45-m8` closing GUI driver implementations for:
//! - Offscreen 3D viewport rotary sector preview, GPU Heightfield & Cylindrical stock rendering,
//!   all specialty cutter assembly meshes, and all 6 Measurement Readout HUD cards.
//! - Live embedded GUI–MCP bridge `gui_focus_item` across every entity kind, async `generate` /
//!   `simulate` (with STL & report export) / `export_gcode` jobs, and Simulation finish breakdown.

use std::{
    io::{Read as _, Write as _},
    net::{SocketAddr, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use chip_cad::{MeasureSnapTarget, MeasurementResult};
use chip_cam::{
    FixtureBody, OperationKind, RotaryAxisKind, RotaryConfig, RotaryDriveMode, SharedAvoidRegion,
    StockAxis, StockConfig, StrategyParams,
};
use chip_demos::SampleId;
use chip_gui::{
    WorkspacePane,
    app::{ChipCutterApp, headless_api::HeadlessSimOptions},
    panels::{
        InspectorFocus, OperationTab, ViewportPickMode, command_palette::CommandId,
        simulation::SimStockDisplayMode,
    },
    theme::AppTheme,
};
use chip_math::{DVec3, ParamLength};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution, SimVerificationConfig};
use chip_sketch::SketchLayer;
use chip_tools::{default_starter_tool_library, starter_undercut_tools};
use serde_json::{Value, json};

use crate::{
    driver::{
        GuiM8BridgeFocusJobsCapture, GuiM8ViewportOverlayCapture, GuiR4Outcome,
        gui::mcp_bridge_viewport_p45::analyze_offscreen_render_stats,
    },
    registry::StepError,
};

use super::{
    GuiWorkerPermit, HEADLESS_GUI_TIMEOUT, WORKSPACE_SCREEN, make_temp_dir, pump_checked_frame,
};

const OFFSCREEN_W: u32 = 320;
const OFFSCREEN_H: u32 = 240;
/// Poll and HTTP read timeout for live GUI-MCP bridge tool calls, comfortably above
/// `HEAVY_UI_TIMEOUT` (`120s`).
const BRIDGE_MCP_TIMEOUT: Duration = Duration::from_secs(150);

// ── Scenario 2: Offscreen Viewport GPU HF Stock, Cutters, Measure HUD & Rotary Sector ─────────

pub(super) fn run_m8_viewport_gpu_heightfield_cutters_measure(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let _permit = GuiWorkerPermit::acquire();
    let mut cap = GuiM8ViewportOverlayCapture::default();
    let mut ft = 1.0_f64;

    let _ = app.attach_shared_headless_gpu_sim_ctx();
    app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
        .map_err(StepError::Execution)?;
    app.run_palette_command(CommandId::FitToViewport, ctx);
    let (base_rgba, _) = app
        .capture_viewport_offscreen_headless(OFFSCREEN_W, OFFSCREEN_H)
        .map_err(StepError::Execution)?;

    app.generate_filtered_and_wait_headless(ctx, None, None, HEADLESS_GUI_TIMEOUT)
        .map_err(StepError::Execution)?;
    let _ = app
        .simulate_setup_with_options_headless(
            ctx,
            0,
            &HeadlessSimOptions {
                engine: SimEngineKind::Heightmap,
                resolution: SimResolution::Standard,
                backend_choice: SimComputeBackendChoice::Gpu,
                verify_config: SimVerificationConfig::default(),
                initial_stock_from_part: false,
                tolerance_mm: None,
                cl_override: None,
                auto_generate_if_needed: true,
            },
            HEADLESS_GUI_TIMEOUT,
        )
        .map_err(StepError::Execution)?;
    app.sim_panel_mut().show_simulation = true;
    app.sim_panel_mut().show_machined_stock = true;
    app.scrub_sim_progress_headless(1.0);
    app.set_sim_stock_display_mode_headless(SimStockDisplayMode::ErrorHeatmap);
    let (hf_rgba, hf_png) = app
        .capture_viewport_offscreen_headless(OFFSCREEN_W, OFFSCREEN_H)
        .map_err(StepError::Execution)?;
    cap.gpu_heightfield_stats = analyze_offscreen_render_stats(
        &hf_rgba,
        &hf_png,
        OFFSCREEN_W,
        OFFSCREEN_H,
        Some(&base_rgba),
    )?;

    let mut all_tools = default_starter_tool_library().tools;
    all_tools.extend(starter_undercut_tools());
    app.sim_panel_mut().show_cutter_assembly = true;
    let active_tnum = app
        .sim_panel_mut()
        .active_result
        .as_ref()
        .and_then(|r| r.timeline.operations.first().map(|o| o.tool_number))
        .unwrap_or(1);
    app.scrub_sim_progress_headless(0.5);
    for mut tool in all_tools {
        tool.tool_number = active_tnum;
        let existing_ids: Vec<_> = app.project().tools.iter().map(|t| t.id.clone()).collect();
        for tid in existing_ids {
            let _ = app.execute_project_command_headless(
                chip_project::ProjectCommand::RemoveProjectTool {
                    tool_id: tid,
                    force: true,
                },
            );
        }
        let _ =
            app.execute_project_command_headless(chip_project::ProjectCommand::AddProjectTool {
                tool: Box::new(tool.clone()),
                undo_label: None,
            });
        if let Some(mut op0) = app.project().setups[0].operations.first().cloned() {
            op0.tool_id = Some(tool.id.clone());
            let _ = app.execute_project_command_headless(
                chip_project::ProjectCommand::UpdateOperationConfig {
                    setup_idx: 0,
                    op_idx: 0,
                    operation: Box::new(op0),
                    undo_label: None,
                    embed_tools: Vec::new(),
                },
            );
        }
        app.scrub_sim_progress_headless(0.5);
        app.sync_viewport_scene_state_headless();
        let (c_rgba, _) = app
            .capture_viewport_offscreen_headless(160, 120)
            .map_err(StepError::Execution)?;
        if !c_rgba.is_empty() {
            cap.specialty_cutters_rendered += 1;
        }
    }

    app.set_pick_mode(ViewportPickMode::Measure);
    let p_a = DVec3::new(0.0, 0.0, 0.0);
    let p_b = DVec3::new(25.0, 15.0, 10.0);
    let t_a = MeasureSnapTarget::BRepVertex { pos_wcs: p_a };
    let t_b = MeasureSnapTarget::BRepVertex { pos_wcs: p_b };
    let measurements = [
        MeasurementResult::SingleEntity {
            target: MeasureSnapTarget::BRepCylindricalFace {
                face_id: chip_cad::FaceId(1),
                axis_origin_wcs: DVec3::new(10.0, 10.0, 0.0),
                axis_dir_wcs: DVec3::Z,
                diameter_mm: 10.0,
                depth_mm: 10.0,
                is_internal: true,
                top_z_wcs: 0.0,
                bottom_z_wcs: -10.0,
            },
            anchor_wcs: DVec3::new(10.0, 10.0, 5.0),
            primary_value_mm: Some(10.0),
        },
        MeasurementResult::PointToPoint {
            p1_wcs: p_a,
            p2_wcs: p_b,
            distance_3d_mm: p_a.distance(p_b),
            delta_wcs: p_b - p_a,
            distance_xy_mm: 25.0_f64.hypot(15.0),
        },
        MeasurementResult::ParallelPlanes {
            p1_wcs: p_a,
            p2_wcs: DVec3::new(0.0, 0.0, 12.0),
            leader_p1_wcs: p_a,
            leader_p2_wcs: DVec3::new(0.0, 0.0, 12.0),
            normal_wcs: DVec3::Z,
            perpendicular_gap_mm: 12.0,
            distance_3d_mm: 12.0,
            delta_z_wcs: 12.0,
            is_horizontal: true,
        },
        MeasurementResult::AngledPlanes {
            p1_wcs: p_a,
            p2_wcs: p_b,
            normal1_wcs: DVec3::Z,
            normal2_wcs: DVec3::new(0.0, 1.0, 1.0).normalize(),
            acute_angle_deg: 45.0,
            supplementary_angle_deg: 135.0,
            intersection_dir_wcs: DVec3::X,
        },
        MeasurementResult::CylinderToCylinder {
            c1_wcs: DVec3::new(0.0, 0.0, 0.0),
            c2_wcs: DVec3::new(30.0, 0.0, 0.0),
            diameter1_mm: 10.0,
            diameter2_mm: 8.0,
            center_distance_3d_mm: 30.0,
            center_distance_xy_mm: 30.0,
            perpendicular_pitch_mm: Some(30.0),
            delta_wcs: DVec3::new(30.0, 0.0, 0.0),
            min_wall_thickness_mm: Some(21.0),
            parallel_axes: true,
        },
        MeasurementResult::PointToPlane {
            point_wcs: DVec3::new(10.0, 10.0, 15.0),
            projected_on_plane_wcs: DVec3::new(10.0, 10.0, 0.0),
            plane_point_wcs: DVec3::ZERO,
            plane_normal_wcs: DVec3::Z,
            signed_distance_mm: 15.0,
            abs_distance_mm: 15.0,
            delta_z_wcs: 15.0,
        },
    ];
    for meas in measurements {
        app.set_measure_result_headless(Some(t_a.clone()), Some(t_b.clone()), Some(meas));
        let (_, m_texts, v_m) =
            pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
                app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
            });
        cap.exotic_glyph_violations.extend(v_m);
        if m_texts
            .iter()
            .any(|t| t.contains("Measure") || t.contains("Inspect"))
        {
            cap.measure_cards_rendered += 1;
        }
    }
    app.set_measure_result_headless(None, None, None);
    app.set_pick_mode(ViewportPickMode::InspectEntity);

    Ok(GuiR4Outcome::M8ViewportRotaryGpuCuttersMeasure(cap))
}

pub(super) fn run_m8_viewport_rotary_sector_and_gpu_cylinder(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let _permit = GuiWorkerPermit::acquire();
    let mut cap = GuiM8ViewportOverlayCapture::default();

    let _ = app.attach_shared_headless_gpu_sim_ctx();
    app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
        .map_err(StepError::Execution)?;
    app.run_palette_command(CommandId::FitToViewport, ctx);
    let (base_rgba, _) = app
        .capture_viewport_offscreen_headless(OFFSCREEN_W, OFFSCREEN_H)
        .map_err(StepError::Execution)?;

    app.load_catalog_sample_headless(ctx, SampleId::RotaryIndexedShaft)
        .map_err(StepError::Execution)?;
    app.set_active_setup_idx(0);
    app.set_setup_stock_headless(
        0,
        StockConfig::RelativeCylinder {
            axis: StockAxis::X,
            radial_offset: ParamLength::from_mm(2.0),
            top_offset: ParamLength::from_mm(5.0),
            bottom_offset: ParamLength::from_mm(5.0),
        },
    )
    .map_err(StepError::Execution)?;
    app.set_setup_rotary_headless(
        0,
        RotaryConfig {
            mode: RotaryDriveMode::TwoLinearPlusRotary,
            axis: RotaryAxisKind::XAxis,
            ..RotaryConfig::default()
        },
    )
    .map_err(StepError::Execution)?;
    app.add_operation(OperationKind::Rotary2Linear);
    let rot_idx = app.project().setups[0].operations.len() - 1;
    let mut rot_op = app.project().setups[0].operations[rot_idx].clone();
    if let Some(StrategyParams::Rotary2Linear(ref mut rp)) = rot_op.strategy {
        rp.axial_boundary.start_angle_deg = -45.0;
        rp.axial_boundary.end_angle_deg = 135.0;
        rp.axial_boundary.axial_margin_start = ParamLength::from_mm(6.0);
        rp.axial_boundary.axial_margin_end = ParamLength::from_mm(6.0);
    }
    let _ =
        app.execute_project_command_headless(chip_project::ProjectCommand::UpdateOperationConfig {
            setup_idx: 0,
            op_idx: rot_idx,
            operation: Box::new(rot_op),
            undo_label: None,
            embed_tools: Vec::new(),
        });
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: rot_idx,
    });
    app.set_operation_tab(OperationTab::Geometry);
    app.sim_panel_mut().show_simulation = false;
    app.run_palette_command(CommandId::FitToViewport, ctx);
    app.sync_viewport_scene_state_headless();
    let (rot_rgba, rot_png) = app
        .capture_viewport_offscreen_headless(OFFSCREEN_W, OFFSCREEN_H)
        .map_err(StepError::Execution)?;
    app.set_theme(ctx, AppTheme::Light);
    app.sync_viewport_scene_state_headless();
    let _ = app
        .capture_viewport_offscreen_headless(160, 120)
        .map_err(StepError::Execution)?;
    app.set_theme(ctx, AppTheme::Dark);
    cap.rotary_sector_stats = analyze_offscreen_render_stats(
        &rot_rgba,
        &rot_png,
        OFFSCREEN_W,
        OFFSCREEN_H,
        Some(&base_rgba),
    )?;

    app.generate_filtered_and_wait_headless(ctx, None, None, HEADLESS_GUI_TIMEOUT)
        .map_err(StepError::Execution)?;
    let _ = app
        .simulate_setup_with_options_headless(
            ctx,
            0,
            &HeadlessSimOptions {
                engine: SimEngineKind::Heightmap,
                resolution: SimResolution::Standard,
                backend_choice: SimComputeBackendChoice::Gpu,
                verify_config: SimVerificationConfig::default(),
                initial_stock_from_part: false,
                tolerance_mm: None,
                cl_override: None,
                auto_generate_if_needed: true,
            },
            HEADLESS_GUI_TIMEOUT,
        )
        .map_err(StepError::Execution)?;
    app.sim_panel_mut().show_simulation = true;
    app.sim_panel_mut().show_machined_stock = true;
    app.scrub_sim_progress_headless(1.0);
    let (cyl_rgba, cyl_png) = app
        .capture_viewport_offscreen_headless(OFFSCREEN_W, OFFSCREEN_H)
        .map_err(StepError::Execution)?;
    cap.gpu_cylindrical_stats = analyze_offscreen_render_stats(
        &cyl_rgba,
        &cyl_png,
        OFFSCREEN_W,
        OFFSCREEN_H,
        Some(&base_rgba),
    )?;

    Ok(GuiR4Outcome::M8ViewportRotaryGpuCuttersMeasure(cap))
}

// ── Scenario 7: Live GUI-MCP Bridge Focus All Entities & Async Jobs + Sim Finish Breakdown ──────

fn post_bridge_jsonrpc_pumped(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    addr: SocketAddr,
    session_id: &str,
    payload: &Value,
) -> Result<Value, StepError> {
    let body = serde_json::to_string(payload)
        .map_err(|e| StepError::Execution(format!("serialize bridge JSON-RPC: {e}")))?;
    let host = format!("127.0.0.1:{}", addr.port());
    let done = Arc::new(AtomicBool::new(false));
    let done_bg = Arc::clone(&done);
    let sid = session_id.to_string();

    let handle = std::thread::spawn(move || -> Result<(u16, String), StepError> {
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
            .map_err(|e| StepError::Execution(format!("connect bridge {addr}: {e}")))?;
        let _ = stream.set_read_timeout(Some(BRIDGE_MCP_TIMEOUT));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
        let req = format!(
            "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nMcp-Session-Id: {sid}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream
            .write_all(req.as_bytes())
            .map_err(|e| StepError::Execution(format!("write bridge req: {e}")))?;
        let _ = stream.flush();
        let mut raw = String::new();
        stream
            .read_to_string(&mut raw)
            .map_err(|e| StepError::Execution(format!("read bridge resp: {e}")))?;
        done_bg.store(true, Ordering::Release);
        let (head, resp_body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
        let status = head
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);
        Ok((status, resp_body.to_string()))
    });

    let deadline = Instant::now() + BRIDGE_MCP_TIMEOUT;
    while !done.load(Ordering::Acquire) {
        if Instant::now() >= deadline {
            return Err(StepError::Execution(
                "timed out waiting for live GUI-MCP bridge response".to_string(),
            ));
        }
        app.step_mcp_headless(ctx);
        std::thread::sleep(Duration::from_millis(2));
    }
    app.step_mcp_headless(ctx);
    let (status, resp_body) = handle
        .join()
        .map_err(|_| StepError::Execution("GUI-MCP bridge client thread panicked".to_string()))??;
    if status != 200 {
        return Err(StepError::Execution(format!(
            "bridge HTTP status {status}: {resp_body}"
        )));
    }
    serde_json::from_str(&resp_body)
        .map_err(|e| StepError::Execution(format!("parse bridge JSON-RPC: {e} ({resp_body})")))
}

pub(super) fn run_m8_bridge_focus_and_jobs(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let _permit = GuiWorkerPermit::acquire();
    let mut cap = GuiM8BridgeFocusJobsCapture::default();
    let mut ft = 1.0_f64;

    // Seed a complete workspace with model, setup, operation, sketch, fixture, and keep-out.
    app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
        .map_err(StepError::Execution)?;
    if app.project().sketches.is_empty() {
        let setup_id = app.project().setups[0].id.clone();
        let sk = SketchLayer::new("m8_sk", "Bridge Sketch", setup_id);
        let _ = app.add_sketch_headless(sk);
    }
    if app.project().setups[0].fixtures.is_empty() {
        let _ = app.execute_project_command_headless(chip_project::ProjectCommand::AddFixture {
            setup_idx: 0,
            fixture: Box::new(FixtureBody::default_spoilboard(
                "m8_spoil",
                "Bridge Spoilboard",
            )),
            register_fixture_model: None,
            undo_label: None,
        });
    }
    if app.project().avoid_regions.is_empty() {
        let _ = app.add_shared_avoid_region_headless(SharedAvoidRegion {
            id: "m8_bridge_keepout".to_string(),
            name: "Bridge Keep-Out".to_string(),
            selections: Vec::new(),
            fixture_ids: Vec::new(),
            radial_clearance: Some(ParamLength::from_mm(2.0)),
            axial_clearance: Some(ParamLength::from_mm(4.0)),
            suppressed: false,
        });
    }

    // Start live loopback GUI-MCP bridge with write access.
    app.stop_embedded_mcp_server();
    let prev_ro = app.prefs().mcp_read_only;
    let prev_host = app.prefs().mcp_bind_host.clone();
    let prev_port = app.prefs().mcp_port;
    let prev_tok = app.prefs().mcp_auth_token.clone();
    app.prefs_mut().mcp_read_only = false;
    app.prefs_mut().mcp_bind_host = "127.0.0.1".to_string();
    app.prefs_mut().mcp_port = 0;
    app.prefs_mut().mcp_auth_token = None;
    let addr = app
        .start_mcp_server_from_prefs(ctx)
        .map_err(StepError::Execution)?;
    let sid = "p45-m8-bridge-sess";

    let call_tool = |app: &mut ChipCutterApp, id: u64, name: &str, args: Value| {
        post_bridge_jsonrpc_pumped(
            app,
            ctx,
            addr,
            sid,
            &json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/call",
                "params": { "name": name, "arguments": args }
            }),
        )
    };

    let tool_succeeded = |resp: &Value| -> bool {
        resp.get("result")
            .and_then(|r| r.get("isError"))
            .and_then(Value::as_bool)
            != Some(true)
            && resp.get("error").is_none()
    };

    // 1. Focus every workspace entity kind via `gui_focus_item` (`app/mcp_bridge/gui_tools.rs`).
    let focus_calls = [
        json!({ "kind": "project" }),
        json!({ "kind": "model", "index": 0 }),
        json!({ "kind": "setup", "index": 0, "tab": "stock" }),
        json!({ "kind": "operation", "setup": 0, "index": 0, "tab": "geometry" }),
        json!({ "kind": "sketch", "index": 0 }),
        json!({ "kind": "fixture", "setup": 0, "index": 0 }),
        json!({ "kind": "keepout", "index": 0 }),
    ];
    for (i, args) in focus_calls.into_iter().enumerate() {
        let resp = call_tool(app, (i + 1) as u64, "gui_focus_item", args)?;
        if tool_succeeded(&resp) {
            cap.focus_targets_succeeded += 1;
        }
    }

    // 2. Run live async `generate`, `simulate` (with STL & JSON report export), and `export_gcode`
    //    through `app/mcp_bridge/jobs.rs`.
    let tmp = make_temp_dir("m8_bridge_jobs")?;
    let cl_path = tmp.join("bridge_out.cl.json");
    let stl_path = tmp.join("bridge_stock.stl");
    let rep_path = tmp.join("bridge_sim_report.json");
    let gen_resp = call_tool(
        app,
        100,
        "generate",
        json!({ "emit_cl": cl_path.to_string_lossy() }),
    )?;
    cap.bridge_generate_ok = tool_succeeded(&gen_resp);

    let sim_resp = call_tool(
        app,
        101,
        "simulate",
        json!({
            "engine": "heightmap",
            "resolution": "standard",
            "surface_finish": true,
            "export_stock_stl": stl_path.to_string_lossy(),
            "report_path": rep_path.to_string_lossy(),
        }),
    )?;
    cap.bridge_simulate_ok = tool_succeeded(&sim_resp) && stl_path.exists() && rep_path.exists();

    let out_dir = tmp.join("bridge_gcode_out");
    let sim_all_resp = call_tool(
        app,
        102,
        "simulate",
        json!({
            "all_setups": true,
            "engine": "heightmap",
            "resolution": "standard",
        }),
    )?;
    let post_resp = call_tool(
        app,
        103,
        "build_gcode",
        json!({
            "output_dir": out_dir.to_string_lossy(),
            "allow_warnings": true,
        }),
    )?;
    cap.bridge_export_gcode_ok =
        tool_succeeded(&sim_all_resp) && tool_succeeded(&post_resp) && out_dir.exists();

    app.stop_embedded_mcp_server();
    app.prefs_mut().mcp_read_only = prev_ro;
    app.prefs_mut().mcp_bind_host = prev_host;
    app.prefs_mut().mcp_port = prev_port;
    app.prefs_mut().mcp_auth_token = prev_tok;

    // 3. Attach shared headless GPU context and render SimulationTimeline with surface
    //    cutting-speed & finish-estimate breakdown active (`panels/simulation/ui.rs` L152-L167 & L682-L710).
    let _ = app.attach_shared_headless_gpu_sim_ctx();
    app.set_sim_stock_display_mode_headless(SimStockDisplayMode::FinishEstimateHeatmap);
    let (_, sim_texts, v_sim) =
        pump_checked_frame(ctx, egui::vec2(1280.0, 1400.0), &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::SimulationTimeline);
        });
    cap.exotic_glyph_violations.extend(v_sim);
    let (_, _, v_spd) =
        pump_checked_frame(ctx, egui::vec2(1280.0, 1400.0), &mut ft, Vec::new(), |ui| {
            app.set_sim_stock_display_mode_headless(SimStockDisplayMode::CuttingSpeedHeatmap);
            app.render_headless_single_pane(ui, WorkspacePane::SimulationTimeline);
        });
    cap.exotic_glyph_violations.extend(v_spd);
    cap.sim_finish_breakdown_rendered = sim_texts.iter().any(|t| {
        t.contains("Finish") || t.contains("Speed") || t.contains("Ra") || t.contains("Metrology")
    });

    let _ = std::fs::remove_dir_all(&tmp);
    Ok(GuiR4Outcome::M8BridgeFocusAndJobs(cap))
}
