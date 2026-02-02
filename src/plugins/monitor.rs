//! Resource Usage Monitoring
//!
//! Provides monitoring capabilities for plugin resource usage including
//! memory, CPU, network, and file system operations.

use crate::plugins::PluginRegistry;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::mpsc;

/// Plugin ID type alias
type PluginId = String;

/// Resource types that can be monitored
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceType {
    Memory,
    Cpu,
    Network,
    FileSystem,
    Database,
    WebSocket,
}

/// Resource usage snapshot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceSnapshot {
    pub timestamp: u64,
    pub plugin_id: String,
    pub resources: HashMap<ResourceType, ResourceUsage>,
}

/// Resource usage metrics
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceUsage {
    pub current: u64,
    pub peak: u64,
    pub limit: u64,
    pub unit: String,
}

/// Resource limits configuration
#[derive(Debug, Clone)]
pub struct ResourceLimits {
    pub memory_bytes: u64,
    pub cpu_percent: f64,
    pub network_bytes_per_sec: u64,
    pub file_operations_per_min: u32,
    pub database_connections: u32,
    pub websocket_connections: u32,
}

impl Default for ResourceLimits {
    fn default() -> Self {
        Self {
            memory_bytes: 64 * 1024 * 1024, // 64MB
            cpu_percent: 50.0,
            network_bytes_per_sec: 10 * 1024 * 1024, // 10MB/s
            file_operations_per_min: 1000,
            database_connections: 5,
            websocket_connections: 10,
        }
    }
}

/// Resource monitor that tracks and enforces resource limits
pub struct ResourceMonitor {
    /// Plugin resource states
    states: Arc<RwLock<HashMap<PluginId, PluginResourceState>>>,
    /// Global limits
    limits: ResourceLimits,
    /// Alert receivers
    alert_tx: Arc<RwLock<Vec<mpsc::Sender<ResourceAlert>>>>,
}

/// Resource state for a single plugin
struct PluginResourceState {
    memory_bytes: u64,
    memory_peak: u64,
    cpu_percent: f64,
    cpu_peak: f64,
    network_bytes_in: u64,
    network_bytes_out: u64,
    file_ops_count: u32,
    db_connections: u32,
    ws_connections: u32,
    last_update: std::time::Instant,
}

/// Resource alert notification
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceAlert {
    pub plugin_id: String,
    pub resource_type: ResourceType,
    pub current_usage: u64,
    pub limit: u64,
    pub severity: AlertSeverity,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertSeverity {
    Info,
    Warning,
    Critical,
}

impl ResourceMonitor {
    /// Create a new resource monitor
    pub fn new(limits: ResourceLimits) -> Self {
        Self {
            states: Arc::new(RwLock::new(HashMap::new())),
            limits,
            alert_tx: Arc::new(RwLock::new(Vec::new())),
        }
    }

    /// Register a new plugin for monitoring
    pub fn register_plugin(&self, plugin_id: &PluginId) {
        let mut states = self.states.write();
        states.insert(
            plugin_id.clone(),
            PluginResourceState {
                memory_bytes: 0,
                memory_peak: 0,
                cpu_percent: 0.0,
                cpu_peak: 0.0,
                network_bytes_in: 0,
                network_bytes_out: 0,
                file_ops_count: 0,
                db_connections: 0,
                ws_connections: 0,
                last_update: std::time::Instant::now(),
            },
        );
    }

    /// Unregister a plugin from monitoring
    pub fn unregister_plugin(&self, plugin_id: &PluginId) {
        let mut states = self.states.write();
        states.remove(plugin_id);
    }

    /// Update memory usage for a plugin
    pub fn update_memory(&self, plugin_id: &PluginId, bytes: u64) {
        let mut states = self.states.write();
        if let Some(state) = states.get_mut(plugin_id) {
            state.memory_bytes = bytes;
            state.memory_peak = state.memory_peak.max(bytes);
            state.last_update = std::time::Instant::now();
        }
    }

    /// Update CPU usage for a plugin
    pub fn update_cpu(&self, plugin_id: &PluginId, percent: f64) {
        let mut states = self.states.write();
        if let Some(state) = states.get_mut(plugin_id) {
            state.cpu_percent = percent;
            state.cpu_peak = state.cpu_peak.max(percent);
            state.last_update = std::time::Instant::now();
        }
    }

    /// Update network usage
    pub fn update_network(&self, plugin_id: &PluginId, bytes_in: u64, bytes_out: u64) {
        let mut states = self.states.write();
        if let Some(state) = states.get_mut(plugin_id) {
            state.network_bytes_in = bytes_in;
            state.network_bytes_out = bytes_out;
            state.last_update = std::time::Instant::now();
        }
    }

    /// Record a file operation
    pub fn record_file_op(&self, plugin_id: &PluginId) {
        let mut states = self.states.write();
        if let Some(state) = states.get_mut(plugin_id) {
            state.file_ops_count += 1;
        }
    }

    /// Record database connection
    pub fn record_db_connection(&self, plugin_id: &PluginId, opened: bool) {
        let mut states = self.states.write();
        if let Some(state) = states.get_mut(plugin_id) {
            if opened {
                state.db_connections += 1;
            } else {
                state.db_connections = state.db_connections.saturating_sub(1);
            }
        }
    }

    /// Record WebSocket connection
    pub fn record_ws_connection(&self, plugin_id: &PluginId, opened: bool) {
        let mut states = self.states.write();
        if let Some(state) = states.get_mut(plugin_id) {
            if opened {
                state.ws_connections += 1;
            } else {
                state.ws_connections = state.ws_connections.saturating_sub(1);
            }
        }
    }

    /// Get resource snapshot for a plugin
    pub fn get_snapshot(&self, plugin_id: &PluginId) -> Option<ResourceSnapshot> {
        let states = self.states.read();
        states.get(plugin_id).map(|state| ResourceSnapshot {
            timestamp: chrono::Utc::now().timestamp() as u64,
            plugin_id: plugin_id.to_string(),
            resources: HashMap::from([
                (
                    ResourceType::Memory,
                    ResourceUsage {
                        current: state.memory_bytes,
                        peak: state.memory_peak,
                        limit: self.limits.memory_bytes,
                        unit: "bytes".to_string(),
                    },
                ),
                (
                    ResourceType::Cpu,
                    ResourceUsage {
                        current: state.cpu_percent as u64,
                        peak: state.cpu_peak as u64,
                        limit: self.limits.cpu_percent as u64,
                        unit: "percent".to_string(),
                    },
                ),
                (
                    ResourceType::Network,
                    ResourceUsage {
                        current: state.network_bytes_in + state.network_bytes_out,
                        peak: 0,
                        limit: self.limits.network_bytes_per_sec,
                        unit: "bytes/sec".to_string(),
                    },
                ),
                (
                    ResourceType::FileSystem,
                    ResourceUsage {
                        current: state.file_ops_count as u64,
                        peak: 0,
                        limit: self.limits.file_operations_per_min as u64,
                        unit: "ops/min".to_string(),
                    },
                ),
                (
                    ResourceType::Database,
                    ResourceUsage {
                        current: state.db_connections as u64,
                        peak: 0,
                        limit: self.limits.database_connections as u64,
                        unit: "connections".to_string(),
                    },
                ),
                (
                    ResourceType::WebSocket,
                    ResourceUsage {
                        current: state.ws_connections as u64,
                        peak: 0,
                        limit: self.limits.websocket_connections as u64,
                        unit: "connections".to_string(),
                    },
                ),
            ]),
        })
    }

    /// Get all plugin snapshots
    pub fn get_all_snapshots(&self) -> Vec<ResourceSnapshot> {
        let states = self.states.read();
        states
            .iter()
            .filter_map(|(id, state)| {
                Some(ResourceSnapshot {
                    timestamp: chrono::Utc::now().timestamp() as u64,
                    plugin_id: id.to_string(),
                    resources: HashMap::from([
                        (
                            ResourceType::Memory,
                            ResourceUsage {
                                current: state.memory_bytes,
                                peak: state.memory_peak,
                                limit: self.limits.memory_bytes,
                                unit: "bytes".to_string(),
                            },
                        ),
                        (
                            ResourceType::Cpu,
                            ResourceUsage {
                                current: state.cpu_percent as u64,
                                peak: state.cpu_peak as u64,
                                limit: self.limits.cpu_percent as u64,
                                unit: "percent".to_string(),
                            },
                        ),
                    ]),
                })
            })
            .collect()
    }

    /// Check if a plugin is within limits
    pub fn check_limits(&self, plugin_id: &PluginId) -> Vec<ResourceAlert> {
        let mut alerts = Vec::new();
        let states = self.states.read();

        if let Some(state) = states.get(plugin_id) {
            // Check memory
            if state.memory_bytes > self.limits.memory_bytes {
                alerts.push(ResourceAlert {
                    plugin_id: plugin_id.to_string(),
                    resource_type: ResourceType::Memory,
                    current_usage: state.memory_bytes,
                    limit: self.limits.memory_bytes,
                    severity: AlertSeverity::Critical,
                    message: format!(
                        "Memory usage {}MB exceeds limit {}MB",
                        state.memory_bytes / (1024 * 1024),
                        self.limits.memory_bytes / (1024 * 1024)
                    ),
                });
            }

            // Check CPU
            if state.cpu_percent > self.limits.cpu_percent {
                alerts.push(ResourceAlert {
                    plugin_id: plugin_id.to_string(),
                    resource_type: ResourceType::Cpu,
                    current_usage: state.cpu_percent as u64,
                    limit: self.limits.cpu_percent as u64,
                    severity: AlertSeverity::Warning,
                    message: format!(
                        "CPU usage {:.1}% exceeds limit {:.1}%",
                        state.cpu_percent, self.limits.cpu_percent
                    ),
                });
            }

            // Check file operations
            if state.file_ops_count > self.limits.file_operations_per_min {
                alerts.push(ResourceAlert {
                    plugin_id: plugin_id.to_string(),
                    resource_type: ResourceType::FileSystem,
                    current_usage: state.file_ops_count as u64,
                    limit: self.limits.file_operations_per_min as u64,
                    severity: AlertSeverity::Warning,
                    message: format!(
                        "File operations {} exceed limit {} per minute",
                        state.file_ops_count, self.limits.file_operations_per_min
                    ),
                });
            }

            // Check DB connections
            if state.db_connections > self.limits.database_connections {
                alerts.push(ResourceAlert {
                    plugin_id: plugin_id.to_string(),
                    resource_type: ResourceType::Database,
                    current_usage: state.db_connections as u64,
                    limit: self.limits.database_connections as u64,
                    severity: AlertSeverity::Critical,
                    message: format!(
                        "DB connections {} exceed limit {}",
                        state.db_connections, self.limits.database_connections
                    ),
                });
            }

            // Check WebSocket connections
            if state.ws_connections > self.limits.websocket_connections {
                alerts.push(ResourceAlert {
                    plugin_id: plugin_id.to_string(),
                    resource_type: ResourceType::WebSocket,
                    current_usage: state.ws_connections as u64,
                    limit: self.limits.websocket_connections as u64,
                    severity: AlertSeverity::Critical,
                    message: format!(
                        "WebSocket connections {} exceed limit {}",
                        state.ws_connections, self.limits.websocket_connections
                    ),
                });
            }
        }

        alerts
    }
}

/// Global resource monitor instance using std::sync::OnceLock for sync initialization
pub static RESOURCE_MONITOR: std::sync::OnceLock<ResourceMonitor> = std::sync::OnceLock::new();

pub fn get_resource_monitor() -> &'static ResourceMonitor {
    RESOURCE_MONITOR.get_or_init(|| ResourceMonitor::new(ResourceLimits::default()))
}
