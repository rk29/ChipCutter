//! Driver-agnostic MCP automation payload builders, output inspectors, and typed request/outcome
//! contracts shared by composable BDD steps.

use std::path::Path;

use serde_json::{Value, json};

use crate::registry::StepError;

/// Request parameters for verifying automated CAM project authoring, validation, simulation,
/// and G-code posting.
#[derive(Debug, Clone)]
pub struct McpWorkflowRequest {
    pub stock_x_mm: f64,
    pub stock_y_mm: f64,
    pub stock_z_mm: f64,
    pub pocket_width_mm: f64,
    pub pocket_height_mm: f64,
    pub pocket_depth_mm: f64,
}

/// Captured metrics for automated CAM build verification.
#[derive(Debug, Clone)]
pub struct McpWorkflowOutcome {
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

/// Captured metrics for live desktop GUI MCP session inspection and viewport PNG capture.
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

/// Builds the MCP tool-call sequence to author and save the randomized flat-plate CAM project.
pub(crate) fn build_authoring_tool_calls(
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
        (
            "project_save",
            json!({ "output_path": proj_path.display().to_string() }),
        ),
    ]
}

/// Builds the MCP tool-call sequence to open the saved project, validate, generate toolpaths,
/// and run stock simulation. Returns `(calls, validate_response_idx, simulate_response_idx)`.
pub(crate) fn build_verify_tool_calls(
    proj_path: &Path,
) -> (Vec<(&'static str, Value)>, usize, usize) {
    let calls = vec![
        (
            "project_open",
            json!({ "path": proj_path.display().to_string() }),
        ),
        (
            "validate",
            json!({ "generate": true, "physics": true, "strict_physics": true }),
        ),
        ("generate", json!({})),
        (
            "simulate",
            json!({ "engine": "heightmap", "backend": "cpu" }),
        ),
    ];
    (calls, 1, 3)
}

/// Builds the MCP tool-call sequence to open the saved project and build G-code into `out_dir`.
pub(crate) fn build_post_gcode_tool_calls(
    proj_path: &Path,
    out_dir: &Path,
) -> Vec<(&'static str, Value)> {
    vec![
        (
            "project_open",
            json!({ "path": proj_path.display().to_string() }),
        ),
        (
            "build_gcode",
            json!({ "output_dir": out_dir.display().to_string() }),
        ),
    ]
}

/// Counts posted `.nc`/`.ngc` files and checks whether `build_summary.json` exists in `out_dir`.
pub(crate) fn inspect_built_gcode_dir(out_dir: &Path) -> Result<(usize, bool), StepError> {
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
