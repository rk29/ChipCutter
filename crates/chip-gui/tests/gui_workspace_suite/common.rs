use std::{
    io::{Read as _, Write as _},
    net::{SocketAddr, TcpStream},
    time::Duration,
};

use chip_gui::app::ChipCutterApp;
use serde_json::Value;

pub const BANNED_UNICODE_GLYPHS: &[char] = &['☑', '☐', '▾', '▸', '↳', '✓'];

pub fn collect_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Rect)> {
    fn visit(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(ts) => {
                out.push((ts.galley.text().to_string(), ts.visual_bounding_rect()));
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    visit(s, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in shapes {
        visit(&cs.shape, &mut out);
    }
    out
}

pub fn assert_no_banned_glyphs(texts: &[(String, egui::Rect)], label: &str) {
    for (txt, _) in texts {
        for &ch in BANNED_UNICODE_GLYPHS {
            assert!(
                !txt.contains(ch),
                "{label}: found banned Unicode glyph '{ch}' (U+{:04X}) in rendered text {txt:?}",
                ch as u32
            );
        }
    }
}

pub fn click_at(pos: egui::Pos2) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

pub fn pump_frame(
    ctx: &egui::Context,
    size: egui::Vec2,
    time: f64,
    events: Vec<egui::Event>,
    run: impl FnMut(&mut egui::Ui),
) -> Vec<(String, egui::Rect)> {
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            time: Some(time),
            events,
            ..Default::default()
        },
        run,
    );
    out.textures_delta.clear();
    collect_texts(&out.shapes)
}

pub fn pump_status_bar(
    ctx: &egui::Context,
    app: &mut ChipCutterApp,
    time: f64,
    events: Vec<egui::Event>,
) -> (f32, Vec<(String, egui::Rect)>) {
    let mut central_bottom = 0.0_f32;
    let texts = pump_frame(ctx, egui::vec2(1280.0, 800.0), time, events, |ui| {
        app.draw_bottom_status_bar(ui);
        let resp = egui::CentralPanel::default().show(ui, |_ui| {});
        central_bottom = resp.response.rect.bottom();
    });
    (800.0 - central_bottom, texts)
}

pub fn assert_rects_stable(rects: &[egui::Rect], settle_idx: usize, label: &str) {
    let base = rects[settle_idx];
    for (idx, r) in rects.iter().enumerate().skip(settle_idx + 1) {
        let dw = (r.width() - base.width()).abs();
        let dh = (r.height() - base.height()).abs();
        assert!(
            dw <= 1.0 && dh <= 1.0,
            "{label} frame {idx} drifted by dw={dw:.2}, dh={dh:.2} ({:.1}x{:.1} vs {:.1}x{:.1})",
            r.width(),
            r.height(),
            base.width(),
            base.height()
        );
    }
}

pub fn assert_heights_stable(heights: &[f32], settle_idx: usize, label: &str) {
    let base = heights[settle_idx];
    for (idx, &h) in heights.iter().enumerate().skip(settle_idx + 1) {
        let dh = (h - base).abs();
        assert!(
            dh <= 1.0,
            "{label} frame {idx} height drifted by dh={dh:.2} ({h:.2} vs {base:.2})"
        );
    }
}

pub fn send_mcp_http(
    addr: SocketAddr,
    method: &str,
    host_header: &str,
    extra_headers: &[(&str, &str)],
    body: &str,
) -> (u16, String, String) {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
        .expect("connect to embedded GUI MCP HTTP server");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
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
    stream.write_all(req.as_bytes()).unwrap();
    stream.flush().unwrap();

    let mut raw = String::new();
    stream.read_to_string(&mut raw).unwrap();
    let (head, resp_body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    (status, head.to_string(), resp_body.to_string())
}

pub fn extract_mcp_session_id(head: &str) -> Option<String> {
    head.lines().find_map(|line| {
        let (k, v) = line.split_once(':')?;
        k.trim()
            .eq_ignore_ascii_case("mcp-session-id")
            .then(|| v.trim().to_string())
    })
}

pub fn mcp_init_agent(
    addr: SocketAddr,
    host: &str,
    auth_header: Option<&str>,
    id: i64,
    name: &str,
    version: &str,
) -> Option<String> {
    let body = serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "initialize",
        "params": {
            "protocolVersion": chip_mcp::MCP_PROTOCOL_VERSION,
            "clientInfo": { "name": name, "version": version }
        }
    })
    .to_string();
    let mut headers = vec![("Content-Type", "application/json")];
    if let Some(auth) = auth_header {
        headers.push(("Authorization", auth));
    }
    let (st, head, _) = send_mcp_http(addr, "POST", host, &headers, &body);
    assert_eq!(st, 200);
    extract_mcp_session_id(&head)
}

pub fn post_mcp_jsonrpc(
    addr: SocketAddr,
    session_id: Option<&str>,
    body: &Value,
) -> (Option<String>, Value) {
    let payload = serde_json::to_string(body).unwrap();
    let host = addr.to_string();
    let mut headers: Vec<(&str, &str)> = vec![
        ("Content-Type", "application/json"),
        ("Accept", "application/json, text/event-stream"),
    ];
    if let Some(sid) = session_id {
        headers.push(("Mcp-Session-Id", sid));
    }
    let (_, head, resp_body) = send_mcp_http(addr, "POST", &host, &headers, &payload);
    let out_sid = extract_mcp_session_id(&head).or_else(|| session_id.map(str::to_string));
    let trimmed = resp_body.trim();
    let json_str = if trimmed.starts_with("data:") || trimmed.contains("\ndata:") {
        trimmed
            .lines()
            .filter_map(|l| l.strip_prefix("data:"))
            .map(str::trim)
            .find(|s| !s.is_empty())
            .unwrap_or(trimmed)
    } else {
        trimmed
    };
    let parsed: Value = serde_json::from_str(json_str)
        .unwrap_or_else(|e| panic!("failed to parse MCP JSON response ({e}): {resp_body}"));
    (out_sid, parsed)
}
