//! Bounded, lock-isolated live MCP client session registry for Streamable HTTP transport.
//!
//! Architecture & security invariants:
//! - Strictly isolated from `Arc<Mutex<McpServer<B>>>`: held only for microsecond-scale map
//!   reads/writes and NEVER held across `McpServer::handle_request` or GUI channel round-trips.
//! - Zero credential storage: neither [`McpSessionInfo`] nor [`McpSessionsSnapshot`] ever stores
//!   or exposes HTTP bearer tokens.
//! - Strictly sanitized printable-ASCII metadata (`0x20..=0x7E`, capped at 64 chars) so untrusted
//!   `clientInfo` strings can never inject control codes, bidi overrides, or tofu glyphs into UI
//!   surfaces.
//! - Hard capacity bound (`MAX_TRACKED_SESSIONS = 32`) with deterministic expired-first, then
//!   least-recently-active eviction.

use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use crate::{
    protocol::{
        MAX_SANITIZED_CLIENT_LABEL_CHARS, sanitize_client_label, sanitize_client_version,
        sanitize_tool_label,
    },
    security::generate_bearer_token,
};

pub use crate::security::DEFAULT_SESSION_IDLE_TTL_SECS;

/// Hard cap on simultaneously tracked MCP HTTP client sessions.
pub const MAX_TRACKED_SESSIONS: usize = 32;

/// Hard cap on remembered idle-expired session identities for seamless revival.
pub const MAX_REMEMBERED_CLIENTS: usize = 64;

/// Token-free metadata describing a single active MCP client session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpSessionInfo {
    /// Server-minted opaque `Mcp-Session-Id` value (`chipmcp-<24 hex>`). Never a bearer token.
    pub session_id: String,
    /// Strictly sanitized printable-ASCII client name (`"MCP Agent"` fallback when omitted/empty).
    pub client_name: String,
    /// Strictly sanitized printable-ASCII client version when supplied.
    pub client_version: Option<String>,
    /// Monotonic timestamp when this session completed `initialize`.
    pub connected_at: Instant,
    /// Monotonic timestamp of this session's most recent activity.
    pub last_activity_at: Instant,
    /// Total JSON-RPC requests/notifications observed for this session.
    pub request_count: u64,
    /// Total `tools/call` invocations observed for this session.
    pub tool_call_count: u64,
    /// Sanitized name of the currently executing MCP tool (cleared via RAII on completion).
    pub in_flight_tool: Option<String>,
}

impl McpSessionInfo {
    /// Returns elapsed duration since this session connected.
    #[must_use]
    pub fn connected_duration(&self) -> Duration {
        self.connected_at.elapsed()
    }

    /// Returns elapsed duration since this session's most recent activity.
    #[must_use]
    pub fn idle_duration(&self) -> Duration {
        self.last_activity_at.elapsed()
    }

    /// Formats sanitized client name with optional version suffix (plain ASCII).
    #[must_use]
    pub fn display_name_with_version(&self) -> String {
        match &self.client_version {
            Some(ver) => format!("{} {ver}", self.client_name),
            None => self.client_name.clone(),
        }
    }
}

/// Owned, token-free snapshot of active MCP client sessions for non-blocking UI/telemetry polling.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpSessionsSnapshot {
    /// Number of currently active (non-expired) tracked MCP client sessions.
    pub active_count: usize,
    /// Active sessions sorted deterministically (most recently active first).
    pub sessions: Vec<McpSessionInfo>,
    /// Minimum remaining duration until the next idle session expires (`None` when `active_count == 0`).
    pub next_expiry_in: Option<Duration>,
    /// Counter of valid stateless `POST /mcp` requests received without a tracked `Mcp-Session-Id`.
    pub stateless_request_count: u64,
}

/// Outcome of [`McpSessionRegistry::touch_or_attach_request_at`] for a non-`initialize`
/// `POST /mcp` request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionAttachOutcome {
    /// Effective tracked session ID associated with the request (`None` when intentionally left
    /// stateless, such as a stateless `ping` probe).
    pub session_id: Option<String>,
    /// `true` when this request revived an idle-expired session or auto-attached a new session.
    pub newly_attached: bool,
}

/// Bounded in-memory registry of live Streamable HTTP MCP client sessions.
#[derive(Debug)]
pub struct McpSessionRegistry {
    sessions: BTreeMap<String, McpSessionInfo>,
    remembered_clients: BTreeMap<String, (String, Option<String>)>,
    idle_ttl: Duration,
    stateless_request_count: u64,
}

impl McpSessionRegistry {
    /// Creates a new empty session registry with the given idle expiry TTL.
    #[must_use]
    pub fn new(idle_ttl: Duration) -> Self {
        let clamped_ttl = if idle_ttl.is_zero() {
            Duration::from_secs(DEFAULT_SESSION_IDLE_TTL_SECS)
        } else {
            idle_ttl
        };
        Self {
            sessions: BTreeMap::new(),
            remembered_clients: BTreeMap::new(),
            idle_ttl: clamped_ttl,
            stateless_request_count: 0,
        }
    }

    /// Returns the configured idle session TTL.
    #[must_use]
    pub const fn idle_ttl(&self) -> Duration {
        self.idle_ttl
    }

    /// Removes all sessions that have no in-flight tool and have been idle for at least `idle_ttl`,
    /// remembering their `(client_name, client_version)` in a bounded cache (`MAX_REMEMBERED_CLIENTS`)
    /// so returning clients revive seamlessly with their original identity.
    ///
    /// Returns the number of expired sessions removed.
    pub fn prune_expired_at(&mut self, now: Instant) -> usize {
        let ttl = self.idle_ttl;
        let expired_ids: Vec<String> = self
            .sessions
            .iter()
            .filter(|(_, s)| {
                s.in_flight_tool.is_none()
                    && now.saturating_duration_since(s.last_activity_at) >= ttl
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in &expired_ids {
            if let Some(removed) = self.sessions.remove(id) {
                self.remember_client(
                    removed.session_id,
                    removed.client_name,
                    removed.client_version,
                );
            }
        }
        expired_ids.len()
    }

    /// Registers a newly initialized MCP client session, pruning expired entries first and
    /// enforcing [`MAX_TRACKED_SESSIONS`] by evicting the least-recently-active session.
    pub fn register_session_at(
        &mut self,
        raw_name: Option<&str>,
        raw_version: Option<&str>,
        previous_session_id: Option<&str>,
        now: Instant,
    ) -> McpSessionInfo {
        self.prune_expired_at(now);

        if let Some(prev) = previous_session_id {
            self.sessions.remove(prev);
            self.remembered_clients.remove(prev);
        }

        self.evict_for_capacity();

        let session_id = self.mint_unique_session_id();
        let client_name = sanitize_client_label(raw_name.unwrap_or(""));
        let client_version = raw_version.and_then(sanitize_client_version);

        let info = McpSessionInfo {
            session_id: session_id.clone(),
            client_name,
            client_version,
            connected_at: now,
            last_activity_at: now,
            request_count: 1,
            tool_call_count: 0,
            in_flight_tool: None,
        };
        self.sessions.insert(session_id, info.clone());
        info
    }

    /// Touches an existing tracked session on an incoming request.
    ///
    /// When `tool_name` is `Some`, marks `in_flight_tool` and increments `tool_call_count`.
    /// Returns `true` if `session_id` matched a live session, or `false` if unknown/expired.
    pub fn touch_request_at(
        &mut self,
        session_id: &str,
        tool_name: Option<&str>,
        now: Instant,
    ) -> bool {
        self.prune_expired_at(now);
        let Some(info) = self.sessions.get_mut(session_id) else {
            return false;
        };
        info.last_activity_at = now;
        info.request_count = info.request_count.saturating_add(1);
        if let Some(tool) = tool_name {
            info.tool_call_count = info.tool_call_count.saturating_add(1);
            info.in_flight_tool = sanitize_tool_label(tool);
        }
        true
    }

    /// Touches an existing session, revives a remembered idle-expired session, or auto-attaches a
    /// bounded live session for any non-`initialize` `POST /mcp` client activity.
    ///
    /// - Known active `Mcp-Session-Id`: updates activity, request/tool counters, and `in_flight_tool`
    ///   (`newly_attached = false`).
    /// - Remembered idle-expired `Mcp-Session-Id`: revives under the same ID with its original
    ///   sanitized `(client_name, client_version)` (`newly_attached = true`).
    /// - Unrecognized `Mcp-Session-Id` (e.g., agent connected before app restart): auto-attaches a
    ///   bounded session under the sanitized ID (or a newly minted ID if empty/overlong/invalid)
    ///   using `client_name_hint` or `"MCP Agent"` (`newly_attached = true`).
    /// - Missing `Mcp-Session-Id`: increments `stateless_request_count`; leaves `"ping"` probes
    ///   stateless (`session_id = None`); for real MCP client activity, refreshes the lone active
    ///   session if `sessions.len() == 1` (preventing duplicates), or attaches/refreshes a bounded
    ///   synthetic `"stateless:<label>"` session.
    pub fn touch_or_attach_request_at(
        &mut self,
        req_session_id: Option<&str>,
        method: &str,
        tool_name: Option<&str>,
        client_name_hint: Option<&str>,
        now: Instant,
    ) -> SessionAttachOutcome {
        self.prune_expired_at(now);

        if let Some(raw_sid) = req_session_id {
            if let Some(info) = self.sessions.get_mut(raw_sid) {
                info.last_activity_at = now;
                info.request_count = info.request_count.saturating_add(1);
                if let Some(tool) = tool_name {
                    info.tool_call_count = info.tool_call_count.saturating_add(1);
                    info.in_flight_tool = sanitize_tool_label(tool);
                }
                return SessionAttachOutcome {
                    session_id: Some(raw_sid.to_string()),
                    newly_attached: false,
                };
            }

            if let Some((client_name, client_version)) = self.remembered_clients.remove(raw_sid) {
                self.evict_for_capacity();
                let effective_sid = raw_sid.to_string();
                let info = McpSessionInfo {
                    session_id: effective_sid.clone(),
                    client_name,
                    client_version,
                    connected_at: now,
                    last_activity_at: now,
                    request_count: 1,
                    tool_call_count: u64::from(tool_name.is_some()),
                    in_flight_tool: tool_name.and_then(sanitize_tool_label),
                };
                self.sessions.insert(effective_sid.clone(), info);
                return SessionAttachOutcome {
                    session_id: Some(effective_sid),
                    newly_attached: true,
                };
            }

            let effective_sid = sanitize_external_session_id(raw_sid)
                .filter(|sid| !self.sessions.contains_key(sid))
                .unwrap_or_else(|| self.mint_unique_session_id());
            let client_name = sanitize_client_label(client_name_hint.unwrap_or(""));
            self.evict_for_capacity();
            let info = McpSessionInfo {
                session_id: effective_sid.clone(),
                client_name,
                client_version: None,
                connected_at: now,
                last_activity_at: now,
                request_count: 1,
                tool_call_count: u64::from(tool_name.is_some()),
                in_flight_tool: tool_name.and_then(sanitize_tool_label),
            };
            self.sessions.insert(effective_sid.clone(), info);
            return SessionAttachOutcome {
                session_id: Some(effective_sid),
                newly_attached: true,
            };
        }

        self.stateless_request_count = self.stateless_request_count.saturating_add(1);
        if method == "ping" {
            return SessionAttachOutcome {
                session_id: None,
                newly_attached: false,
            };
        }

        if self.sessions.len() == 1
            && let Some((sid, info)) = self.sessions.iter_mut().next()
        {
            let existing_sid = sid.clone();
            info.last_activity_at = now;
            info.request_count = info.request_count.saturating_add(1);
            if let Some(tool) = tool_name {
                info.tool_call_count = info.tool_call_count.saturating_add(1);
                info.in_flight_tool = sanitize_tool_label(tool);
            }
            return SessionAttachOutcome {
                session_id: Some(existing_sid),
                newly_attached: false,
            };
        }

        let client_name = sanitize_client_label(client_name_hint.unwrap_or(""));
        let synthetic_sid = synthetic_stateless_session_id(&client_name);
        if let Some(info) = self.sessions.get_mut(&synthetic_sid) {
            info.last_activity_at = now;
            info.request_count = info.request_count.saturating_add(1);
            if let Some(tool) = tool_name {
                info.tool_call_count = info.tool_call_count.saturating_add(1);
                info.in_flight_tool = sanitize_tool_label(tool);
            }
            return SessionAttachOutcome {
                session_id: Some(synthetic_sid),
                newly_attached: false,
            };
        }

        self.evict_for_capacity();
        let info = McpSessionInfo {
            session_id: synthetic_sid.clone(),
            client_name,
            client_version: None,
            connected_at: now,
            last_activity_at: now,
            request_count: 1,
            tool_call_count: u64::from(tool_name.is_some()),
            in_flight_tool: tool_name.and_then(sanitize_tool_label),
        };
        self.sessions.insert(synthetic_sid.clone(), info);
        SessionAttachOutcome {
            session_id: Some(synthetic_sid),
            newly_attached: true,
        }
    }

    /// Clears `in_flight_tool` for `session_id` upon tool completion and refreshes activity timestamp.
    pub fn finish_tool_call_at(&mut self, session_id: &str, now: Instant) -> bool {
        let Some(info) = self.sessions.get_mut(session_id) else {
            return false;
        };
        let had_in_flight = info.in_flight_tool.take().is_some();
        info.last_activity_at = now;
        had_in_flight
    }

    /// Records a stateless `POST /mcp` request (without a tracked `Mcp-Session-Id`).
    pub fn record_stateless_request(&mut self) {
        self.stateless_request_count = self.stateless_request_count.saturating_add(1);
    }

    /// Explicitly terminates and removes a session by `Mcp-Session-Id` (`DELETE /mcp`), clearing
    /// both active tracking and remembered idle-revival state.
    pub fn remove_session(&mut self, session_id: &str) -> bool {
        self.remembered_clients.remove(session_id);
        self.sessions.remove(session_id).is_some()
    }

    /// Prunes expired sessions against `now` and returns a sorted, owned, token-free snapshot
    /// alongside a boolean indicating whether any expired sessions were pruned.
    pub fn snapshot_at(&mut self, now: Instant) -> (McpSessionsSnapshot, bool) {
        let expired = self.prune_expired_at(now);
        let mut sessions: Vec<McpSessionInfo> = self.sessions.values().cloned().collect();
        sessions.sort_by(|a, b| {
            b.last_activity_at
                .cmp(&a.last_activity_at)
                .then_with(|| a.connected_at.cmp(&b.connected_at))
                .then_with(|| a.session_id.cmp(&b.session_id))
        });

        let next_expiry_in = sessions
            .iter()
            .map(|s| {
                if s.in_flight_tool.is_some() {
                    self.idle_ttl
                } else {
                    self.idle_ttl
                        .saturating_sub(now.saturating_duration_since(s.last_activity_at))
                }
            })
            .min();

        let snapshot = McpSessionsSnapshot {
            active_count: sessions.len(),
            sessions,
            next_expiry_in,
            stateless_request_count: self.stateless_request_count,
        };
        (snapshot, expired > 0)
    }

    fn remember_client(&mut self, session_id: String, name: String, version: Option<String>) {
        self.remembered_clients.insert(session_id, (name, version));
        while self.remembered_clients.len() > MAX_REMEMBERED_CLIENTS {
            let _ = self.remembered_clients.pop_first();
        }
    }

    fn evict_for_capacity(&mut self) {
        while self.sessions.len() >= MAX_TRACKED_SESSIONS {
            let victim = self
                .sessions
                .iter()
                .min_by_key(|(id, info)| {
                    (
                        info.in_flight_tool.is_some(),
                        info.last_activity_at,
                        info.connected_at,
                        (*id).clone(),
                    )
                })
                .map(|(id, _)| id.clone());
            match victim {
                Some(id) => {
                    self.sessions.remove(&id);
                }
                None => break,
            }
        }
    }

    fn mint_unique_session_id(&self) -> String {
        loop {
            let candidate = format!("chipmcp-{}", &generate_bearer_token()[..24]);
            if !self.sessions.contains_key(&candidate)
                && !self.remembered_clients.contains_key(&candidate)
            {
                return candidate;
            }
        }
    }
}

fn sanitize_external_session_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_SANITIZED_CLIENT_LABEL_CHARS
        || trimmed.starts_with("stateless:")
        || !trimmed.bytes().all(|b| (0x21..=0x7E).contains(&b))
    {
        return None;
    }
    Some(trimmed.to_string())
}

fn synthetic_stateless_session_id(sanitized_client_name: &str) -> String {
    let label: String = sanitized_client_name
        .chars()
        .map(|c| if c == ' ' { '-' } else { c })
        .take(MAX_SANITIZED_CLIENT_LABEL_CHARS)
        .collect();
    format!("stateless:{label}")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn session_registry_enforces_max_capacity_by_evicting_oldest_idle_session() {
        let mut reg = McpSessionRegistry::new(Duration::from_secs(120));
        let t0 = Instant::now();
        let mut ids = Vec::new();
        for i in 0..(MAX_TRACKED_SESSIONS + 5) {
            let info = reg.register_session_at(
                Some(&format!("Agent-{i}")),
                Some("1.0"),
                None,
                t0 + Duration::from_millis(i as u64 * 10),
            );
            ids.push(info.session_id);
        }

        let (snap, _) = reg.snapshot_at(t0 + Duration::from_secs(1));
        assert_eq!(snap.active_count, MAX_TRACKED_SESSIONS);
        // The first 5 oldest sessions must have been evicted.
        for evicted_id in &ids[..5] {
            assert!(!snap.sessions.iter().any(|s| &s.session_id == evicted_id));
        }
        // The newest sessions must remain tracked.
        for kept_id in &ids[5..] {
            assert!(snap.sessions.iter().any(|s| &s.session_id == kept_id));
        }
    }

    #[test]
    fn session_registry_expires_idle_sessions_but_protects_in_flight_tools() {
        let mut reg = McpSessionRegistry::new(Duration::from_millis(100));
        let t0 = Instant::now();
        let idle = reg.register_session_at(Some("IdleAgent"), Some("0.1"), None, t0);
        let busy = reg.register_session_at(Some("BusyAgent"), Some("0.2"), None, t0);
        assert!(reg.touch_request_at(
            &busy.session_id,
            Some("simulate"),
            t0 + Duration::from_millis(10)
        ));

        let (snap_mid, expired_mid) = reg.snapshot_at(t0 + Duration::from_millis(150));
        assert!(expired_mid);
        assert_eq!(snap_mid.active_count, 1);
        assert_eq!(snap_mid.sessions[0].session_id, busy.session_id);
        assert_eq!(
            snap_mid.sessions[0].in_flight_tool.as_deref(),
            Some("simulate")
        );
        assert!(
            !snap_mid
                .sessions
                .iter()
                .any(|s| s.session_id == idle.session_id)
        );

        assert!(reg.finish_tool_call_at(&busy.session_id, t0 + Duration::from_millis(160)));
        let (snap_after, _) = reg.snapshot_at(t0 + Duration::from_millis(200));
        assert_eq!(snap_after.active_count, 1);
        assert!(snap_after.sessions[0].in_flight_tool.is_none());

        let (snap_expired, expired_final) = reg.snapshot_at(t0 + Duration::from_millis(300));
        assert!(expired_final);
        assert_eq!(snap_expired.active_count, 0);
        assert!(snap_expired.next_expiry_in.is_none());
    }

    #[test]
    fn session_registry_sanitizes_hostile_client_info_and_handles_explicit_delete() {
        let mut reg = McpSessionRegistry::new(Duration::from_secs(60));
        let t0 = Instant::now();
        let info = reg.register_session_at(
            Some("  Hostile\x1b\n\t\u{202E}✓☑Agent  "),
            Some("1.0\r\n▾"),
            None,
            t0,
        );
        assert_eq!(info.client_name, "Hostile Agent");
        assert_eq!(info.client_version.as_deref(), Some("1.0"));
        assert!(info.session_id.starts_with("chipmcp-"));

        assert!(reg.remove_session(&info.session_id));
        assert!(!reg.remove_session(&info.session_id));
        let (snap, _) = reg.snapshot_at(t0);
        assert_eq!(snap.active_count, 0);
    }

    #[test]
    fn session_registry_revives_idle_expired_client_and_forgets_on_explicit_delete() {
        let mut reg = McpSessionRegistry::new(Duration::from_millis(100));
        let t0 = Instant::now();
        let info = reg.register_session_at(Some("Antigravity"), Some("2.4.0"), None, t0);

        // Expire via idle TTL -> remembered in bounded cache.
        let (snap_exp, pruned) = reg.snapshot_at(t0 + Duration::from_millis(150));
        assert!(pruned);
        assert_eq!(snap_exp.active_count, 0);

        // Subsequent tools/call with the same Mcp-Session-Id revives original identity!
        let revived = reg.touch_or_attach_request_at(
            Some(&info.session_id),
            "tools/call",
            Some("gui_capture_viewport"),
            Some("FallbackHint"),
            t0 + Duration::from_millis(200),
        );
        assert_eq!(
            revived.session_id.as_deref(),
            Some(info.session_id.as_str())
        );
        assert!(revived.newly_attached);

        let (snap_revived, _) = reg.snapshot_at(t0 + Duration::from_millis(210));
        assert_eq!(snap_revived.active_count, 1);
        assert_eq!(snap_revived.sessions[0].client_name, "Antigravity");
        assert_eq!(
            snap_revived.sessions[0].client_version.as_deref(),
            Some("2.4.0")
        );
        assert_eq!(
            snap_revived.sessions[0].in_flight_tool.as_deref(),
            Some("gui_capture_viewport")
        );
        assert_eq!(snap_revived.sessions[0].tool_call_count, 1);

        // Explicit remove_session clears BOTH active and remembered_clients.
        assert!(reg.remove_session(&info.session_id));
        assert!(!reg.remembered_clients.contains_key(&info.session_id));

        // If the same ID shows up again after explicit DELETE, it does NOT revive old metadata.
        let reattached = reg.touch_or_attach_request_at(
            Some(&info.session_id),
            "tools/call",
            Some("project_info"),
            None,
            t0 + Duration::from_millis(220),
        );
        assert!(reattached.newly_attached);
        let (snap_re, _) = reg.snapshot_at(t0 + Duration::from_millis(225));
        assert_eq!(snap_re.active_count, 1);
        assert_eq!(snap_re.sessions[0].client_name, "MCP Agent");
        assert!(snap_re.sessions[0].client_version.is_none());

        // Also test DELETE clearing an already idle-expired remembered entry.
        let info2 = reg.register_session_at(
            Some("Cursor"),
            Some("0.5"),
            None,
            t0 + Duration::from_millis(230),
        );
        assert!(reg.prune_expired_at(t0 + Duration::from_millis(400)) >= 1);
        assert!(reg.remembered_clients.contains_key(&info2.session_id));
        assert!(!reg.remove_session(&info2.session_id));
        assert!(!reg.remembered_clients.contains_key(&info2.session_id));
    }

    #[test]
    fn session_registry_auto_attaches_unknown_sid_and_stateless_activity_while_ignoring_stateless_ping()
     {
        let mut reg = McpSessionRegistry::new(Duration::from_secs(300));
        let t0 = Instant::now();

        // Stateless ping without Mcp-Session-Id must NOT create a session.
        let ping = reg.touch_or_attach_request_at(None, "ping", None, Some("Probe"), t0);
        assert_eq!(ping.session_id, None);
        assert!(!ping.newly_attached);
        let (snap0, _) = reg.snapshot_at(t0);
        assert_eq!(snap0.active_count, 0);
        assert_eq!(snap0.stateless_request_count, 1);

        // Stateless tools/call without Mcp-Session-Id attaches a synthetic session.
        let stateless_call = reg.touch_or_attach_request_at(
            None,
            "tools/call",
            Some("samples_manage"),
            Some("Antigravity"),
            t0 + Duration::from_millis(10),
        );
        assert_eq!(
            stateless_call.session_id.as_deref(),
            Some("stateless:Antigravity")
        );
        assert!(stateless_call.newly_attached);
        let (snap1, _) = reg.snapshot_at(t0 + Duration::from_millis(15));
        assert_eq!(snap1.active_count, 1);
        assert_eq!(snap1.sessions[0].client_name, "Antigravity");
        assert_eq!(snap1.sessions[0].tool_call_count, 1);
        assert_eq!(
            snap1.sessions[0].in_flight_tool.as_deref(),
            Some("samples_manage")
        );

        // Unrecognized valid Mcp-Session-Id attaches under that ID.
        let pre_restart = reg.touch_or_attach_request_at(
            Some("pre-restart-sid-42"),
            "tools/list",
            None,
            None,
            t0 + Duration::from_millis(20),
        );
        assert_eq!(
            pre_restart.session_id.as_deref(),
            Some("pre-restart-sid-42")
        );
        assert!(pre_restart.newly_attached);

        // Unrecognized invalid/overlong Mcp-Session-Id falls back to a minted chipmcp-* ID.
        let hostile_sid = format!("bad sid\r\n{}", "x".repeat(80));
        let sanitized = reg.touch_or_attach_request_at(
            Some(&hostile_sid),
            "tools/call",
            Some("project_info"),
            Some("  Hostile\x1b✓Client  "),
            t0 + Duration::from_millis(30),
        );
        let minted = sanitized.session_id.as_deref().unwrap_or("");
        assert!(minted.starts_with("chipmcp-"));
        assert!(sanitized.newly_attached);

        let (snap2, _) = reg.snapshot_at(t0 + Duration::from_millis(35));
        assert_eq!(snap2.active_count, 3);
        let minted_info = snap2
            .sessions
            .iter()
            .find(|s| s.session_id == minted)
            .expect("minted session present");
        assert_eq!(minted_info.client_name, "Hostile Client");
    }

    #[test]
    fn session_registry_refreshes_lone_initialized_session_when_client_omits_header() {
        let mut reg = McpSessionRegistry::new(Duration::from_secs(300));
        let t0 = Instant::now();
        let init = reg.register_session_at(Some("Claude Code"), Some("1.8"), None, t0);

        let follow = reg.touch_or_attach_request_at(
            None,
            "tools/call",
            Some("gui_capture_viewport"),
            None,
            t0 + Duration::from_secs(1),
        );
        assert_eq!(follow.session_id.as_deref(), Some(init.session_id.as_str()));
        assert!(!follow.newly_attached);

        let (snap, _) = reg.snapshot_at(t0 + Duration::from_secs(2));
        assert_eq!(snap.active_count, 1);
        assert_eq!(snap.sessions[0].session_id, init.session_id);
        assert_eq!(snap.sessions[0].client_name, "Claude Code");
        assert_eq!(snap.sessions[0].request_count, 2);
        assert_eq!(snap.sessions[0].tool_call_count, 1);
        assert_eq!(
            snap.sessions[0].in_flight_tool.as_deref(),
            Some("gui_capture_viewport")
        );
    }

    #[test]
    fn session_registry_caps_remembered_clients_at_max_limit() {
        let mut reg = McpSessionRegistry::new(Duration::from_millis(10));
        let t0 = Instant::now();
        for i in 0..(MAX_REMEMBERED_CLIENTS + 16) {
            let ti = t0 + Duration::from_millis(i as u64 * 25);
            let _ = reg.register_session_at(Some(&format!("Bot-{i}")), None, None, ti);
        }
        let _ = reg.prune_expired_at(t0 + Duration::from_secs(60));
        assert!(reg.remembered_clients.len() <= MAX_REMEMBERED_CLIENTS);
    }
}
