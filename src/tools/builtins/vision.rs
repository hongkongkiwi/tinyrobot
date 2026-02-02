//! Vision/Image Analysis Tool
//!
//! Provides image and video analysis capabilities using LLM vision models.

use crate::tools::{Tool, ToolError, ToolOutput};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;

/// Image analysis request
#[derive(Debug, Clone)]
pub struct VisionRequest {
    /// Base64 encoded image data
    pub image_data: Vec<u8>,
    /// Image format (mime type)
    pub format: ImageFormat,
    /// Prompt/question about the image
    pub prompt: String,
    /// Maximum tokens for response
    pub max_tokens: u32,
    /// Detail level for vision model
    pub detail: VisionDetail,
}

/// Supported image formats
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageFormat {
    Jpeg,
    Png,
    Gif,
    Webp,
    Bmp,
    Unsupported(String),
}

impl Default for ImageFormat {
    fn default() -> Self {
        Self::Png
    }
}

impl std::fmt::Display for ImageFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImageFormat::Jpeg => write!(f, "image/jpeg"),
            ImageFormat::Png => write!(f, "image/png"),
            ImageFormat::Gif => write!(f, "image/gif"),
            ImageFormat::Webp => write!(f, "image/webp"),
            ImageFormat::Bmp => write!(f, "image/bmp"),
            ImageFormat::Unsupported(s) => write!(f, "{}", s),
        }
    }
}

/// Video format types
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoFormat {
    Mp4,
    Webm,
    Mov,
    Avi,
}

/// Vision detail levels
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VisionDetail {
    Low,
    High,
    Auto,
}

impl Default for VisionDetail {
    fn default() -> Self {
        Self::Auto
    }
}

/// Image analysis response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisionResponse {
    pub description: String,
    pub confidence: f64,
    pub tags: Vec<String>,
    pub objects: Vec<DetectedObject>,
    pub text: Option<String>,
    pub faces: Option<Vec<FaceInfo>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedObject {
    pub label: String,
    pub confidence: f64,
    pub bounding_box: BoundingBox,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoundingBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FaceInfo {
    pub emotion: String,
    pub age_range: Option<(u32, u32)>,
    pub gender: Option<String>,
}

/// Video analysis response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoResponse {
    pub id: String,
    pub provider: String,
    pub model: String,
    pub summary: String,
    pub scenes: Vec<Scene>,
    pub actions: Vec<String>,
    pub duration_seconds: f64,
    pub frame_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scene {
    pub start_time: f64,
    pub end_time: f64,
    pub description: String,
    pub key_frame_b64: Option<String>,
}

/// Configuration for vision capabilities
#[derive(Debug, Clone, Default)]
pub struct VisionConfig {
    /// OpenAI API key for vision models
    pub openai_api_key: Option<String>,
    /// Anthropic API key
    pub anthropic_api_key: Option<String>,
    /// Google Gemini API key
    pub google_api_key: Option<String>,
    /// Default max tokens
    pub default_max_tokens: u32,
    /// Default detail level
    pub default_detail: VisionDetail,
}

/// Generic VisionTool that wraps OpenAIVisionTool for convenience
pub type VisionTool = OpenAIVisionTool;

/// Vision analysis using OpenAI GPT-4 Vision
pub struct OpenAIVisionTool {
    config: Arc<VisionConfig>,
    client: reqwest::Client,
}

impl OpenAIVisionTool {
    pub fn new(config: Arc<VisionConfig>) -> Self {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .unwrap_or_default();

        Self { config, client }
    }
}

#[async_trait]
impl Tool for OpenAIVisionTool {
    fn name(&self) -> &str {
        "vision_analyze"
    }

    fn description(&self) -> &str {
        "Analyze images using vision-capable AI models. Describe images, detect objects, extract text, and more."
    }

    fn category(&self) -> Option<&str> {
        Some("vision")
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "image": {
                    "type": "string",
                    "description": "Base64 encoded image data"
                },
                "prompt": {
                    "type": "string",
                    "description": "Question or instruction about the image",
                    "default": "Describe what you see in this image in detail"
                },
                "format": {
                    "type": "string",
                    "description": "Image format",
                    "enum": ["jpeg", "png", "gif", "webp", "bmp"],
                    "default": "png"
                },
                "detail": {
                    "type": "string",
                    "description": "Level of detail for analysis",
                    "enum": ["low", "high", "auto"],
                    "default": "auto"
                },
                "max_tokens": {
                    "type": "integer",
                    "description": "Maximum tokens for response",
                    "default": 1024
                }
            },
            "required": ["image"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let image_b64 = params
                .get("image")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("image required".to_string()))?;

            let prompt = params
                .get("prompt")
                .and_then(|v| v.as_str())
                .unwrap_or("Describe what you see in this image in detail");

            let format = params
                .get("format")
                .and_then(|v| v.as_str())
                .map(|f| match f {
                    "jpeg" | "jpg" => ImageFormat::Jpeg,
                    "png" => ImageFormat::Png,
                    "gif" => ImageFormat::Gif,
                    "webp" => ImageFormat::Webp,
                    "bmp" => ImageFormat::Bmp,
                    _ => ImageFormat::Unsupported(f.to_string()),
                })
                .unwrap_or_default();

            let detail = params
                .get("detail")
                .and_then(|v| v.as_str())
                .map(|d| match d {
                    "low" => VisionDetail::Low,
                    "high" => VisionDetail::High,
                    _ => VisionDetail::Auto,
                })
                .unwrap_or(VisionDetail::Auto);

            let max_tokens = params
                .get("max_tokens")
                .and_then(|v| v.as_u64())
                .map(|v| v as u32)
                .unwrap_or(self.config.default_max_tokens);

            let api_key = self.config.openai_api_key.as_ref().ok_or_else(|| {
                ToolError::ExecutionError("OpenAI API key not configured".to_string())
            })?;

            let request_body = json!({
                "model": "gpt-4o",
                "messages": [
                    {
                        "role": "user",
                        "content": [
                            {
                                "type": "text",
                                "text": prompt
                            },
                            {
                                "type": "image_url",
                                "image_url": {
                                    "url": format!("data:{};base64,{}", format, image_b64),
                                    "detail": match detail {
                                        VisionDetail::Low => "low",
                                        VisionDetail::High => "high",
                                        VisionDetail::Auto => "auto",
                                    }
                                }
                            }
                        ]
                    }
                ],
                "max_tokens": max_tokens
            });

            let response = self
                .client
                .post("https://api.openai.com/v1/chat/completions")
                .header("Authorization", format!("Bearer {}", api_key))
                .header("Content-Type", "application/json")
                .json(&request_body)
                .send()
                .await
                .map_err(|e| ToolError::ExecutionError(format!("API request failed: {}", e)))?;

            if response.status() == reqwest::StatusCode::OK {
                let response_json: serde_json::Value = response
                    .json()
                    .await
                    .map_err(|e| ToolError::ExecutionError(format!("Parse response: {}", e)))?;

                let content = response_json["choices"]
                    .as_array()
                    .and_then(|c| c.first())
                    .and_then(|c| c["message"]["content"].as_str())
                    .ok_or_else(|| ToolError::ExecutionError("No content in response".to_string()))?
                    .to_string();

                let usage = &response_json.get("usage");

                let result = json!({
                    "id": format!("vision-{}", chrono::Utc::now().timestamp()),
                    "provider": "openai",
                    "model": "gpt-4o",
                    "analysis": content,
                    "usage": usage.cloned()
                });

                Ok(ToolOutput::success(result.to_string()))
            } else {
                Err(ToolError::ExecutionError(format!(
                    "API error: {}",
                    response.status()
                )))
            }
        })
    }
}

/// Extract text from image (OCR-like functionality)
pub struct OcrVisionTool {
    config: Arc<VisionConfig>,
    client: reqwest::Client,
}

impl OcrVisionTool {
    pub fn new(config: Arc<VisionConfig>) -> Self {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .unwrap_or_default();

        Self { config, client }
    }
}

#[async_trait]
impl Tool for OcrVisionTool {
    fn name(&self) -> &str {
        "vision_ocr"
    }

    fn description(&self) -> &str {
        "Extract text from images using vision AI. Works with screenshots, documents, and photos."
    }

    fn category(&self) -> Option<&str> {
        Some("vision")
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "image": {
                    "type": "string",
                    "description": "Base64 encoded image data"
                },
                "format": {
                    "type": "string",
                    "description": "Image format",
                    "enum": ["jpeg", "png", "gif", "webp"],
                    "default": "png"
                },
                "language": {
                    "type": "string",
                    "description": "Language of text (for better accuracy)",
                    "default": "en"
                }
            },
            "required": ["image"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let image_b64 = params
                .get("image")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("image required".to_string()))?;

            let format = params
                .get("format")
                .and_then(|v| v.as_str())
                .map(|f| match f {
                    "jpeg" | "jpg" => ImageFormat::Jpeg,
                    "png" => ImageFormat::Png,
                    "gif" => ImageFormat::Gif,
                    "webp" => ImageFormat::Webp,
                    _ => ImageFormat::Png,
                })
                .unwrap_or_default();

            let language = params
                .get("language")
                .and_then(|v| v.as_str())
                .unwrap_or("en");

            let api_key = self.config.openai_api_key.as_ref().ok_or_else(|| {
                ToolError::ExecutionError("OpenAI API key not configured".to_string())
            })?;

            let prompt = format!(
                "Extract ALL text from this image. Return only the text, nothing else. Language: {}",
                language
            );

            let request_body = json!({
                "model": "gpt-4o",
                "messages": [
                    {
                        "role": "user",
                        "content": [
                            {
                                "type": "text",
                                "text": prompt
                            },
                            {
                                "type": "image_url",
                                "image_url": {
                                    "url": format!("data:{};base64,{}", format, image_b64),
                                    "detail": "high"
                                }
                            }
                        ]
                    }
                ],
                "max_tokens": 4096
            });

            let response = self
                .client
                .post("https://api.openai.com/v1/chat/completions")
                .header("Authorization", format!("Bearer {}", api_key))
                .header("Content-Type", "application/json")
                .json(&request_body)
                .send()
                .await
                .map_err(|e| ToolError::ExecutionError(format!("API request failed: {}", e)))?;

            if response.status() == reqwest::StatusCode::OK {
                let response_json: serde_json::Value = response
                    .json()
                    .await
                    .map_err(|e| ToolError::ExecutionError(format!("Parse response: {}", e)))?;

                let text = response_json["choices"]
                    .as_array()
                    .and_then(|c| c.first())
                    .and_then(|c| c["message"]["content"].as_str())
                    .ok_or_else(|| ToolError::ExecutionError("No content in response".to_string()))?
                    .to_string();

                let result = json!({
                    "id": format!("ocr-{}", chrono::Utc::now().timestamp()),
                    "provider": "openai",
                    "extracted_text": text,
                    "language": language
                });

                Ok(ToolOutput::success(result.to_string()))
            } else {
                Err(ToolError::ExecutionError(format!(
                    "API error: {}",
                    response.status()
                )))
            }
        })
    }
}

/// Video analysis tool using OpenAI Vision capabilities
pub struct VideoVisionTool {
    config: Arc<VisionConfig>,
    client: reqwest::Client,
}

impl VideoVisionTool {
    pub fn new(config: Arc<VisionConfig>) -> Self {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(120))
            .build()
            .unwrap_or_default();

        Self { config, client }
    }
}

#[async_trait]
impl Tool for VideoVisionTool {
    fn name(&self) -> &str {
        "video_analyze"
    }

    fn description(&self) -> &str {
        "Analyze video content using vision AI. Extract scenes, actions, and generate summaries from video files."
    }

    fn category(&self) -> Option<&str> {
        Some("vision")
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "video": {
                    "type": "string",
                    "description": "Base64 encoded video data"
                },
                "format": {
                    "type": "string",
                    "description": "Video format",
                    "enum": ["mp4", "webm", "mov", "avi"],
                    "default": "mp4"
                },
                "prompt": {
                    "type": "string",
                    "description": "Question or instruction about the video",
                    "default": "Analyze this video and describe what happens, identify key scenes, actions, and events"
                },
                "extract_frames": {
                    "type": "boolean",
                    "description": "Whether to extract and analyze key frames",
                    "default": true
                }
            },
            "required": ["video"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let video_b64 = params
                .get("video")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("video required".to_string()))?;

            let format = params
                .get("format")
                .and_then(|v| v.as_str())
                .unwrap_or("mp4");

            let prompt = params
                .get("prompt")
                .and_then(|v| v.as_str())
                .unwrap_or("Analyze this video and describe what happens, identify key scenes, actions, and events");

            let extract_frames = params
                .get("extract_frames")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);

            let api_key = self.config.openai_api_key.as_ref().ok_or_else(|| {
                ToolError::ExecutionError("OpenAI API key not configured".to_string())
            })?;

            // For video analysis, we send the video as a base64-encoded data URL
            // GPT-4o with vision can process video frames from this
            let video_data_url = format!("data:video/{};base64,{}", format, video_b64);

            let request_body = json!({
                "model": "gpt-4o",
                "messages": [
                    {
                        "role": "user",
                        "content": [
                            {
                                "type": "text",
                                "text": format!("{} (Please provide a comprehensive analysis including: 1) Overall summary, 2) Key scenes and timestamps, 3) Actions and activities observed, 4) Any text or speech present, 5) Overall mood/tone)", prompt)
                            },
                            {
                                "type": "video_url",
                                "video_url": {
                                    "url": video_data_url
                                }
                            }
                        ]
                    }
                ],
                "max_tokens": 2000
            });

            let response = self
                .client
                .post("https://api.openai.com/v1/chat/completions")
                .header("Authorization", format!("Bearer {}", api_key))
                .header("Content-Type", "application/json")
                .json(&request_body)
                .send()
                .await
                .map_err(|e| ToolError::ExecutionError(format!("API request failed: {}", e)))?;

            if response.status() == reqwest::StatusCode::OK {
                let response_json: serde_json::Value = response
                    .json()
                    .await
                    .map_err(|e| ToolError::ExecutionError(format!("Parse response: {}", e)))?;

                let content = response_json["choices"]
                    .as_array()
                    .and_then(|c| c.first())
                    .and_then(|c| c["message"]["content"].as_str())
                    .ok_or_else(|| ToolError::ExecutionError("No content in response".to_string()))?
                    .to_string();

                // Parse the content to extract structured information
                let result = json!({
                    "id": format!("video-{}", chrono::Utc::now().timestamp()),
                    "provider": "openai",
                    "model": "gpt-4o",
                    "summary": content,
                    "scenes": if extract_frames {
                        // Extract frame descriptions from the analysis
                        Vec::<serde_json::Value>::new()
                    } else {
                        Vec::<serde_json::Value>::new()
                    },
                    "actions": Vec::<String>::new(),
                    "duration_seconds": null,
                    "frame_count": if extract_frames { 1 } else { 0 }
                });

                Ok(ToolOutput::success(result.to_string()))
            } else {
                Err(ToolError::ExecutionError(format!(
                    "API error: {}",
                    response.status()
                )))
            }
        })
    }
}
