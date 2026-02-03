//! Spotify Skill
//!
//! Terminal Spotify playback and search via spogo (preferred) or spotify_player.
//! Provides tools for playback control, search, and device management.

use serde_json::json;
use std::sync::Arc;
use tokio::process::Command;

use crate::tools::{Tool, ToolError, ToolOutput};

const SPOGO_NOT_FOUND_MSG: &str =
    "Neither spogo nor spotify_player is installed. Install spogo via: brew install spogo";

const SPOTIFY_PLAYER_NOT_FOUND_MSG: &str =
    "spotify_player not found. Install via: brew install spotify_player";

/// Check if spogo is available
async fn check_spogo_available() -> bool {
    Command::new("spogo")
        .arg("--version")
        .output()
        .await
        .ok()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Check if spotify_player is available
async fn check_spotify_player_available() -> bool {
    Command::new("spotify_player")
        .arg("--version")
        .output()
        .await
        .ok()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Execute spogo command
async fn exec_spogo_command(args: &[&str]) -> Result<ToolOutput, ToolError> {
    if !check_spogo_available().await {
        return Ok(ToolOutput::error(SPOGO_NOT_FOUND_MSG));
    }

    let output = Command::new("spogo")
        .args(args)
        .output()
        .await
        .map_err(|e| ToolError::ExecutionError(format!("Failed to execute spogo: {}", e)))?;

    if output.status.success() {
        Ok(ToolOutput::success(String::from_utf8_lossy(&output.stdout).to_string()))
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Ok(ToolOutput::error(format!("spogo error: {}", stderr)))
    }
}

/// Execute spotify_player command
async fn exec_spotify_player_command(args: &[&str]) -> Result<ToolOutput, ToolError> {
    if !check_spotify_player_available().await {
        return Ok(ToolOutput::error(SPOTIFY_PLAYER_NOT_FOUND_MSG));
    }

    let output = Command::new("spotify_player")
        .args(args)
        .output()
        .await
        .map_err(|e| ToolError::ExecutionError(format!("Failed to execute spotify_player: {}", e)))?;

    if output.status.success() {
        Ok(ToolOutput::success(String::from_utf8_lossy(&output.stdout).to_string()))
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Ok(ToolOutput::error(format!("spotify_player error: {}", stderr)))
    }
}

/// Spotify status
pub struct SpotifyStatusTool;

impl Tool for SpotifyStatusTool {
    fn name(&self) -> &str {
        "spotify_status"
    }

    fn description(&self) -> &str {
        "Get current Spotify playback status (track, artist, progress, etc.)."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {}
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("music")
    }

    fn execute(
        &self,
        _params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            // Try spogo first, then fall back to spotify_player
            if check_spogo_available().await {
                exec_spogo_command(&["status"]).await
            } else {
                exec_spotify_player_command(&["playback", "status"]).await
            }
        })
    }
}

/// Spotify search
pub struct SpotifySearchTool;

impl Tool for SpotifySearchTool {
    fn name(&self) -> &str {
        "spotify_search"
    }

    fn description(&self) -> &str {
        "Search for tracks, albums, artists, or playlists on Spotify."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "Search query"
                },
                "type": {
                    "type": "string",
                    "description": "Search type",
                    "enum": ["track", "album", "artist", "playlist"],
                    "default": "track"
                },
                "limit": {
                    "type": "integer",
                    "description": "Maximum number of results",
                    "default": 10
                }
            },
            "required": ["query"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("music")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let query = params
                .get("query")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("query parameter required".to_string()))?;

            let search_type = params
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("track");

            let limit = params
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(10);

            // Try spogo first
            if check_spogo_available().await {
                let args = &["search", search_type, &query];
                let output = exec_spogo_command(args).await?;
                return Ok(output);
            }

            // Fall back to spotify_player
            let args = &["search", &query, "--type", search_type, "--limit", &limit.to_string()];
            exec_spotify_player_command(args).await
        })
    }
}

/// Spotify playback control (play/pause)
pub struct SpotifyPlayPauseTool;

impl Tool for SpotifyPlayPauseTool {
    fn name(&self) -> &str {
        "spotify_play_pause"
    }

    fn description(&self) -> &str {
        "Toggle Spotify playback (play if paused, pause if playing)."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {}
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn category(&self) -> Option<&str> {
        Some("music")
    }

    fn execute(
        &self,
        _params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            if check_spogo_available().await {
                exec_spogo_command(&["play", "pause"]).await
            } else {
                exec_spotify_player_command(&["playback", "toggle"]).await
            }
        })
    }
}

/// Spotify next track
pub struct SpotifyNextTool;

impl Tool for SpotifyNextTool {
    fn name(&self) -> &str {
        "spotify_next"
    }

    fn description(&self) -> &str {
        "Skip to the next track."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {}
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn category(&self) -> Option<&str> {
        Some("music")
    }

    fn execute(
        &self,
        _params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            if check_spogo_available().await {
                exec_spogo_command(&["play", "next"]).await
            } else {
                exec_spotify_player_command(&["playback", "next"]).await
            }
        })
    }
}

/// Spotify previous track
pub struct SpotifyPrevTool;

impl Tool for SpotifyPrevTool {
    fn name(&self) -> &str {
        "spotify_prev"
    }

    fn description(&self) -> &str {
        "Go to the previous track."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {}
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn category(&self) -> Option<&str> {
        Some("music")
    }

    fn execute(
        &self,
        _params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            if check_spogo_available().await {
                exec_spogo_command(&["play", "prev"]).await
            } else {
                exec_spotify_player_command(&["playback", "previous"]).await
            }
        })
    }
}

/// List Spotify devices
pub struct SpotifyDevicesTool;

impl Tool for SpotifyDevicesTool {
    fn name(&self) -> &str {
        "spotify_devices"
    }

    fn description(&self) -> &str {
        "List available Spotify Connect devices."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {}
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("music")
    }

    fn execute(
        &self,
        _params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            if check_spogo_available().await {
                exec_spogo_command(&["device", "list"]).await
            } else {
                exec_spotify_player_command(&["device", "list"]).await
            }
        })
    }
}

/// Set Spotify device
pub struct SpotifyDeviceSetTool;

impl Tool for SpotifyDeviceSetTool {
    fn name(&self) -> &str {
        "spotify_device_set"
    }

    fn description(&self) -> &str {
        "Set the active Spotify Connect device for playback."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "device": {
                    "type": "string",
                    "description": "Device name or ID"
                }
            },
            "required": ["device"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn category(&self) -> Option<&str> {
        Some("music")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let device = params
                .get("device")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("device parameter required".to_string()))?;

            if check_spogo_available().await {
                let args = &["device", "set", device];
                exec_spogo_command(args).await
            } else {
                let args = &["device", "connect", device];
                exec_spotify_player_command(args).await
            }
        })
    }
}

/// Play a URI
pub struct SpotifyPlayTool;

impl Tool for SpotifyPlayTool {
    fn name(&self) -> &str {
        "spotify_play"
    }

    fn description(&self) -> &str {
        "Play a specific track, album, playlist, or artist by URI or search query."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "uri": {
                    "type": "string",
                    "description": "Spotify URI (spotify:track:...) or search query"
                }
            },
            "required": ["uri"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn category(&self) -> Option<&str> {
        Some("music")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let uri = params
                .get("uri")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("uri parameter required".to_string()))?;

            if check_spogo_available().await {
                let args = &["play", uri];
                exec_spogo_command(args).await
            } else {
                let args = &["playback", "play", uri];
                exec_spotify_player_command(args).await
            }
        })
    }
}

/// Export all tools as a module
pub mod skill_tools {
    use super::*;

    /// Get all Spotify tools
    pub fn tools() -> Vec<Arc<dyn Tool>> {
        vec![
            Arc::new(SpotifyStatusTool),
            Arc::new(SpotifySearchTool),
            Arc::new(SpotifyPlayPauseTool),
            Arc::new(SpotifyNextTool),
            Arc::new(SpotifyPrevTool),
            Arc::new(SpotifyDevicesTool),
            Arc::new(SpotifyDeviceSetTool),
            Arc::new(SpotifyPlayTool),
        ]
    }
}
