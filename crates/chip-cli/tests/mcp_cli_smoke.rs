#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Subprocess smoke tests for `chipcutter mcp` (`stdio` clean-stdout framing & HTTP non-loopback
//! bearer-token rejection, Milestone 138).

use std::{
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
};

use serde_json::{Value, json};

struct ScopedTempDir(PathBuf);

impl ScopedTempDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "chip_cli_mcp_smoke_{tag}_{}_{}",
            std::process::id(),
            id
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
}

impl Drop for ScopedTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn chipcutter_mcp_stdio_emits_pure_jsonrpc_and_defaults_to_readonly() {
    let bin = env!("CARGO_BIN_EXE_chipcutter");
    let mut child = Command::new(bin)
        .args(["mcp", "--transport", "stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn chipcutter mcp");

    {
        let stdin = child.stdin.as_mut().expect("stdin handle");
        stdin
            .write_all(
                concat!(
                    "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-03-26\"}}\n",
                    "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
                    "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"project_new\",\"arguments\":{\"name\":\"Blocked\"}}}\n",
                    "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"materials_list\",\"arguments\":{}}}\n"
                )
                .as_bytes(),
            )
            .expect("write stdio messages");
    }

    let output = child.wait_with_output().expect("wait on chipcutter mcp");
    assert!(
        output.status.success(),
        "chipcutter mcp stdio exited {:?}, stderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8(output.stdout).expect("utf8 stdout");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines.len(),
        3,
        "expected exactly 3 JSON-RPC response lines on stdout (zero log leakage), got:\n{stdout}"
    );

    let r1: Value = serde_json::from_str(lines[0]).expect("valid JSON line 1");
    assert_eq!(r1["result"]["protocolVersion"], "2025-03-26");

    let r2: Value = serde_json::from_str(lines[1]).expect("valid JSON line 2");
    assert_eq!(r2["result"]["isError"], Value::Bool(true));
    assert!(
        r2["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("")
            .contains("--allow-write"),
        "expected --allow-write guidance in read-only error: {r2}"
    );

    let r3: Value = serde_json::from_str(lines[2]).expect("valid JSON line 3");
    assert!(r3["result"].get("isError").is_none());
}

#[test]
fn chipcutter_mcp_http_rejects_non_loopback_bind_without_token() {
    let bin = env!("CARGO_BIN_EXE_chipcutter");
    let output = Command::new(bin)
        .env_remove("CHIPCUTTER_MCP_TOKEN")
        .args([
            "mcp",
            "--transport",
            "http",
            "--host",
            "0.0.0.0",
            "--port",
            "0",
        ])
        .output()
        .expect("run chipcutter mcp http");

    assert!(
        !output.status.success(),
        "binding 0.0.0.0 without bearer token must fail"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("non-loopback") || stderr.contains("bearer token"),
        "expected clear security error on stderr, got: {stderr}"
    );
}

#[test]
fn chipcutter_mcp_stdio_allow_write_end_to_end_cam_workflow() {
    let tmp = ScopedTempDir::new("stdio_rw_e2e");
    let cfg_dir = tmp.0.join("cfg");
    std::fs::create_dir_all(&cfg_dir).unwrap();
    let proj_path = tmp.0.join("subproc_plate.chip.toml");
    let out_dir = tmp.0.join("gcode_out");

    let bin = env!("CARGO_BIN_EXE_chipcutter");
    let mut child = Command::new(bin)
        .args([
            "mcp",
            "--transport",
            "stdio",
            "--allow-write",
            "--config-dir",
            &cfg_dir.display().to_string(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn chipcutter mcp --allow-write");

    let msgs = [
        json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": "2025-03-26" }
        }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {
                "name": "project_new",
                "arguments": {
                    "name": "Subprocess MCP Plate",
                    "output_path": proj_path.display().to_string(),
                    "units": "mm",
                    "machine": "generic",
                    "material": "aluminum-6061-t6",
                    "pure_2d": true,
                    "stock_x": 100.0,
                    "stock_y": 60.0,
                    "stock_z": 6.0
                }
            }
        }),
        json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": {
                "name": "workholding_add",
                "arguments": { "kind": "spoilboard", "thickness_mm": 18.0, "allowed_overcut_mm": 0.5 }
            }
        }),
        json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": {
                "name": "sketch_manage",
                "arguments": { "action": "create", "id": "sk_1", "name": "Plate", "cut_depth_mm": 6.0 }
            }
        }),
        json!({
            "jsonrpc": "2.0", "id": 5, "method": "tools/call",
            "params": {
                "name": "sketch_manage",
                "arguments": {
                    "action": "add_rect",
                    "sketch": "sk_1",
                    "id": "e_pocket",
                    "x": 50.0,
                    "y": 30.0,
                    "width": 36.0,
                    "height": 20.0,
                    "corner_radius": 4.0
                }
            }
        }),
        json!({
            "jsonrpc": "2.0", "id": 6, "method": "tools/call",
            "params": {
                "name": "op_add",
                "arguments": {
                    "strategy": "pocket_2d",
                    "id": "op_pocket",
                    "name": "Subprocess Pocket",
                    "tool": "T1",
                    "preset": "auto",
                    "top": "stock_top",
                    "bottom": "stock_top-3",
                    "stepdown": "1.5",
                    "multiple_depths": true
                }
            }
        }),
        json!({
            "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": { "name": "op_select", "arguments": { "op": "op_pocket", "sketches": ["sk_1/entity/e_pocket"] } }
        }),
        json!({
            "jsonrpc": "2.0", "id": 8, "method": "tools/call",
            "params": { "name": "validate", "arguments": { "generate": true, "physics": true, "strict_physics": true } }
        }),
        json!({
            "jsonrpc": "2.0", "id": 9, "method": "tools/call",
            "params": { "name": "simulate", "arguments": { "engine": "heightmap", "backend": "cpu" } }
        }),
        json!({
            "jsonrpc": "2.0", "id": 10, "method": "tools/call",
            "params": { "name": "build_gcode", "arguments": { "output_dir": out_dir.display().to_string() } }
        }),
    ];

    {
        let stdin = child.stdin.as_mut().expect("stdin");
        for m in &msgs {
            writeln!(stdin, "{m}").expect("write jsonrpc line");
        }
    }

    let output = child.wait_with_output().expect("wait child");
    assert!(
        output.status.success(),
        "chipcutter mcp --allow-write failed ({:?}): {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8(output.stdout).expect("utf8 stdout");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 10, "expected 10 response lines:\n{stdout}");
    for (idx, line) in lines.iter().enumerate() {
        let parsed: Value = serde_json::from_str(line)
            .unwrap_or_else(|e| panic!("line {} invalid JSON: {e}; raw={line}", idx + 1));
        assert!(
            parsed["error"].is_null(),
            "RPC error at line {}: {parsed}",
            idx + 1
        );
        assert_ne!(
            parsed["result"]["isError"],
            Value::Bool(true),
            "tool error at line {}: {parsed}",
            idx + 1
        );
    }

    assert!(out_dir.join("build_summary.json").is_file());
}
