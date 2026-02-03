//! tinyrobot library
//!
//! This library provides the core functionality for the tinyrobot server,
//! including HTTP/WebSocket servers, plugin system, and channel management.

#![allow(dead_code)]
#![allow(unused_imports)]

// Memory allocator configuration
// Use mimalloc by default for better performance
#[cfg(feature = "mimalloc")]
use mimalloc::MiMalloc;

#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

#[cfg(feature = "jemalloc")]
use tikv_jemallocator::Jemalloc;

#[cfg(feature = "jemalloc")]
#[global_allocator]
static GLOBAL: Jemalloc = Jemalloc;

pub mod agent;
pub mod ai;
pub mod api;
pub mod audit;
pub mod auth;
pub mod autoreply;
pub mod browser;
pub mod canvas;
pub mod channels;
pub mod cli;
pub mod config;
pub mod context;
pub mod cost;
pub mod credentials;
pub mod cron;
pub mod db;
pub mod devices;
pub mod discovery;
pub mod exec;
pub mod extensions;
pub mod flows;
pub mod gateway;
pub mod guardrails;
pub mod heartbeat;
pub mod hooks;
pub mod links;
pub mod llm;
pub mod logging;
pub mod mcp;
pub mod media;
pub mod memory;
pub mod messages;
pub mod metrics;
pub mod migrations;
pub mod net;
pub mod nodes;
pub mod notifications;
pub mod os;
pub mod pairing;
pub mod plugins;
pub mod polls;
pub mod quiet_hours;
pub mod reminders;
pub mod security;
pub mod server;
pub mod sessions;
pub mod skills;
pub mod studio;
pub mod tailscale;
pub mod tls;
pub mod tools;
pub mod tracing;
pub mod tts;
pub mod ui;
pub mod usage;
pub mod voice;

// Sandbox module for agent isolation using Docker containers
#[cfg(feature = "sandbox")]
pub mod sandbox;

// Re-exports for convenient access
pub use net::mcp::{
    server_info, CallToolRequest, CallToolResponse, Content, ErrorResponse, ImplementationInfo,
    ListToolsRequest, McpServer, Prompt, Request, RequestId, Resource, Response, Tool, ToolOutput,
    MCP_VERSION, SERVER_VERSION,
};
pub use net::mcp_http::{create_mcp_router, McpHttpConfig, McpHttpState};
pub use net::mcp_ws::{create_mcp_ws_router, McpSseEvent, McpWsState};
