#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Subprocess smoke tests for `chipcutter mcp` (`stdio` clean-stdout framing & HTTP non-loopback
//! bearer-token rejection, Milestone 138).

use std::{
    io::Write,
    process::{Command, Stdio},
};

use serde_json::Value;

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
