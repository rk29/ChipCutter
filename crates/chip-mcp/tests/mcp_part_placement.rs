#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Integration tests for `p46-m1` MCP multi-model placement, arrangement, alignment, and pose
//! parity (`setup_arrange_parts`, `setup_align_parts`, `setup_set_model_pose`,
//! `setup_set_part_pose`).

use std::path::PathBuf;

use chip_fixtures::sample_multi_feature_bracket_step;
use chip_mcp::{HeadlessMcpBackend, HeadlessMcpConfig, McpDispatchOutcome, McpServer};
use serde_json::{Value, json};

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(tag: &str) -> Self {
        let dir = chip_project::create_private_temp_extract_dir(&format!("mcp_p46_{tag}"))
            .expect("create temp dir");
        Self(dir)
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn new_rw_server(cfg_dir: PathBuf) -> McpServer<HeadlessMcpBackend> {
    let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
        initial_project: None,
        config_dir: Some(cfg_dir),
        allow_write: true,
    })
    .expect("create rw headless mcp backend");
    let mut server = McpServer::new(backend);
    let _ = server.handle_request(
        serde_json::from_value(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": "2025-11-25" }
        }))
        .unwrap(),
    );
    server
}

fn call_tool(server: &mut McpServer<HeadlessMcpBackend>, name: &str, args: Value) -> (bool, Value) {
    let req = serde_json::from_value(json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": { "name": name, "arguments": args }
    }))
    .unwrap();
    match server.handle_request(req) {
        McpDispatchOutcome::Response(resp) => {
            let res = resp.result.expect("json-rpc ok result");
            let is_err = res["isError"].as_bool().unwrap_or(false);
            let txt = res["content"][0]["text"].as_str().unwrap_or("");
            let parsed =
                serde_json::from_str::<Value>(txt).unwrap_or_else(|_| json!({ "raw": txt }));
            (is_err, parsed)
        }
        other => panic!("unexpected dispatch outcome: {other:?}"),
    }
}

fn setup_two_part_project(dir: &std::path::Path) -> (McpServer<HeadlessMcpBackend>, PathBuf) {
    let step_text = sample_multi_feature_bracket_step(false).unwrap();
    let step1 = dir.join("part1.step");
    let step2 = dir.join("part2.step");
    std::fs::write(&step1, step_text.as_bytes()).unwrap();
    std::fs::write(&step2, step_text.as_bytes()).unwrap();

    let mut server = new_rw_server(dir.join("cfg"));
    let proj_path = dir.join("job.chip.toml");

    let (err, res_new) = call_tool(
        &mut server,
        "project_new",
        json!({
            "output_path": proj_path.to_string_lossy(),
            "name": "p46-mcp-test",
        }),
    );
    assert!(!err, "project_new failed: {res_new}");

    let (err, res_add1) = call_tool(
        &mut server,
        "project_models",
        json!({
            "action": "add",
            "path": step1.to_string_lossy(),
            "model_id": "model_1",
            "role": "part",
        }),
    );
    assert!(!err, "project_models add model_1 failed: {res_add1}");

    let (err, res_add) = call_tool(
        &mut server,
        "project_models",
        json!({
            "action": "add",
            "path": step2.to_string_lossy(),
            "model_id": "part_2",
            "role": "part",
        }),
    );
    assert!(!err, "project_models add failed: {res_add}");

    (server, proj_path)
}

#[test]
fn mcp_setup_arrange_and_align_parts_and_rejections() {
    let tmp = TempDirGuard::new("arrange_align");
    let (mut server, _proj) = setup_two_part_project(&tmp.0);

    // 1. Arrange linear_x with gap 12mm
    let (err, res) = call_tool(
        &mut server,
        "setup_arrange_parts",
        json!({
            "mode": "linear_x",
            "gap_mm": 12.0,
            "ground_z": "zero",
        }),
    );
    assert!(!err, "linear_x arrange failed: {res}");
    assert_eq!(res["row_count"], 1);
    let parts = res["arranged_parts"].as_array().unwrap();
    assert_eq!(parts.len(), 2);
    let p0_max_x = parts[0]["bounds_max_mm"][0].as_f64().unwrap();
    let p1_min_x = parts[1]["bounds_min_mm"][0].as_f64().unwrap();
    assert!((p1_min_x - (p0_max_x + 12.0)).abs() < 1e-4);

    // 1b. Arrange linear_y with gap 8mm
    let (err, res_y) = call_tool(
        &mut server,
        "setup_arrange_parts",
        json!({
            "mode": "linear_y",
            "gap_mm": 8.0,
            "ground_z": "zero",
        }),
    );
    assert!(!err, "linear_y arrange failed: {res_y}");
    assert_eq!(res_y["row_count"], 2);
    let parts_y = res_y["arranged_parts"].as_array().unwrap();
    let p0_max_y = parts_y[0]["bounds_max_mm"][1].as_f64().unwrap();
    let p1_min_y = parts_y[1]["bounds_min_mm"][1].as_f64().unwrap();
    assert!((p1_min_y - (p0_max_y + 8.0)).abs() < 1e-4);

    // 2. Arrange grid_xy wrapping to 2 rows
    let (err, res_grid) = call_tool(
        &mut server,
        "setup_arrange_parts",
        json!({
            "mode": "grid_xy",
            "gap_mm": 5.0,
            "max_row_width_mm": 30.0,
            "ground_z": "stock_bottom",
        }),
    );
    assert!(!err, "grid_xy arrange failed: {res_grid}");
    assert_eq!(res_grid["row_count"], 2);

    // 3. Align tops
    let (err, res_align) = call_tool(
        &mut server,
        "setup_align_parts",
        json!({
            "align": "tops",
            "parts": ["model_1", "part_2"],
            "reference_part": "model_1",
        }),
    );
    assert!(!err, "align_parts failed: {res_align}");
    let aligned = res_align["aligned_parts"].as_array().unwrap();
    assert_eq!(aligned.len(), 2);

    // 4. Reject negative gap
    let (err_gap, msg_gap) = call_tool(
        &mut server,
        "setup_arrange_parts",
        json!({ "mode": "linear_x", "gap_mm": -2.0 }),
    );
    assert!(err_gap, "negative gap must fail: {msg_gap}");

    // 5. Reject unknown part in align_parts
    let (err_unk, msg_unk) = call_tool(
        &mut server,
        "setup_align_parts",
        json!({ "align": "bottoms", "parts": ["does_not_exist"] }),
    );
    assert!(err_unk, "unknown part must fail: {msg_unk}");
}

#[test]
fn mcp_pose_parity_fields_on_model_and_part_pose() {
    let tmp = TempDirGuard::new("pose_parity");
    let (mut server, _proj) = setup_two_part_project(&tmp.0);

    // 1. setup_set_model_pose with center_xy + drop_z0
    let (err, res_mp) = call_tool(
        &mut server,
        "setup_set_model_pose",
        json!({
            "center_xy": true,
            "drop_z0": true,
        }),
    );
    assert!(!err, "setup_set_model_pose failed: {res_mp}");

    // Conflict between drop_z0 and align_top_z0 must fail
    let (err_conflict, _) = call_tool(
        &mut server,
        "setup_set_model_pose",
        json!({
            "drop_z0": true,
            "align_top_z0": true,
        }),
    );
    assert!(err_conflict);

    // 2. setup_set_part_pose with y_up_to_z_up, rot_axis + rot_angle_deg, lay_flat_face, drop_z0
    let (err, res_pp) = call_tool(
        &mut server,
        "setup_set_part_pose",
        json!({
            "part": "part_2",
            "y_up_to_z_up": true,
            "rot_axis": "z",
            "rot_angle_deg": 45.0,
            "lay_flat_face": "+z",
            "center_xy": true,
            "drop_z0": true,
        }),
    );
    assert!(!err, "setup_set_part_pose parity failed: {res_pp}");
    let min_z = res_pp["posed_aabb_min_mm"][2].as_f64().unwrap();
    assert!(min_z.abs() < 1e-4, "expected drop_z0 min_z=0, got {min_z}");

    // Unpaired rot_axis must fail
    let (err_unpaired, _) = call_tool(
        &mut server,
        "setup_set_part_pose",
        json!({
            "part": "part_2",
            "rot_axis": "x",
        }),
    );
    assert!(err_unpaired);
}

#[test]
fn mcp_align_parts_accepts_reference_alias_as_fallback() {
    let tmp = TempDirGuard::new("align_ref_alias");
    let (mut server, _proj) = setup_two_part_project(&tmp.0);

    // Move part_2 up by +15mm so it has a distinct bottom Z from model_1.
    let (err, _) = call_tool(
        &mut server,
        "setup_set_part_pose",
        json!({
            "part": "part_2",
            "translate_mm": [0.0, 0.0, 15.0],
        }),
    );
    assert!(!err);

    // Align bottoms using legacy/alias key "reference": "part_2".
    let (err, res_align) = call_tool(
        &mut server,
        "setup_align_parts",
        json!({
            "align": "bottoms",
            "parts": ["model_1", "part_2"],
            "reference": "part_2",
        }),
    );
    assert!(!err, "align_parts with reference alias failed: {res_align}");
    assert_eq!(res_align["reference_part_key"], "part_2");
    let aligned = res_align["aligned_parts"].as_array().unwrap();
    let z0 = aligned[0]["bounds_min_mm"][2].as_f64().unwrap();
    let z1 = aligned[1]["bounds_min_mm"][2].as_f64().unwrap();
    assert!(
        (z0 - z1).abs() < 1e-4,
        "aligned bottoms must match: {z0} vs {z1}"
    );
    assert!(
        z0 >= 14.0,
        "expected model_1 lifted to part_2's elevated bottom (~15mm), got {z0}"
    );
}
