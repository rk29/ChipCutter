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
    protocol::{sanitize_client_label, sanitize_client_version, sanitize_tool_label},
    security::generate_bearer_token,
};

pub use crate::security::DEFAULT_SESSION_IDLE_TTL_SECS;

/// Hard cap on simultaneously tracked MCP HTTP client sessions.
pub const MAX_TRACKED_SESSIONS: usize = 32;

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

/// Bounded in-memory registry of live Streamable HTTP MCP client sessions.
#[derive(Debug)]
pub struct McpSessionRegistry {
    sessions: BTreeMap<String, McpSessionInfo>,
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
            idle_ttl: clamped_ttl,
            stateless_request_count: 0,
        }
    }

    /// Returns the configured idle session TTL.
    #[must_use]
    pub const fn idle_ttl(&self) -> Duration {
        self.idle_ttl
    }

    /// Removes all sessions that have no in-flight tool and have been idle for at least `idle_ttl`.
    /// Returns the number of expired sessions removed.
    pub fn prune_expired_at(&mut self, now: Instant) -> usize {
        let ttl = self.idle_ttl;
        let before = self.sessions.len();
        self.sessions.retain(|_, s| {
            s.in_flight_tool.is_some() || now.saturating_duration_since(s.last_activity_at) < ttl
        });
        before.saturating_sub(self.sessions.len())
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
        }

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

    /// Explicitly terminates and removes a session by `Mcp-Session-Id` (`DELETE /mcp`).
    pub fn remove_session(&mut self, session_id: &str) -> bool {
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

    fn mint_unique_session_id(&self) -> String {
        loop {
            let candidate = format!("chipmcp-{}", &generate_bearer_token()[..24]);
            if !self.sessions.contains_key(&candidate) {
                return candidate;
            }
        }
    }
}

#[cfg(test)]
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
}
