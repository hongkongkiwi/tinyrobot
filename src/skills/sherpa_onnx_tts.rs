//! Sherpa ONNX TTS Skill
//!
//! Local text-to-speech using sherpa-onnx offline engine.
//! Provides tools to synthesize speech with various voice models.

use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::fs;
use tokio::process::Command;

use crate::tools::{Tool, ToolError, ToolOutput};

const SHERPA_ONNX_NOT_CONFIGURED_MSG: &str =
    "Sherpa ONNX is not configured. Set SHERPA_ONNX_RUNTIME_DIR and SHERPA_ONNX_MODEL_DIR environment variables.";

/// Sherpa ONNX configuration
#[derive(Debug, Clone)]
pub struct SherpaOnnxConfig {
    /// Path to sherpa-onnx runtime directory
    pub runtime_dir: PathBuf,
    /// Path to voice model directory
    pub model_dir: PathBuf,
    /// Path to sherpa-onnx binary
    pub binary_path: PathBuf,
}

impl SherpaOnnxConfig {
    /// Load config from environment
    pub fn load() -> Self {
        let runtime_p = shellexpand::tilde("~/.openclaw/tools/sherpa-onnx-tts/runtime");
        let runtime_dir = std::env::var("SHERPA_ONNX_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(runtime_p.as_ref()));

        let model_p = shellexpand::tilde("~/.openclaw/tools/sherpa-onnx-tts/models");
        let model_dir = std::env::var("SHERPA_ONNX_MODEL_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(model_p.as_ref()));

        // Find the sherpa-onnx binary
        let binary_path = runtime_dir.join(if cfg!(target_os = "windows") {
            "sherpa-onnx.exe"
        } else if cfg!(target_os = "macos") {
            "sherpa-onnx"
        } else {
            "sherpa-onnx"
        });

        Self {
            runtime_dir,
            model_dir,
            binary_path,
        }
    }

    /// Check if configured
    pub fn is_configured(&self) -> bool {
        self.binary_path.exists()
    }
}

/// Execute sherpa-onnx command
async fn exec_sherpa_command(
    args: &[&str],
    config: &SherpaOnnxConfig,
) -> Result<ToolOutput, String> {
    if !config.is_configured() {
        return Ok(ToolOutput::error(SHERPA_ONNX_NOT_CONFIGURED_MSG));
    }

    let output = Command::new(&config.binary_path)
        .args(args)
        .output()
        .await
        .map_err(|e| format!("Failed to execute sherpa-onnx: {}", e))?;

    if output.status.success() {
        Ok(ToolOutput::success(String::from_utf8_lossy(&output.stdout).to_string()))
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Ok(ToolOutput::error(format!("sherpa-onnx error: {}", stderr)))
    }
}

/// Synthesize speech from text
pub struct SherpaOnnxTtsTool;

impl Tool for SherpaOnnxTtsTool {
    fn name(&self) -> &str {
        "sherpa_onnx_tts"
    }

    fn description(&self) -> &str {
        "Synthesize speech from text using local Sherpa ONNX TTS engine. Returns audio file path."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "text": {
                    "type": "string",
                    "description": "Text to synthesize"
                },
                "output": {
                    "type": "string",
                    "description": "Output file path for the audio (wav format)",
                    "default": "/tmp/tts_output.wav"
                },
                "model_file": {
                    "type": "string",
                    "description": "Specific ONNX model file to use (optional)"
                }
            },
            "required": ["text"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("audio")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let config = SherpaOnnxConfig::load();
            let text = params
                .get("text")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("text parameter required".to_string()))?;

            let output = params
                .get("output")
                .and_then(|v| v.as_str())
                .unwrap_or("/tmp/tts_output.wav");

            let mut args = vec!["--text", text, "-o", output];

            // Set model directory
            args.push("--model-dir");
            let model_dir_str = config.model_dir.to_string_lossy();
            args.push(model_dir_str.as_ref());

            // Add model file if specified
            if let Some(model_file) = params.get("model_file").and_then(|v| v.as_str()) {
                args.push("--model-file");
                args.push(model_file);
            }

            let output = exec_sherpa_command(&args, &config).await?;

            if output.success {
                // Try to read the output file path from content
                let output_path = PathBuf::from(output.content.trim());
                // Also return the audio as base64 if it's small enough
                if let Ok(audio_bytes) = fs::read(&output_path).await {
                    let base64_audio = base64::Engine::encode(
                        &base64::engine::general_purpose::STANDARD,
                        &audio_bytes,
                    );
                    Ok(ToolOutput::success(format!(
                        "{}|base64:{}",
                        output.content,
                        base64_audio
                    )))
                } else {
                    Ok(output)
                }
            } else {
                Ok(output)
            }
        })
    }
}

/// List available voices/models
pub struct SherpaOnnxVoicesTool;

impl Tool for SherpaOnnxVoicesTool {
    fn name(&self) -> &str {
        "sherpa_onnx_voices"
    }

    fn description(&self) -> &str {
        "List available Sherpa ONNX TTS voices/models."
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
        Some("audio")
    }

    fn execute(
        &self,
        _params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let config = SherpaOnnxConfig::load();

            // List models directory
            let mut voices = Vec::new();

            if let Ok(entries) = fs::read_dir(&config.model_dir).await {
                let mut entries = entries;
                while let Some(entry) = entries.next_entry().await? {
                    if entry.path().is_dir() {
                        if let Some(name) = entry.path().file_name().map(|n| n.to_string_lossy().to_string()) {
                            voices.push(name);
                        }
                    }
                }
            }

            let result = json!({
                "model_dir": config.model_dir.to_string_lossy().to_string(),
                "available_voices": voices
            });

            Ok(ToolOutput::success(result.to_string()))
        })
    }
}

/// Check Sherpa ONNX status
pub struct SherpaOnnxStatusTool;

impl Tool for SherpaOnnxStatusTool {
    fn name(&self) -> &str {
        "sherpa_onnx_status"
    }

    fn description(&self) -> &str {
        "Check if Sherpa ONNX TTS is properly configured and available."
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
        Some("audio")
    }

    fn execute(
        &self,
        _params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let config = SherpaOnnxConfig::load();

            let status = json!({
                "configured": config.is_configured(),
                "runtime_dir": config.runtime_dir.to_string_lossy().to_string(),
                "model_dir": config.model_dir.to_string_lossy().to_string(),
                "binary_path": config.binary_path.to_string_lossy().to_string(),
                "binary_exists": config.binary_path.exists(),
                "model_dir_exists": config.model_dir.exists()
            });

            Ok(ToolOutput::success(status.to_string()))
        })
    }
}

/// Export all tools as a module
pub mod skill_tools {
    use super::*;

    /// Get all Sherpa ONNX TTS tools
    pub fn tools() -> Vec<Arc<dyn Tool>> {
        vec![
            Arc::new(SherpaOnnxTtsTool),
            Arc::new(SherpaOnnxVoicesTool),
            Arc::new(SherpaOnnxStatusTool),
        ]
    }
}
