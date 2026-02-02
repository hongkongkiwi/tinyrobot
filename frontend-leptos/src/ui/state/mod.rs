// Global state management for the Admin UI
// Designed to work properly with SSR
// Port of OpenClaw's app.ts state management

use leptos::prelude::*;
use leptos::logging::log;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use wasm_bindgen_futures::spawn_local;

use crate::ui::types::{
    HealthSnapshot, StatusSummary, ConfigSnapshot, ChannelsStatusSnapshot,
    SessionsListResult, CronJob, CronFormState, NodeInfo, AgentsListResult, LogEntry,
    SkillStatusReport, ResourceInfo,
};
use crate::ui::api::AuditEntry;

// =============================================================================
// WebSocket Message Types
// =============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum WsMessage {
    #[serde(rename = "request")]
    Request(WsRequest),
    #[serde(rename = "response")]
    Response(WsResponse),
    #[serde(rename = "event")]
    Event(WsEvent),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WsRequest {
    pub id: String,
    pub path: String,
    pub method: String,
    pub body: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WsResponse {
    pub id: String,
    pub status: i32,
    pub body: Option<serde_json::Value>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WsEvent {
    pub path: String,
    pub data: serde_json::Value,
}

// =============================================================================
// Gateway Client (WebSocket)
// =============================================================================

/// Type alias for event listeners
type EventListeners = HashMap<String, Vec<(WriteSignal<WsEvent>, ReadSignal<WsEvent>)>>;

#[derive(Clone)]
pub struct GatewayClient {
    url: String,
    connected: Arc<RwSignal<bool>>,
    last_error: Arc<RwSignal<Option<String>>>,
    event_listeners: Arc<RwSignal<EventListeners>>,
}

impl GatewayClient {
    pub fn new(url: String) -> Self {
        Self {
            url,
            connected: Arc::new(RwSignal::new(false)),
            last_error: Arc::new(RwSignal::new(None)),
            event_listeners: Arc::new(RwSignal::new(HashMap::new())),
        }
    }

    /// Connect to the gateway WebSocket
    pub async fn connect(&self) -> Result<(), String> {
        leptos::logging::log!("Connecting to gateway: {}", self.url);
        // WebSocket connection will be established in a effect
        self.connected.set(true);
        Ok(())
    }

    /// Disconnect from the gateway
    pub async fn disconnect(&self) {
        self.connected.set(false);
    }

    /// Check if connected
    pub fn is_connected(&self) -> bool {
        self.connected.get()
    }

    /// Get connection status signal
    pub fn connected_signal(&self) -> ReadSignal<bool> {
        self.connected.read_only()
    }

    /// Get last error
    pub fn last_error(&self) -> ReadSignal<Option<String>> {
        self.last_error.read_only()
    }

    /// Subscribe to events
    pub fn subscribe(&self, event_type: &str) -> (WriteSignal<WsEvent>, ReadSignal<WsEvent>) {
        let initial = WsEvent {
            path: event_type.to_string(),
            data: serde_json::json!({}),
        };
        let (rx, tx): (ReadSignal<WsEvent>, WriteSignal<WsEvent>) = create_signal(initial);

        let mut listeners = self.event_listeners.write();
        listeners
            .entry(event_type.to_string())
            .or_insert_with(Vec::new)
            .push((tx, rx));

        (tx, rx)
    }

    /// Unsubscribe from events
    pub fn unsubscribe(&self, event_type: &str) {
        let mut listeners = self.event_listeners.write();
        listeners.remove(event_type);
    }
}

// =============================================================================
// API Client (HTTP-based control API)
// =============================================================================

#[derive(Clone)]
pub struct ApiClient {
    base_url: String,
    gateway: GatewayClient,
}

impl ApiClient {
    pub fn new(base_url: String, gateway_url: String) -> Self {
        Self {
            base_url,
            gateway: GatewayClient::new(gateway_url),
        }
    }

    pub fn gateway(&self) -> &GatewayClient {
        &self.gateway
    }

    /// Get the gateway WebSocket URL
    pub fn gateway_url(&self) -> String {
        self.gateway.url.clone()
    }

    // Health check
    pub async fn health(&self) -> Result<HealthSnapshot, String> {
        self.request_get("/health").await
    }

    // Status
    pub async fn status(&self) -> Result<StatusSummary, String> {
        self.request_get("/status").await
    }

    // Config
    pub async fn get_config(&self) -> Result<ConfigSnapshot, String> {
        self.request_get("/config").await
    }

    pub async fn update_config(&self, config: &str) -> Result<(), String> {
        self.request_post("/config", &config.to_string()).await
    }

    // Channels
    pub async fn get_channels_status(&self) -> Result<ChannelsStatusSnapshot, String> {
        self.request_get("/channels/status").await
    }

    // Sessions
    pub async fn get_sessions(&self, channel: Option<&str>) -> Result<SessionsListResult, String> {
        let url = match channel {
            Some(c) => format!("/sessions?channel={}", c),
            None => "/sessions".to_string(),
        };
        self.request_get(&url).await
    }

    // Cron
    pub async fn get_cron_jobs(&self) -> Result<Vec<CronJob>, String> {
        self.request_get("/cron/jobs").await
    }

    pub async fn create_cron_job(&self, job: &CronFormState) -> Result<CronJob, String> {
        self.request_post("/cron/jobs", job).await
    }

    pub async fn delete_cron_job(&self, id: &str) -> Result<(), String> {
        self.request_delete(&format!("/cron/jobs/{}", id)).await
    }

    // Nodes
    pub async fn get_nodes(&self) -> Result<Vec<NodeInfo>, String> {
        self.request_get("/nodes").await
    }

    // Agents
    pub async fn get_agents(&self) -> Result<AgentsListResult, String> {
        self.request_get("/agents").await
    }

    // Logs
    pub async fn get_logs(
        &self,
        level: Option<&str>,
        limit: Option<i32>,
    ) -> Result<Vec<LogEntry>, String> {
        let mut url = "/logs".to_string();
        if let Some(l) = level {
            url.push_str(&format!("?level={}", l));
        }
        if let Some(n) = limit {
            if level.is_some() {
                url.push_str(&format!("&limit={}", n));
            } else {
                url.push_str(&format!("?limit={}", n));
            }
        }
        self.request_get(&url).await
    }

    // Plugins
    pub async fn get_plugins(&self) -> Result<Vec<PluginStatus>, String> {
        self.request_get("/plugins").await
    }

    // Skills
    pub async fn get_skills(&self) -> Result<SkillStatusReport, String> {
        self.request_get("/skills").await
    }

    // Helper methods
    async fn request_get<T>(&self, path: &str) -> Result<T, String>
    where
        T: for<'de> Deserialize<'de>,
    {
        #[cfg(feature = "ssr")]
        {
            let url = format!("{}{}", self.base_url, path);
            let client = reqwest::Client::new();
            let response = client.get(&url).send().await.map_err(|e| e.to_string())?;
            if response.status().is_success() {
                response.json().await.map_err(|e| e.to_string())
            } else {
                Err(response.text().await.unwrap_or_else(|_| "Request failed".to_string()))
            }
        }
        #[cfg(not(feature = "ssr"))]
        {
            // Client-side fetch
            let window = web_sys::window().expect("no global `window` exists");
            let response_value = wasm_bindgen_futures::JsFuture::from(
                window.fetch_with_str(&format!("{}{}", self.base_url, path)),
            )
            .await
            .map_err(|e| format!("fetch error: {:?}", e))?;

            let response = web_sys::Response::from(response_value);
            if response.ok() {
                let json = wasm_bindgen_futures::JsFuture::from(
                    response.json().map_err(|e| format!("json error: {:?}", e))?,
                )
                .await
                .map_err(|e| format!("parse error: {:?}", e))?;
                serde_wasm_bindgen::from_value(json).map_err(|e| e.to_string())
            } else {
                Err(format!("HTTP {}", response.status()))
            }
        }
    }

    async fn request_post<T, B>(&self, path: &str, body: &B) -> Result<T, String>
    where
        T: for<'de> Deserialize<'de>,
        B: Serialize,
    {
        #[cfg(feature = "ssr")]
        {
            let url = format!("{}{}", self.base_url, path);
            let client = reqwest::Client::new();
            let response = client
                .post(&url)
                .json(body)
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if response.status().is_success() {
                response.json().await.map_err(|e| e.to_string())
            } else {
                Err(response.text().await.unwrap_or_else(|_| "Request failed".to_string()))
            }
        }
        #[cfg(not(feature = "ssr"))]
        {
            let json_body = serde_json::to_string(body).map_err(|e| e.to_string())?;
            let window = web_sys::window().expect("no global `window` exists");
            let opts = web_sys::RequestInit::new();
            opts.set_method("POST");
            opts.set_body(&wasm_bindgen::JsValue::from_str(&json_body));

            let request = web_sys::Request::new_with_str_and_init(
                &format!("{}{}", self.base_url, path),
                &opts,
            )
            .map_err(|e| format!("request error: {:?}", e))?;

            let response_value = wasm_bindgen_futures::JsFuture::from(window.fetch_with_request(&request))
                .await
                .map_err(|e| format!("fetch error: {:?}", e))?;

            let response = web_sys::Response::from(response_value);
            if response.ok() {
                let json = wasm_bindgen_futures::JsFuture::from(
                    response.json().map_err(|e| format!("json error: {:?}", e))?,
                )
                .await
                .map_err(|e| format!("parse error: {:?}", e))?;
                serde_wasm_bindgen::from_value(json).map_err(|e| e.to_string())
            } else {
                Err(format!("HTTP {}", response.status()))
            }
        }
    }

    async fn request_delete(&self, path: &str) -> Result<(), String> {
        #[cfg(feature = "ssr")]
        {
            let url = format!("{}{}", self.base_url, path);
            let client = reqwest::Client::new();
            client.delete(&url).send().await.map_err(|e| e.to_string())?;
            Ok(())
        }
        #[cfg(not(feature = "ssr"))]
        {
            let window = web_sys::window().expect("no global `window` exists");
            let opts = web_sys::RequestInit::new();
            opts.set_method("DELETE");

            let request = web_sys::Request::new_with_str_and_init(
                &format!("{}{}", self.base_url, path),
                &opts,
            )
            .map_err(|e| format!("request error: {:?}", e))?;

            let response_value = wasm_bindgen_futures::JsFuture::from(window.fetch_with_request(&request))
                .await
                .map_err(|e| format!("fetch error: {:?}", e))?;

            let response = web_sys::Response::from(response_value);
            if response.ok() {
                Ok(())
            } else {
                Err(format!("HTTP {}", response.status()))
            }
        }
    }
}

// =============================================================================
// Notification Types
// =============================================================================

/// Notification message
#[derive(Clone, Debug, PartialEq)]
pub struct Notification {
    pub id: u64,
    pub message: String,
    pub kind: NotificationKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NotificationKind {
    Info,
    Success,
    Warning,
    Error,
}

impl NotificationKind {
    /// Convert to CSS class string
    pub fn as_str(&self) -> &'static str {
        match self {
            NotificationKind::Info => "info",
            NotificationKind::Success => "success",
            NotificationKind::Warning => "warning",
            NotificationKind::Error => "error",
        }
    }
}

// =============================================================================
// App State (Global State)
// =============================================================================

/// Global application state - shared between client and server
#[derive(Clone)]
pub struct AppState {
    /// API client
    pub api: ApiClient,
    /// Current notifications
    pub notifications: Arc<Mutex<VecDeque<Notification>>>,
    /// Connection status
    pub connected: Arc<Mutex<bool>>,
    /// Current page
    pub current_page: RwSignal<String>,
    /// Sidebar collapsed
    pub sidebar_collapsed: RwSignal<bool>,
    /// Theme
    pub theme: RwSignal<String>,
    /// Toast notifications
    pub toasts: RwSignal<Vec<Toast>>,
    /// Loading states
    pub loading: RwSignal<HashMap<String, bool>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Toast {
    pub id: String,
    pub message: String,
    pub kind: ToastKind,
    pub duration: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ToastKind {
    #[serde(rename = "info")]
    Info,
    #[serde(rename = "success")]
    Success,
    #[serde(rename = "warning")]
    Warning,
    #[serde(rename = "error")]
    Error,
}

impl ToString for ToastKind {
    fn to_string(&self) -> String {
        match self {
            ToastKind::Info => "info".to_string(),
            ToastKind::Success => "success".to_string(),
            ToastKind::Warning => "warning".to_string(),
            ToastKind::Error => "error".to_string(),
        }
    }
}

impl AppState {
    /// Create new app state
    pub fn new() -> Self {
        Self {
            api: ApiClient::new(
                "/api".to_string(),
                "/ws".to_string(),
            ),
            notifications: Arc::new(Mutex::new(VecDeque::new())),
            connected: Arc::new(Mutex::new(false)),
            current_page: RwSignal::new("dashboard".to_string()),
            sidebar_collapsed: RwSignal::new(false),
            theme: RwSignal::new("dark".to_string()),
            toasts: RwSignal::new(Vec::new()),
            loading: RwSignal::new(HashMap::new()),
        }
    }

    /// Add a notification
    pub fn add_notification(&self, message: String, kind: NotificationKind) {
        let id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;

        let mut notifications = self.notifications.lock();
        notifications.push_back(Notification { id, message, kind });
        if notifications.len() > 10 {
            notifications.pop_front();
        }
    }

    /// Get all notifications
    pub fn get_notifications(&self) -> Vec<Notification> {
        self.notifications.lock().clone().into_iter().collect()
    }

    /// Set connection status
    pub fn set_connected(&self, connected: bool) {
        *self.connected.lock() = connected;
    }

    /// Check if connected
    pub fn is_connected(&self) -> bool {
        *self.connected.lock()
    }

    /// Navigate to a page
    pub fn navigate(&self, page: &str) {
        self.current_page.set(page.to_string());
    }

    /// Show a toast notification
    pub fn toast(&self, message: &str, kind: ToastKind, duration: i32) {
        let id = Uuid::new_v4().to_string();
        let toast = Toast {
            id: id.clone(),
            message: message.to_string(),
            kind,
            duration,
        };
        let mut toasts = self.toasts.get();
        toasts.push(toast);
        self.toasts.set(toasts);

        // Auto-remove after duration
        #[cfg(not(feature = "ssr"))]
        {
            let toasts = self.toasts;
            let id = id.clone();
            wasm_bindgen_futures::spawn_local(async move {
                gloo_timers::future::TimeoutFuture::new(duration as u32).await;
                let mut t = toasts.get();
                t.retain(|toast| toast.id != id);
                toasts.set(t);
            });
        }
    }

    /// Remove a toast by id
    pub fn remove_toast(&self, id: &str) {
        let mut toasts = self.toasts.get();
        toasts.retain(|toast| toast.id != id);
        self.toasts.set(toasts);
    }

    /// Set loading state
    pub fn set_loading(&self, key: &str, loading: bool) {
        let mut loading_map = self.loading.get();
        if loading {
            loading_map.insert(key.to_string(), true);
        } else {
            loading_map.remove(key);
        }
        self.loading.set(loading_map);
    }

    /// Check if loading
    pub fn is_loading(&self, key: &str) -> bool {
        self.loading.get().contains_key(key)
    }

    /// Toggle sidebar
    pub fn toggle_sidebar(&self) {
        self.sidebar_collapsed.update(|collapsed| *collapsed = !*collapsed);
    }
}

/// Provider key for global state context
#[derive(Copy, Clone)]
pub struct AppStateProviderKey;

impl AppStateProviderKey {
    /// Get the global state from context
    pub fn global() -> AppState {
        expect_context::<AppState>()
    }
}

/// Provider component for app state
#[component]
pub fn AppStateProvider(children: Children) -> impl IntoView {
    let app_state = AppState::new();

    provide_context::<AppState>(app_state.clone());

    view! {
        {children()}
    }
}

/// Access global state
pub fn use_app_state() -> AppState {
    AppStateProviderKey::global()
}

/// Add notifications
pub fn use_notifications() -> impl Fn(String, NotificationKind) + Clone {
    let app_state = use_app_state();
    move |message: String, kind: NotificationKind| {
        app_state.add_notification(message, kind);
    }
}

// =============================================================================
// Resource Types (for React-like useResource) - DEPRECATED
// =============================================================================

/// Resource result wrapper - uses serde_json::Value to avoid trait bounds
#[deprecated(note = "Use create_signal with spawn_local instead")]
#[derive(Clone)]
pub struct ResourceResult {
    pub data: ReadSignal<Option<serde_json::Value>>,
    pub loading: ReadSignal<bool>,
    pub error: ReadSignal<Option<String>>,
}

#[deprecated(note = "Use create_signal with spawn_local instead")]
impl ResourceResult {
    /// Create a new resource result
    pub fn new(
        data: ReadSignal<Option<serde_json::Value>>,
        loading: ReadSignal<bool>,
        error: ReadSignal<Option<String>>,
    ) -> Self {
        Self {
            data,
            loading,
            error,
        }
    }

    /// Check if loading
    pub fn is_loading(&self) -> bool {
        self.loading.get()
    }

    /// Check if error
    pub fn is_error(&self) -> bool {
        self.error.get().is_some()
    }

    /// Get the data or fallback
    pub fn data_or(&self, fallback: serde_json::Value) -> serde_json::Value {
        self.data.with(|d| d.clone().unwrap_or(fallback))
    }

    /// Get the error signal
    pub fn error(&self) -> ReadSignal<Option<String>> {
        self.error
    }

    /// Trigger a refetch (no-op for deprecated type)
    pub fn refetch(&self) {}

    /// Get the loading signal
    pub fn loading(&self) -> ReadSignal<bool> {
        self.loading
    }

    /// Get the data signal
    pub fn data(&self) -> ReadSignal<Option<serde_json::Value>> {
        self.data
    }
}

/// Create a resource that fetches data (deprecated - use simple signals instead)
#[deprecated(note = "Use create_signal with spawn_local instead")]
pub fn use_resource<F, T, Fut>(_fetcher: F) -> ResourceResult
where
    F: Fn() -> Fut + Clone + 'static,
    T: Clone + 'static,
    Fut: std::future::Future<Output = Result<T, String>> + 'static,
{
    // Return a simple resource that doesn't fetch - pages should use manual signals
    let (data, _) = create_signal::<Option<serde_json::Value>>(None);
    let (loading, _) = create_signal(false);
    let (error, _) = create_signal::<Option<String>>(None);

    ResourceResult::new(data, loading, error)
}

// =============================================================================
// Plugin Status (for API)
// =============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginStatus {
    pub id: String,
    pub name: String,
    pub version: String,
    pub enabled: bool,
    pub status: String,
}

// Backward compatibility alias
pub type GlobalState = AppState;
pub type GlobalStateProviderKey = AppStateProviderKey;

/// Toast/Notification display component
#[component]
pub fn Notifications() -> impl IntoView {
    let app_state = use_app_state();
    let toasts = app_state.toasts;
    let app_state_clone = app_state.clone();

    view! {
        <div class="toast-container">
            {move || {
                toasts.get().into_iter().map(|toast| {
                    let toast_id = toast.id.clone();
                    let toast_message = toast.message.clone();
                    let toast_kind = toast.kind.clone();
                    let app_state_inner = app_state_clone.clone();
                    view! {
                        <div class={format!("toast toast-{}", toast_kind.to_string())}>
                            <span class="toast-message">{toast_message}</span>
                            <button
                                class="toast-close"
                                on:click=move |_| {
                                    app_state_inner.remove_toast(&toast_id);
                                }
                            >
                                "×"
                            </button>
                        </div>
                    }
                }).collect::<Vec<_>>()
            }}
        </div>
    }
}
