//! WebSocket client for real-time updates
//!
//! Connects to the bot's /ws endpoint for real-time status updates,
//! metrics, and notifications.

use leptos::prelude::*;
use crate::ui::state::{NotificationKind, GlobalState};
use gloo_timers::callback::Interval;
use leptos::logging::log;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use web_sys::WebSocket;

/// WebSocket message types
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsMessage {
    /// Connection established
    Connected { state_version: u64 },
    /// Status update
    StatusUpdate { status: crate::ui::api::SystemStatus },
    /// Metrics update
    MetricsUpdate { metrics: crate::ui::api::Metrics },
    /// Plugin event
    PluginEvent { plugin_id: String, event: String, data: serde_json::Value },
    /// Channel event
    ChannelEvent { channel_id: String, event: String, data: serde_json::Value },
    /// Notification
    Notification { message: String, kind: String },
    /// Error
    Error { message: String },
    /// Ping/pong
    Ping,
    Pong,
}

/// WebSocket client state
#[derive(Clone)]
pub struct WsClient {
    ws: Option<WebSocket>,
    state: GlobalState,
    reconnect_interval: Rc<RefCell<Option<Interval>>>,
    api_url: String,
    is_connected: bool,
}

impl WsClient {
    /// Create a new WebSocket client
    pub fn new(api_url: String) -> Self {
        Self {
            ws: None,
            state: GlobalState::new(),
            reconnect_interval: Rc::new(RefCell::new(None)),
            api_url,
            is_connected: false,
        }
    }

    /// Connect to the WebSocket endpoint
    pub fn connect(&mut self) {
        if self.is_connected {
            return;
        }

        let ws_url = format!("{}/ws", self.api_url.replace("/control", ""));
        log!("Connecting to WebSocket: {}", ws_url);

        let ws = WebSocket::new(&ws_url);
        match ws {
            Ok(socket) => {
                self.setup_socket(socket);
            }
            Err(e) => {
                log!("Failed to create WebSocket: {:?}", e);
                self.schedule_reconnect();
            }
        }
    }

    fn setup_socket(&mut self, ws: WebSocket) {
        let onmessage_callback = Closure::wrap(Box::new(move |event: web_sys::MessageEvent| {
            if let Some(data) = event.data().as_string() {
                Self::handle_message(&data);
            }
        }) as Box<dyn FnMut(web_sys::MessageEvent)>);

        let onerror_callback = Closure::wrap(Box::new(move || {
            log!("WebSocket error occurred");
            Self::set_disconnected();
        }) as Box<dyn FnMut()>);

        let onopen_callback = Closure::wrap(Box::new(move || {
            log!("WebSocket connected");
            Self::set_connected();
        }) as Box<dyn FnMut()>);

        let onclose_callback = Closure::wrap(Box::new(move |_: web_sys::CloseEvent| {
            log!("WebSocket closed");
            Self::set_disconnected();
        }) as Box<dyn FnMut(web_sys::CloseEvent)>);

        let ws_ref = Rc::new(RefCell::new(ws.clone()));
        if let Some(ws) = ws.dyn_ref::<web_sys::WebSocket>() {
            let _ = ws.set_onmessage(Some(onmessage_callback.as_ref().unchecked_ref()));
            let _ = ws.set_onerror(Some(onerror_callback.as_ref().unchecked_ref()));
            let _ = ws.set_onopen(Some(onopen_callback.as_ref().unchecked_ref()));
            let _ = ws.set_onclose(Some(onclose_callback.as_ref().unchecked_ref()));
        }

        self.ws = Some(ws);
    }

    fn handle_message(data: &str) {
        match serde_json::from_str::<serde_json::Value>(data) {
            Ok(msg) => {
                let event = msg.get("event").and_then(|e| e.as_str()).unwrap_or("unknown");

                match event {
                    "status.update" => {
                        // Handle status update - could update global state
                        log!("Status update received");
                    }
                    "metrics.update" => {
                        // Handle metrics update
                        log!("Metrics update received");
                    }
                    "plugin.event" => {
                        log!("Plugin event received");
                    }
                    "channel.event" => {
                        log!("Channel event received");
                    }
                    "notification" => {
                        let message = msg.get("payload")
                            .and_then(|p| p.get("message"))
                            .and_then(|m| m.as_str())
                            .unwrap_or("Notification");
                        log!("Notification: {}", message);
                    }
                    "error" => {
                        let error = msg.get("payload")
                            .and_then(|p| p.get("message"))
                            .and_then(|m| m.as_str())
                            .unwrap_or("Unknown error");
                        log!("WebSocket error: {}", error);
                    }
                    _ => {
                        log!("Unknown WebSocket event: {}", event);
                    }
                }
            }
            Err(e) => {
                log!("Failed to parse WebSocket message: {:?}", e);
            }
        }
    }

    fn set_connected() {
        log!("WebSocket connected");
    }

    fn set_disconnected() {
        log!("WebSocket disconnected");
    }

    fn schedule_reconnect(&self) {
        log!("Scheduling WebSocket reconnect in 5 seconds...");
    }

    /// Disconnect from the WebSocket
    pub fn disconnect(&mut self) {
        if let Some(ws) = self.ws.take() {
            let _ = ws.close();
        }
        self.is_connected = false;
    }

    /// Check if connected
    pub fn is_connected(&self) -> bool {
        self.is_connected
    }
}

/// Use WebSocket connection
pub fn use_websocket() -> WsClient {
    let state = use_context::<GlobalState>()
        .expect("GlobalState not found in context");

    let api_url = state.api.gateway_url();
    WsClient::new(api_url)
}
