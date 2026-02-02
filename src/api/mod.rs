// Shared API types for the Tinyrobot gateway
// Used by both tinyrobot-bot and tinyrobot-ui

use serde::{Deserialize, Serialize};

// API Base URL constant (for UI client)
pub const API_BASE: &str = "/control";

// System Status
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct SystemStatus {
    pub ok: bool,
    pub version: String,
    pub uptime_seconds: i64,
    pub connected_channels: usize,
    pub total_channels: usize,
}

// Plugin Information
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub version: String,
    pub status: String,
    pub description: String,
    pub installed: bool,
    pub enabled: bool,
}

// Channel Information
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct ChannelInfo {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub status: String,
    pub config: Option<serde_json::Value>,
}

// Metrics
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Metrics {
    pub memory_usage_bytes: u64,
    pub memory_limit_bytes: u64,
    pub cpu_percent: f64,
    pub network_bytes_per_sec: u64,
    pub active_connections: usize,
    pub message_queue_size: usize,
}

// Audit Entry
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct AuditEntry {
    pub id: String,
    pub timestamp: String,
    pub level: String,
    pub source: String,
    pub message: String,
    pub user_id: Option<String>,
}

// Resource Information
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct ResourceInfo {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub status: String,
    pub metrics: Metrics,
}

// CPU Info
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct CpuInfo {
    pub cores: usize,
    pub usage_percent: f64,
}

// Memory Info
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct MemoryInfo {
    pub used_bytes: u64,
    pub total_bytes: u64,
    pub limit_bytes: u64,
}

// Network Info
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct NetworkInfo {
    pub bytes_per_sec_in: u64,
    pub bytes_per_sec_out: u64,
}

// Disk Info
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct DiskInfo {
    pub used_bytes: u64,
    pub total_bytes: u64,
}
