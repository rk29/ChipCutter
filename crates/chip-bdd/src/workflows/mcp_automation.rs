//! Driver-agnostic MCP automation workflows:
//! - Standalone read-only gate + write-enabled CAM project build (`run_mcp_project_build_workflow`)
//! - HTTP transport security (`0.0.0.0` bearer auth, `401`, `403`) & Undo
//!   (`run_mcp_security_and_undo`)
//! - Live embedded desktop GUI MCP session, camera/visibility, and PNG viewport capture
//!   (`run_gui_mcp_viewport_inspection`)

use std::path::Path;

use chip_gui::app::ChipCutterApp;
use serde_json::{Value, json};

use crate::{
    driver::{BddDriver, DriverMcpSecurityUndoOutcome, TempWorkspacePool, mcp_shared},
    registry::StepError,
};

/// Request parameters for verifying read-only default protection and write-enabled automated
/// CAM project authoring, validation, simulation, and G-code posting.
#[derive(Debug, Clone)]
pub struct McpWorkflowRequest {
    pub stock_x_mm: f64,
    pub stock_y_mm: f64,
    pub stock_z_mm: f64,
    pub pocket_width_mm: f64,
    pub pocket_height_mm: f64,
    pub pocket_depth_mm: f64,
}

/// Outcome of [`run_mcp_project_build_workflow`].
#[derive(Debug, Clone)]
pub struct McpWorkflowOutcome {
    pub readonly_allowed_reads: bool,
    pub readonly_blocked_writes: bool,
    pub readonly_guided_allow_write: bool,
    pub validation_passed: bool,
    pub simulation_passed: bool,
    pub critical_error_count: usize,
    pub gcode_file_count: usize,
    pub summary_file_exists: bool,
}

/// Request parameters for verifying MCP transport security (non-loopback mandatory bearer token,
/// `401` on missing/wrong token, `403` on cross-origin) and Undo state preservation.
#[derive(Debug, Clone)]
pub struct McpSecurityUndoRequest {
    pub bearer_token: String,
    pub authorized_op_name: String,
}

/// Request parameters for verifying live desktop GUI MCP session inspection, camera/visibility
/// controls, and offscreen PNG viewport preview capture.
#[derive(Debug, Clone)]
pub struct GuiMcpViewportRequest {
    pub camera_preset: String,
    pub orthographic: bool,
    pub show_rapids: bool,
    pub show_grid: bool,
    pub width: u32,
    pub height: u32,
}

/// Outcome of [`run_gui_mcp_viewport_inspection`].
#[derive(Debug, Clone)]
pub struct GuiMcpViewportOutcome {
    pub session_matches_project: bool,
    pub camera_applied: bool,
    pub visibility_applied: bool,
    pub png_valid_header: bool,
    pub captured_width: u32,
    pub captured_height: u32,
    pub has_nonzero_pixels: bool,
}

/// Executes Scenario 1: read-only default protection + full write-enabled automated CAM workflow
/// over `driver`'s native MCP transport.
pub(crate) fn run_mcp_project_build_workflow(
    driver: &mut dyn BddDriver,
    req: &McpWorkflowRequest,
) -> Result<McpWorkflowOutcome, StepError> {
    let mut pool = TempWorkspacePool::default();
    let dir = pool.alloc_dir("bdd_mcp_wf")?;
    let cfg_dir = dir.join("cfg");
    let out_dir = dir.join("gcode_out");
    let proj_path = dir.join("mcp_plate.chip.toml");
    std::fs::create_dir_all(&cfg_dir)
        .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;

    // 1. Standalone read-only default gate check
    let (readonly_allowed_reads, readonly_blocked_writes, readonly_guided_allow_write) =
        mcp_shared::check_standalone_readonly_gate(Some(cfg_dir.clone()))?;

    // 2. Execute full authoring -> validate -> generate -> simulate -> build_gcode -> project_save
    let mut calls = build_workflow_tool_calls(req, &proj_path);
    let val_idx = calls.len();
    calls.push((
        "validate",
        json!({ "generate": true, "physics": true, "strict_physics": true }),
    ));
    calls.push(("generate", json!({})));
    let sim_idx = calls.len();
    calls.push((
        "simulate",
        json!({ "engine": "heightmap", "backend": "cpu" }),
    ));
    calls.push((
        "build_gcode",
        json!({ "output_dir": out_dir.display().to_string() }),
    ));
    calls.push((
        "project_save",
        json!({ "output_path": proj_path.display().to_string() }),
    ));

    let responses = driver.run_mcp_tool_sequence(&cfg_dir, &calls, Some(&proj_path))?;
    let val_payload = responses
        .get(val_idx)
        .ok_or_else(|| StepError::Execution("missing validate MCP response".to_string()))?;
    let sim_payload = responses
        .get(sim_idx)
        .ok_or_else(|| StepError::Execution("missing simulate MCP response".to_string()))?;

    assemble_workflow_outcome(
        readonly_allowed_reads,
        readonly_blocked_writes,
        readonly_guided_allow_write,
        val_payload,
        sim_payload,
        &out_dir,
    )
}

/// Executes Scenario 2: MCP transport security (`0.0.0.0` token enforcement, `401`, `403`) & Undo.
pub(crate) fn run_mcp_security_and_undo(
    driver: &mut dyn BddDriver,
    req: &McpSecurityUndoRequest,
) -> Result<DriverMcpSecurityUndoOutcome, StepError> {
    driver.probe_mcp_security_and_undo(&req.bearer_token, &req.authorized_op_name)
}

/// Executes Scenario 3 (`@gui`): live embedded desktop GUI MCP session readout, camera/visibility
/// controls, and PNG viewport preview capture (`NotApplicableToDriver` on `Cli`).
pub(crate) fn run_gui_mcp_viewport_inspection(
    driver: &mut dyn BddDriver,
    req: &GuiMcpViewportRequest,
) -> Result<GuiMcpViewportOutcome, StepError> {
    driver.require_gui("gui_mcp_viewport_inspection")?;
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    mcp_shared::run_gui_mcp_viewport_inspection_on_app(&mut app, &ctx, req)
}

fn build_workflow_tool_calls(
    req: &McpWorkflowRequest,
    proj_path: &Path,
) -> Vec<(&'static str, Value)> {
    let cx = req.stock_x_mm * 0.5;
    let cy = req.stock_y_mm * 0.5;
    vec![
        (
            "project_new",
            json!({
                "name": "BDD Automated Plate",
                "output_path": proj_path.display().to_string(),
                "units": "mm",
                "machine": "generic",
                "material": "aluminum-6061-t6",
                "pure_2d": true,
                "stock_x": req.stock_x_mm,
                "stock_y": req.stock_y_mm,
                "stock_z": req.stock_z_mm
            }),
        ),
        (
            "workholding_add",
            json!({
                "kind": "spoilboard",
                "thickness_mm": 18.0,
                "allowed_overcut_mm": 0.5
            }),
        ),
        (
            "sketch_manage",
            json!({
                "action": "create",
                "id": "sk_auto",
                "name": "Automated Layout",
                "cut_depth_mm": req.stock_z_mm
            }),
        ),
        (
            "sketch_manage",
            json!({
                "action": "add_rect",
                "sketch": "sk_auto",
                "id": "r_pocket",
                "x": cx,
                "y": cy,
                "width": req.pocket_width_mm,
                "height": req.pocket_height_mm,
                "corner_radius": 4.0
            }),
        ),
        (
            "op_add",
            json!({
                "strategy": "pocket_2d",
                "id": "op_pocket",
                "name": "Automated Pocket",
                "tool": "T1",
                "preset": "auto",
                "top": "stock_top",
                "bottom": format!("stock_top-{:.3}", req.pocket_depth_mm),
                "stepdown": "1.5",
                "multiple_depths": true
            }),
        ),
        (
            "op_select",
            json!({
                "op": "op_pocket",
                "sketches": ["sk_auto/entity/r_pocket"]
            }),
        ),
    ]
}

fn inspect_built_gcode_dir(out_dir: &Path) -> Result<(usize, bool), StepError> {
    let summary_exists = out_dir.join("build_summary.json").is_file();
    let mut gcode_count = 0usize;
    let rd = std::fs::read_dir(out_dir)
        .map_err(|e| StepError::Execution(format!("read build_gcode dir: {e}")))?;
    for entry in rd.flatten() {
        if matches!(
            entry.path().extension().and_then(|s| s.to_str()),
            Some("nc" | "ngc")
        ) {
            gcode_count += 1;
        }
    }
    Ok((gcode_count, summary_exists))
}

fn assemble_workflow_outcome(
    readonly_allowed_reads: bool,
    readonly_blocked_writes: bool,
    readonly_guided_allow_write: bool,
    val_payload: &Value,
    sim_payload: &Value,
    out_dir: &Path,
) -> Result<McpWorkflowOutcome, StepError> {
    let validation_passed = val_payload["passed"].as_bool().unwrap_or(false);
    let simulation_passed = sim_payload["passed"].as_bool().unwrap_or(false);
    let critical_error_count = sim_payload["setups"][0]["critical_error_count"]
        .as_u64()
        .unwrap_or(u64::MAX) as usize;
    let (gcode_file_count, summary_file_exists) = inspect_built_gcode_dir(out_dir)?;
    Ok(McpWorkflowOutcome {
        readonly_allowed_reads,
        readonly_blocked_writes,
        readonly_guided_allow_write,
        validation_passed,
        simulation_passed,
        critical_error_count,
        gcode_file_count,
        summary_file_exists,
    })
}
