//! OpenClaw UI types ported to Rust
//!
//! This module contains TypeScript interfaces from OpenClaw UI converted to Rust
//! for use in the Tinyrobot admin interface.

use serde::{Deserialize, Serialize};
use chrono::{DateTime, Utc};
use uuid::Uuid;
use std::collections::HashMap;

// =============================================================================
// Channel Types
// =============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelsStatusSnapshot {
    pub ts: i64,
    pub channel_order: Vec<String>,
    pub channel_labels: HashMap<String, String>,
    pub channel_detail_labels: Option<HashMap<String, String>>,
    pub channel_system_images: Option<HashMap<String, String>>,
    pub channel_meta: Option<Vec<ChannelUiMetaEntry>>,
    pub channels: HashMap<String, serde_json::Value>,
    pub channel_accounts: HashMap<String, Vec<ChannelAccountSnapshot>>,
    pub channel_default_account_id: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelUiMetaEntry {
    pub id: String,
    pub label: String,
    pub detail_label: String,
    pub system_image: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelAccountSnapshot {
    pub account_id: String,
    pub name: Option<String>,
    pub enabled: Option<bool>,
    pub configured: Option<bool>,
    pub linked: Option<bool>,
    pub running: Option<bool>,
    pub connected: Option<bool>,
    pub reconnect_attempts: Option<i32>,
    pub last_connected_at: Option<i64>,
    pub last_error: Option<String>,
    pub last_start_at: Option<i64>,
    pub last_stop_at: Option<i64>,
    pub last_inbound_at: Option<i64>,
    pub last_outbound_at: Option<i64>,
    pub last_probe_at: Option<i64>,
    pub mode: Option<String>,
    pub dm_policy: Option<String>,
    pub allow_from: Option<Vec<String>>,
    pub token_source: Option<String>,
    pub bot_token_source: Option<String>,
    pub app_token_source: Option<String>,
    pub credential_source: Option<String>,
    pub audience_type: Option<String>,
    pub audience: Option<String>,
    pub webhook_path: Option<String>,
    pub webhook_url: Option<String>,
    pub base_url: Option<String>,
    pub allow_unmentioned_groups: Option<bool>,
    pub cli_path: Option<String>,
    pub db_path: Option<String>,
    pub port: Option<i32>,
    pub probe: Option<serde_json::Value>,
    pub audit: Option<serde_json::Value>,
    pub application: Option<serde_json::Value>,
}

// WhatsApp
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WhatsAppSelf {
    pub e164: Option<String>,
    pub jid: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WhatsAppDisconnect {
    pub at: i64,
    pub status: Option<i32>,
    pub error: Option<String>,
    pub logged_out: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WhatsAppStatus {
    pub configured: bool,
    pub linked: bool,
    pub auth_age_ms: Option<i64>,
    pub self_: Option<WhatsAppSelf>,
    pub running: bool,
    pub connected: bool,
    pub last_connected_at: Option<i64>,
    pub last_disconnect: Option<WhatsAppDisconnect>,
    pub reconnect_attempts: i32,
    pub last_message_at: Option<i64>,
    pub last_event_at: Option<i64>,
    pub last_error: Option<String>,
}

// Telegram
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelegramBot {
    pub id: Option<i64>,
    pub username: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelegramWebhook {
    pub url: Option<String>,
    pub has_custom_cert: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelegramProbe {
    pub ok: bool,
    pub status: Option<i32>,
    pub error: Option<String>,
    pub elapsed_ms: Option<i64>,
    pub bot: Option<TelegramBot>,
    pub webhook: Option<TelegramWebhook>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelegramStatus {
    pub configured: bool,
    pub token_source: Option<String>,
    pub running: bool,
    pub mode: Option<String>,
    pub last_start_at: Option<i64>,
    pub last_stop_at: Option<i64>,
    pub last_error: Option<String>,
    pub probe: Option<TelegramProbe>,
    pub last_probe_at: Option<i64>,
}

// Discord
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscordBot {
    pub id: Option<String>,
    pub username: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscordProbe {
    pub ok: bool,
    pub status: Option<i32>,
    pub error: Option<String>,
    pub elapsed_ms: Option<i64>,
    pub bot: Option<DiscordBot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscordStatus {
    pub configured: bool,
    pub token_source: Option<String>,
    pub running: bool,
    pub last_start_at: Option<i64>,
    pub last_stop_at: Option<i64>,
    pub last_error: Option<String>,
    pub probe: Option<DiscordProbe>,
    pub last_probe_at: Option<i64>,
}

// Google Chat
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleChatProbe {
    pub ok: bool,
    pub status: Option<i32>,
    pub error: Option<String>,
    pub elapsed_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleChatStatus {
    pub configured: bool,
    pub credential_source: Option<String>,
    pub audience_type: Option<String>,
    pub audience: Option<String>,
    pub webhook_path: Option<String>,
    pub webhook_url: Option<String>,
    pub running: bool,
    pub last_start_at: Option<i64>,
    pub last_stop_at: Option<i64>,
    pub last_error: Option<String>,
    pub probe: Option<GoogleChatProbe>,
    pub last_probe_at: Option<i64>,
}

// Slack
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlackBot {
    pub id: Option<String>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlackTeam {
    pub id: Option<String>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlackProbe {
    pub ok: bool,
    pub status: Option<i32>,
    pub error: Option<String>,
    pub elapsed_ms: Option<i64>,
    pub bot: Option<SlackBot>,
    pub team: Option<SlackTeam>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlackStatus {
    pub configured: bool,
    pub bot_token_source: Option<String>,
    pub app_token_source: Option<String>,
    pub running: bool,
    pub last_start_at: Option<i64>,
    pub last_stop_at: Option<i64>,
    pub last_error: Option<String>,
    pub probe: Option<SlackProbe>,
    pub last_probe_at: Option<i64>,
}

// Signal
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignalProbe {
    pub ok: bool,
    pub status: Option<i32>,
    pub error: Option<String>,
    pub elapsed_ms: Option<i64>,
    pub version: Option<String>,
}

// =============================================================================
// Chat Types
// =============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: String,
    pub role: MessageRole,
    pub content: String,
    pub timestamp: String,
    pub is_streaming: bool,
    pub tool_calls: Vec<ToolCall>,
    pub actions: Vec<MessageAction>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum MessageRole {
    #[serde(rename = "user")]
    User,
    #[serde(rename = "assistant")]
    Assistant,
    #[serde(rename = "system")]
    System,
    #[serde(rename = "tool")]
    Tool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
    pub status: ToolCallStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ToolCallStatus {
    #[serde(rename = "pending")]
    Pending,
    #[serde(rename = "in_progress")]
    InProgress,
    #[serde(rename = "completed")]
    Completed,
    #[serde(rename = "failed")]
    Failed(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum MessageAction {
    #[serde(rename = "copy")]
    Copy,
    #[serde(rename = "retry")]
    Retry,
    #[serde(rename = "edit")]
    Edit,
    #[serde(rename = "delete")]
    Delete,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatAttachment {
    pub id: String,
    pub name: String,
    pub content_type: String,
    pub size: i64,
    pub data: String, // Base64 encoded
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatQueueItem {
    pub id: String,
    pub content: String,
    pub attachments: Vec<ChatAttachment>,
    pub timestamp: i64,
}

// =============================================================================
// Config Types
// =============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigSnapshot {
    pub raw: String,
    pub schema_version: String,
    pub ui_hints: ConfigUiHints,
    pub issues: Vec<ConfigIssue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigUiHints {
    pub collapsed_sections: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigIssue {
    pub severity: IssueSeverity,
    pub path: Vec<String>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum IssueSeverity {
    #[serde(rename = "error")]
    Error,
    #[serde(rename = "warning")]
    Warning,
    #[serde(rename = "info")]
    Info,
}

// =============================================================================
// Cron Types
// =============================================================================

pub const CRON_CHANNEL_LAST: &str = "last";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CronJob {
    pub id: String,
    pub agent_id: String,
    pub cron_expr: String,
    pub description: String,
    pub enabled: bool,
    pub last_run_at: Option<i64>,
    pub next_run_at: Option<i64>,
    pub last_error: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CronStatus {
    pub next_wake_at_ms: Option<i64>,
    pub num_due: i32,
    pub num_pending: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CronRunLogEntry {
    pub id: String,
    pub job_id: String,
    pub started_at: i64,
    pub completed_at: Option<i64>,
    pub success: bool,
    pub output: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CronFormState {
    pub agent_id: String,
    pub cron_expr: String,
    pub description: String,
    pub enabled: bool,
    pub channel: String,
}

// =============================================================================
// Session Types
// =============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionsListResult {
    pub count: i32,
    pub sessions: Vec<SessionInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionInfo {
    pub id: String,
    pub agent_id: String,
    pub channel: String,
    pub status: SessionStatus,
    pub created_at: i64,
    pub updated_at: i64,
    pub message_count: i32,
    pub remote_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SessionStatus {
    #[serde(rename = "active")]
    Active,
    #[serde(rename = "ended")]
    Ended,
}

// =============================================================================
// Skill Types
// =============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillStatusReport {
    pub skills: Vec<SkillStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillStatus {
    pub id: String,
    pub name: String,
    pub version: String,
    pub enabled: bool,
    pub installed: bool,
    pub update_available: bool,
    pub description: Option<String>,
    pub author: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillMessage {
    pub message: String,
    pub kind: SkillMessageKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SkillMessageKind {
    #[serde(rename = "info")]
    Info,
    #[serde(rename = "success")]
    Success,
    #[serde(rename = "warning")]
    Warning,
    #[serde(rename = "error")]
    Error,
}

// =============================================================================
// Agent Types
// =============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentsListResult {
    pub agents: Vec<AgentInfo>,
    pub default_id: Option<String>,
}

impl Default for AgentsListResult {
    fn default() -> Self {
        Self {
            agents: Vec::new(),
            default_id: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentInfo {
    pub id: String,
    pub name: String,
    pub identity: Option<AgentIdentity>,
    pub channel: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentIdentity {
    pub name: Option<String>,
    pub avatar: Option<String>,
    pub avatar_url: Option<String>,
}

// =============================================================================
// Debug Types
// =============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusSummary {
    pub num_cpus: i32,
    pub cpu_usage: f64,
    pub memory_usage_bytes: i64,
    pub disk_usage_bytes: i64,
    pub num_goroutines: i32,
    pub num_webhooks: i32,
    pub num_agents: i32,
    pub num_channels: i32,
    pub num_sessions: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthSnapshot {
    pub healthy: bool,
    pub version: String,
    pub startup_time: String,
    pub uptime_secs: i64,
    pub cpu_usage: f64,
    pub memory_usage_bytes: i64,
    pub num_goroutines: i32,
    pub num_webhooks: i32,
}

// =============================================================================
// Log Types
// =============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub ts: i64,
    pub level: LogLevel,
    pub source: String,
    pub message: String,
    pub data: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum LogLevel {
    #[serde(rename = "debug")]
    Debug,
    #[serde(rename = "info")]
    Info,
    #[serde(rename = "warn")]
    Warn,
    #[serde(rename = "error")]
    Error,
}

// =============================================================================
// Node Types
// =============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeInfo {
    pub id: String,
    pub name: String,
    pub status: NodeStatus,
    pub last_seen_at: i64,
    pub version: Option<String>,
    pub addr: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum NodeStatus {
    #[serde(rename = "online")]
    Online,
    #[serde(rename = "offline")]
    Offline,
    #[serde(rename = "stale")]
    Stale,
}

// =============================================================================
// Presence Types
// =============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresenceEntry {
    pub session_key: String,
    pub agent_id: String,
    pub user_id: Option<String>,
    pub channel: String,
    pub remote_id: Option<String>,
    pub display_name: Option<String>,
    pub last_seen_at: i64,
}

// =============================================================================
// Exec Approval Types
// =============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecApprovalsSnapshot {
    pub gateway: ExecApprovalsFile,
    pub nodes: HashMap<String, ExecApprovalsFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecApprovalsFile {
    pub version: String,
    pub rules: Vec<ExecApprovalRule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecApprovalRule {
    pub id: String,
    pub name: String,
    pub pattern: String,
    pub policy: ExecApprovalPolicy,
    pub agent_ids: Vec<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ExecApprovalPolicy {
    #[serde(rename = "allow")]
    Allow,
    #[serde(rename = "prompt")]
    Prompt,
    #[serde(rename = "deny")]
    Deny,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecApprovalRequest {
    pub id: String,
    pub ts: i64,
    pub session_key: String,
    pub rule_id: String,
    pub command: String,
    pub args: Vec<String>,
    pub agent_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DevicePairingList {
    pub pairings: Vec<DevicePairing>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DevicePairing {
    pub id: String,
    pub name: String,
    pub model: String,
    pub created_at: i64,
    pub approved: bool,
    pub approved_at: Option<i64>,
}

// =============================================================================
// Resource Types
// =============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceInfo {
    pub path: String,
    pub size_bytes: i64,
    pub modified_at: i64,
    pub is_dir: bool,
    pub children: Option<Vec<ResourceInfo>>,
}

// =============================================================================
// Instance Types
// =============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstanceInfo {
    pub id: String,
    pub name: String,
    pub status: InstanceStatus,
    pub version: String,
    pub start_time: i64,
    pub memory_bytes: i64,
    pub cpu_percent: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum InstanceStatus {
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "stopped")]
    Stopped,
    #[serde(rename = "starting")]
    Starting,
}

// =============================================================================
// Canvas Types (Tinyrobot Unique)
// =============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CanvasTile {
    pub id: String,
    pub name: String,
    pub agent_id: String,
    pub model: Option<String>,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub status: TileStatus,
    pub draft: String,
    pub last_message: Option<String>,
    pub is_selected: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TileStatus {
    #[serde(rename = "idle")]
    Idle,
    #[serde(rename = "thinking")]
    Thinking,
    #[serde(rename = "acting")]
    Acting,
    #[serde(rename = "waiting")]
    Waiting,
    #[serde(rename = "error")]
    Error,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CanvasState {
    pub tiles: Vec<CanvasTile>,
    pub zoom: f64,
    pub pan_x: i32,
    pub pan_y: i32,
    pub selected_tile_id: Option<String>,
}

impl ToString for TileStatus {
    fn to_string(&self) -> String {
        match self {
            TileStatus::Idle => "idle".to_string(),
            TileStatus::Thinking => "thinking".to_string(),
            TileStatus::Acting => "acting".to_string(),
            TileStatus::Waiting => "waiting".to_string(),
            TileStatus::Error => "error".to_string(),
        }
    }
}
