// API client for the Tinyrobot Admin UI

use leptos::prelude::*;
use serde::{Deserialize, Serialize};

mod websocket;

pub use websocket::{WsClient, WsMessage, use_websocket};

// Re-export types from the main tinyrobot crate
pub use tinyrobot::api::SystemStatus;
pub use tinyrobot::api::PluginInfo;
pub use tinyrobot::api::ChannelInfo;
pub use tinyrobot::api::Metrics;
pub use tinyrobot::api::AuditEntry;
pub use tinyrobot::api::ResourceInfo;
pub use tinyrobot::api::CpuInfo;
pub use tinyrobot::api::MemoryInfo;
pub use tinyrobot::api::NetworkInfo;
pub use tinyrobot::api::DiskInfo;

// API Base URL
const API_BASE: &str = "/control";

// API Client functions
#[derive(Clone, Debug)]
pub struct ApiClient;

impl ApiClient {
    pub async fn fetch_status() -> Result<SystemStatus, String> {
        Self::request("GET", "/status", None).await
    }

    pub async fn fetch_plugins() -> Result<Vec<PluginInfo>, String> {
        Self::request("GET", "/plugins", None).await
    }

    pub async fn fetch_plugin(id: &str) -> Result<PluginInfo, String> {
        Self::request("GET", &format!("/plugins/{}", id), None).await
    }

    pub async fn install_plugin(url: &str) -> Result<PluginInfo, String> {
        Self::request("POST", "/plugins/install", Some(serde_json::json!({ "url": url }))).await
    }

    pub async fn uninstall_plugin(id: &str) -> Result<(), String> {
        Self::request::<()>("DELETE", &format!("/plugins/{}", id), None).await?;
        Ok(())
    }

    pub async fn enable_plugin(id: &str) -> Result<PluginInfo, String> {
        Self::request("POST", &format!("/plugins/{}/enable", id), None).await
    }

    pub async fn disable_plugin(id: &str) -> Result<PluginInfo, String> {
        Self::request("POST", &format!("/plugins/{}/disable", id), None).await
    }

    pub async fn start_plugin(id: &str) -> Result<PluginInfo, String> {
        Self::request("POST", &format!("/plugins/{}/start", id), None).await
    }

    pub async fn stop_plugin(id: &str) -> Result<PluginInfo, String> {
        Self::request("POST", &format!("/plugins/{}/stop", id), None).await
    }

    pub async fn fetch_channels() -> Result<Vec<ChannelInfo>, String> {
        Self::request("GET", "/channels", None).await
    }

    pub async fn fetch_channel(id: &str) -> Result<ChannelInfo, String> {
        Self::request("GET", &format!("/channels/{}", id), None).await
    }

    pub async fn create_channel(kind: &str, name: &str) -> Result<ChannelInfo, String> {
        Self::request("POST", "/channels", Some(serde_json::json!({ "kind": kind, "name": name }))).await
    }

    pub async fn delete_channel(id: &str) -> Result<(), String> {
        Self::request::<()>("DELETE", &format!("/channels/{}", id), None).await?;
        Ok(())
    }

    pub async fn fetch_metrics() -> Result<Metrics, String> {
        Self::request("GET", "/metrics", None).await
    }

    pub async fn fetch_audit_logs(limit: usize) -> Result<Vec<AuditEntry>, String> {
        Self::request("GET", &format!("/audit?limit={}", limit), None).await
    }

    pub async fn fetch_resources() -> Result<Vec<ResourceInfo>, String> {
        Self::request("GET", "/resources", None).await
    }

    async fn request<T: for<'de> Deserialize<'de>>(
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<T, String> {
        let url = format!("{}{}", API_BASE, path);
        let client = reqwest::Client::new();
        let req = match method {
            "GET" => client.get(&url),
            "POST" => {
                let mut r = client.post(&url);
                if let Some(b) = body {
                    r = r.json(&b);
                }
                r
            }
            "DELETE" => client.delete(&url),
            _ => return Err(format!("Unknown method: {}", method)),
        };

        let resp = req.send().await.map_err(|e| e.to_string())?;
        if resp.status().is_success() {
            resp.json().await.map_err(|e| e.to_string())
        } else {
            Err(format!("API error: {} - {}", resp.status(), resp.text().await.unwrap_or_default()))
        }
    }
}
