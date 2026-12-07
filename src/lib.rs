//! SigmaOS timesync — NTP-style time synchronization service.

#![forbid(unsafe_code)]

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use thiserror::Error;

/// Errors that can occur in time synchronization operations.
#[derive(Debug, Error)]
pub enum TimesyncError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("Server not found: {0}")]
    ServerNotFound(String),
    #[error("Invalid server address: {0}")]
    InvalidServer(String),
    #[error("Sync already in progress")]
    SyncInProgress,
}

/// Server pool classification.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ServerPool {
    /// Pool used for routine synchronization.
    Primary,
    /// Pool used when primary servers are unreachable.
    Secondary,
    /// Pool used only as a last resort.
    Fallback,
}

/// Clock correction policy.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum CorrectionPolicy {
    /// Jump the clock immediately to the correct time.
    Step,
    /// Gradually slew the clock toward the correct time.
    Slew,
}

impl Default for CorrectionPolicy {
    fn default() -> Self {
        CorrectionPolicy::Step
    }
}

/// An NTP-style time server.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NtpServer {
    /// Server hostname or IP address.
    pub host: String,
    /// Pool classification.
    pub pool: ServerPool,
    /// Whether the server is enabled for use.
    pub enabled: bool,
    /// Whether the server supports UDP transport.
    pub supports_udp: bool,
    /// Whether the server supports NTS (Network Time Security).
    pub supports_nts: bool,
    /// Number of successful syncs against this server.
    pub sync_count: u64,
    /// Number of failed sync attempts.
    pub failure_count: u64,
    /// Last measured offset in milliseconds (server - local).
    pub last_offset_ms: Option<i64>,
    /// Last successful sync time.
    pub last_sync: Option<DateTime<Utc>>,
    /// When the server was added.
    pub added_at: DateTime<Utc>,
}

impl NtpServer {
    /// Creates a new NTP server entry.
    pub fn new(host: String, pool: ServerPool) -> Result<Self, TimesyncError> {
        if host.trim().is_empty() {
            return Err(TimesyncError::InvalidServer(host));
        }
        Ok(Self {
            host,
            pool,
            enabled: true,
            supports_udp: true,
            supports_nts: false,
            sync_count: 0,
            failure_count: 0,
            last_offset_ms: None,
            last_sync: None,
            added_at: Utc::now(),
        })
    }

    /// Records a successful sync.
    pub fn record_success(&mut self, offset_ms: i64) {
        self.sync_count += 1;
        self.last_offset_ms = Some(offset_ms);
        self.last_sync = Some(Utc::now());
    }

    /// Records a failed sync attempt.
    pub fn record_failure(&mut self) {
        self.failure_count += 1;
    }
}

/// A recorded synchronization event.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncEvent {
    /// When the sync occurred.
    pub at: DateTime<Utc>,
    /// Server used for the sync.
    pub server: String,
    /// Measured offset in milliseconds.
    pub offset_ms: i64,
    /// Whether the clock was corrected.
    pub corrected: bool,
    /// Correction policy applied.
    pub policy: CorrectionPolicy,
}

/// Time synchronization configuration and state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimesyncState {
    /// Configured servers keyed by host.
    pub servers: BTreeMap<String, NtpServer>,
    /// Poll interval in seconds.
    pub poll_interval_secs: u64,
    /// Maximum acceptable offset before forced correction (ms).
    pub max_offset_ms: i64,
    /// Clock correction policy.
    pub policy: CorrectionPolicy,
    /// IANA timezone name (e.g. "Europe/Berlin").
    pub timezone: String,
    /// Whether the service is enabled.
    pub enabled: bool,
    /// Recent sync events (newest last, capped).
    pub events: Vec<SyncEvent>,
    /// When the service was created.
    pub created_at: DateTime<Utc>,
    /// When the state was last updated.
    pub updated_at: DateTime<Utc>,
}

impl TimesyncState {
    /// Creates a new time sync state with sensible defaults.
    pub fn new() -> Self {
        let now = Utc::now();
        Self {
            servers: BTreeMap::new(),
            poll_interval_secs: 1024,
            max_offset_ms: 500,
            policy: CorrectionPolicy::Step,
            timezone: "UTC".to_string(),
            enabled: true,
            events: Vec::new(),
            created_at: now,
            updated_at: now,
        }
    }

    /// Adds a server to the configuration.
    pub fn add_server(&mut self, server: NtpServer) -> Result<(), TimesyncError> {
        self.servers.insert(server.host.clone(), server);
        self.updated_at = Utc::now();
        Ok(())
    }

    /// Removes a server by host.
    pub fn remove_server(&mut self, host: &str) -> Result<bool, TimesyncError> {
        let removed = self.servers.remove(host).is_some();
        if removed {
            self.updated_at = Utc::now();
        }
        Ok(removed)
    }

    /// Gets a server by host.
    pub fn get_server(&self, host: &str) -> Option<&NtpServer> {
        self.servers.get(host)
    }

    /// Lists all servers.
    pub fn list_servers(&self) -> Vec<&NtpServer> {
        self.servers.values().collect()
    }

    /// Lists enabled servers, preferring primary pool first.
    pub fn active_servers(&self) -> Vec<&NtpServer> {
        let mut v: Vec<&NtpServer> = self.servers.values().filter(|s| s.enabled).collect();
        v.sort_by_key(|s| match s.pool {
            ServerPool::Primary => 0,
            ServerPool::Secondary => 1,
            ServerPool::Fallback => 2,
        });
        v
    }

    /// Records a sync event and updates server stats.
    pub fn record_sync(&mut self, host: &str, offset_ms: i64) {
        let corrected = offset_ms.abs() > self.max_offset_ms;
        if let Some(server) = self.servers.get_mut(host) {
            server.record_success(offset_ms);
        }
        self.events.push(SyncEvent {
            at: Utc::now(),
            server: host.to_string(),
            offset_ms,
            corrected,
            policy: self.policy.clone(),
        });
        const MAX_EVENTS: usize = 256;
        if self.events.len() > MAX_EVENTS {
            let drop = self.events.len() - MAX_EVENTS;
            self.events.drain(0..drop);
        }
        self.updated_at = Utc::now();
    }

    /// Records a sync failure against a server.
    pub fn record_failure(&mut self, host: &str) {
        if let Some(server) = self.servers.get_mut(host) {
            server.record_failure();
        }
        self.updated_at = Utc::now();
    }

    /// Returns the most recent sync event.
    pub fn last_sync_event(&self) -> Option<&SyncEvent> {
        self.events.last()
    }

    /// Computes average absolute offset across recent events.
    pub fn average_offset_ms(&self) -> Option<i64> {
        if self.events.is_empty() {
            return None;
        }
        let sum: i64 = self.events.iter().map(|e| e.offset_ms.abs()).sum();
        Some(sum / self.events.len() as i64)
    }
}

impl Default for TimesyncState {
    fn default() -> Self {
        Self::new()
    }
}

/// Time synchronization manager with persistent state.
pub struct TimeSyncManager {
    pub state: TimesyncState,
    pub state_path: PathBuf,
}

impl TimeSyncManager {
    /// Creates a new manager, loading state from disk if present.
    pub fn new(state_path: PathBuf) -> Result<Self, TimesyncError> {
        let state = if state_path.exists() {
            let content = fs::read_to_string(&state_path)?;
            serde_json::from_str(&content)?
        } else {
            TimesyncState::new()
        };
        Ok(Self { state, state_path })
    }

    /// Persists state to disk.
    pub fn save(&self) -> Result<(), TimesyncError> {
        if let Some(parent) = self.state_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(&self.state)?;
        fs::write(&self.state_path, json)?;
        Ok(())
    }

    /// Adds a server.
    pub fn add_server(&mut self, host: String, pool: ServerPool) -> Result<(), TimesyncError> {
        let server = NtpServer::new(host, pool)?;
        self.state.add_server(server)
    }

    /// Removes a server.
    pub fn remove_server(&mut self, host: &str) -> Result<bool, TimesyncError> {
        self.state.remove_server(host)
    }

    /// Lists servers.
    pub fn list_servers(&self) -> Vec<&NtpServer> {
        self.state.list_servers()
    }

    /// Sets the poll interval.
    pub fn set_poll_interval(&mut self, secs: u64) {
        self.state.poll_interval_secs = secs;
        self.state.updated_at = Utc::now();
    }

    /// Sets the correction policy.
    pub fn set_policy(&mut self, policy: CorrectionPolicy) {
        self.state.policy = policy;
        self.state.updated_at = Utc::now();
    }

    /// Sets the timezone.
    pub fn set_timezone(&mut self, tz: String) {
        self.state.timezone = tz;
        self.state.updated_at = Utc::now();
    }

    /// Records a sync result for a server.
    pub fn record_sync(&mut self, host: &str, offset_ms: i64) {
        self.state.record_sync(host, offset_ms);
    }

    /// Enables the service.
    pub fn enable(&mut self) {
        self.state.enabled = true;
        self.state.updated_at = Utc::now();
    }

    /// Disables the service.
    pub fn disable(&mut self) {
        self.state.enabled = false;
        self.state.updated_at = Utc::now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_server_creation() {
        let server = NtpServer::new("time.example.com".to_string(), ServerPool::Primary).unwrap();
        assert_eq!(server.host, "time.example.com");
        assert!(server.enabled);
        assert!(server.supports_udp);
        assert_eq!(server.sync_count, 0);
    }

    #[test]
    fn test_server_validation() {
        assert!(NtpServer::new("".to_string(), ServerPool::Primary).is_err());
        assert!(NtpServer::new("   ".to_string(), ServerPool::Primary).is_err());
    }

    #[test]
    fn test_server_stats() {
        let mut server =
            NtpServer::new("ntp.example.com".to_string(), ServerPool::Primary).unwrap();
        server.record_success(42);
        assert_eq!(server.sync_count, 1);
        assert_eq!(server.last_offset_ms, Some(42));
        assert!(server.last_sync.is_some());

        server.record_failure();
        assert_eq!(server.failure_count, 1);
    }

    #[test]
    fn test_state_creation() {
        let state = TimesyncState::new();
        assert!(state.enabled);
        assert_eq!(state.poll_interval_secs, 1024);
        assert_eq!(state.timezone, "UTC");
        assert_eq!(state.servers.len(), 0);
    }

    #[test]
    fn test_add_remove_server() {
        let mut state = TimesyncState::new();
        let server = NtpServer::new("a.example.com".to_string(), ServerPool::Primary).unwrap();
        state.add_server(server).unwrap();
        assert_eq!(state.servers.len(), 1);

        assert!(state.remove_server("a.example.com").unwrap());
        assert_eq!(state.servers.len(), 0);
        assert!(!state.remove_server("missing").unwrap());
    }

    #[test]
    fn test_active_servers_ordering() {
        let mut state = TimesyncState::new();
        state
            .add_server(NtpServer::new("fb".to_string(), ServerPool::Fallback).unwrap())
            .unwrap();
        state
            .add_server(NtpServer::new("pr".to_string(), ServerPool::Primary).unwrap())
            .unwrap();
        state
            .add_server(NtpServer::new("sec".to_string(), ServerPool::Secondary).unwrap())
            .unwrap();

        let active = state.active_servers();
        assert_eq!(active[0].host, "pr");
        assert_eq!(active[1].host, "sec");
        assert_eq!(active[2].host, "fb");
    }

    #[test]
    fn test_record_sync() {
        let mut state = TimesyncState::new();
        state
            .add_server(NtpServer::new("ntp.example.com".to_string(), ServerPool::Primary).unwrap())
            .unwrap();
        state.record_sync("ntp.example.com", 1200);

        assert_eq!(state.events.len(), 1);
        assert!(state.events[0].corrected); // offset > max_offset_ms (500)
        assert_eq!(state.servers.get("ntp.example.com").unwrap().sync_count, 1);
    }

    #[test]
    fn test_average_offset() {
        let mut state = TimesyncState::new();
        state
            .add_server(NtpServer::new("ntp.example.com".to_string(), ServerPool::Primary).unwrap())
            .unwrap();
        state.record_sync("ntp.example.com", 100);
        state.record_sync("ntp.example.com", -50);

        // (100 + 50) / 2 = 75
        assert_eq!(state.average_offset_ms(), Some(75));
    }

    #[test]
    fn test_manager_persistence() {
        let temp_dir = tempdir().unwrap();
        let path = temp_dir.path().join("timesync.json");
        let mut manager = TimeSyncManager::new(path.clone()).unwrap();
        manager
            .add_server("ntp.example.com".to_string(), ServerPool::Primary)
            .unwrap();
        manager.save().unwrap();

        let loaded = TimeSyncManager::new(path).unwrap();
        assert_eq!(loaded.state.servers.len(), 1);
        assert!(loaded.state.servers.contains_key("ntp.example.com"));
    }

    #[test]
    fn test_enable_disable() {
        let temp_dir = tempdir().unwrap();
        let path = temp_dir.path().join("timesync.json");
        let mut manager = TimeSyncManager::new(path).unwrap();
        manager.disable();
        assert!(!manager.state.enabled);
        manager.enable();
        assert!(manager.state.enabled);
    }

    #[test]
    fn test_set_policy_and_timezone() {
        let temp_dir = tempdir().unwrap();
        let path = temp_dir.path().join("timesync.json");
        let mut manager = TimeSyncManager::new(path).unwrap();
        manager.set_policy(CorrectionPolicy::Slew);
        manager.set_timezone("America/New_York".to_string());
        manager.set_poll_interval(2048);

        assert_eq!(manager.state.policy, CorrectionPolicy::Slew);
        assert_eq!(manager.state.timezone, "America/New_York");
        assert_eq!(manager.state.poll_interval_secs, 2048);
    }
}
