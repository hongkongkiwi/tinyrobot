//! Image Generation Provider Trait and Implementations
//!
//! Defines the interface for image generation providers and provides
//! implementations for OpenAI (DALL-E), Stability AI, and other providers.

use super::{AiError, AudioData};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Image generation request
#[derive(Debug, Clone)]
pub struct ImageGenRequest {
    pub prompt: String,
    pub negative_prompt: Option<String>,
    pub size: ImageSize,
    pub quality: ImageQuality,
    pub style: ImageStyle,
    pub model: Option<String>,
    pub n: u32, // Number of images
}

/// Supported image sizes
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageSize {
    #[default]
    #[serde(rename = "1024x1024")]
    Size1024,
    #[serde(rename = "1024x1792")]
    Size1024x1792,
    #[serde(rename = "1792x1024")]
    Size1792x1024,
    #[serde(rename = "512x512")]
    Size512,
    #[serde(rename = "256x256")]
    Size256,
}

impl ImageSize {
    pub fn as_str(&self) -> &'static str {
        match self {
            ImageSize::Size256 => "256x256",
            ImageSize::Size512 => "512x512",
            ImageSize::Size1024 => "1024x1024",
            ImageSize::Size1024x1792 => "1024x1792",
            ImageSize::Size1792x1024 => "1792x1024",
        }
    }

    pub fn width(&self) -> u32 {
        match self {
            ImageSize::Size256 => 256,
            ImageSize::Size512 => 512,
            ImageSize::Size1024 => 1024,
            ImageSize::Size1024x1792 => 1024,
            ImageSize::Size1792x1024 => 1792,
        }
    }

    pub fn height(&self) -> u32 {
        match self {
            ImageSize::Size256 => 256,
            ImageSize::Size512 => 512,
            ImageSize::Size1024 => 1024,
            ImageSize::Size1024x1792 => 1792,
            ImageSize::Size1792x1024 => 1024,
        }
    }
}

/// Image quality settings
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageQuality {
    #[default]
    Standard,
    HD,
}

/// Image style presets
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageStyle {
    Natural,
    Vivid,
    Anime,
    Photographic,
    DigitalArt,
    OilPainting,
    Watercolor,
}

/// Image generation response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageGenResponse {
    pub id: String,
    pub provider: String,
    pub model: String,
    pub images: Vec<GeneratedImage>,
    pub created: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneratedImage {
    pub url: Option<String>,
    pub b64_json: Option<String>,
    pub revised_prompt: Option<String>,
    pub size: String,
    pub format: String,
}

/// Provider configuration
#[derive(Debug, Clone, Default)]
pub struct ImageGenConfig {
    pub api_key: Option<String>,
    pub organization_id: Option<String>,
    pub base_url: Option<String>,
}

/// Trait for image generation providers
#[async_trait]
pub trait ImageGenProvider: Send + Sync {
    /// Get provider name
    fn name(&self) -> &'static str;

    /// Get provider version
    fn version(&self) -> &'static str;

    /// Get available models
    fn available_models(&self) -> Vec<&'static str>;

    /// Check if provider supports the given model
    fn supports_model(&self, model: &str) -> bool {
        self.available_models().contains(&model)
    }

    /// Generate images
    async fn generate(&self, request: ImageGenRequest) -> Result<ImageGenResponse, AiError>;
}

/// OpenAI DALL-E Provider
#[derive(Clone)]
pub struct OpenAiImageGenProvider {
    config: ImageGenConfig,
    client: reqwest::Client,
}

impl OpenAiImageGenProvider {
    pub fn new(config: ImageGenConfig) -> Result<Self, AiError> {
        if config.api_key.is_none() {
            return Err(AiError::InvalidApiKey(
                "OpenAI API key required".to_string(),
            ));
        }

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(120))
            .build()
            .map_err(|e| AiError::Provider(e.to_string()))?;

        Ok(Self { config, client })
    }

    fn base_url(&self) -> String {
        self.config
            .base_url
            .clone()
            .unwrap_or_else(|| "https://api.openai.com/v1".to_string())
    }
}

#[async_trait]
impl ImageGenProvider for OpenAiImageGenProvider {
    fn name(&self) -> &'static str {
        "openai"
    }

    fn version(&self) -> &'static str {
        "1.0"
    }

    fn available_models(&self) -> Vec<&'static str> {
        vec!["dall-e-3", "dall-e-2"]
    }

    async fn generate(&self, request: ImageGenRequest) -> Result<ImageGenResponse, AiError> {
        let api_key = self
            .config
            .api_key
            .as_ref()
            .ok_or_else(|| AiError::InvalidApiKey("API key not configured".to_string()))?;

        let model = request.model.as_deref().unwrap_or("dall-e-3");
        let n = std::cmp::min(request.n, 10) as u32;

        let request_body = serde_json::json!({
            "model": model,
            "prompt": request.prompt,
            "size": request.size.as_str(),
            "quality": if request.quality == ImageQuality::HD { "hd" } else { "standard" },
            "style": if request.style == ImageStyle::Natural { "natural" } else { "vivid" },
            "n": n,
            "response_format": "b64_json"
        });

        let response = self
            .client
            .post(format!("{}/images/generations", self.base_url()))
            .header("Authorization", format!("Bearer {}", api_key))
            .header("Content-Type", "application/json")
            .json(&request_body)
            .send()
            .await
            .map_err(|e| AiError::Provider(format!("API request failed: {}", e)))?;

        match response.status() {
            reqwest::StatusCode::OK => {
                let response_json: serde_json::Value = response
                    .json()
                    .await
                    .map_err(|e| AiError::Provider(format!("Parse response failed: {}", e)))?;

                let images: Vec<GeneratedImage> = response_json["data"]
                    .as_array()
                    .ok_or_else(|| AiError::Provider("No images in response".to_string()))?
                    .iter()
                    .map(|img| GeneratedImage {
                        url: img["url"].as_str().map(|s| s.to_string()),
                        b64_json: img["b64_json"].as_str().map(|s| s.to_string()),
                        revised_prompt: img["revised_prompt"].as_str().map(|s| s.to_string()),
                        size: request.size.as_str().to_string(),
                        format: "png".to_string(),
                    })
                    .collect();

                Ok(ImageGenResponse {
                    id: format!("dalle-{}", chrono::Utc::now().timestamp()),
                    provider: "openai".to_string(),
                    model: model.to_string(),
                    images,
                    created: chrono::Utc::now().timestamp() as u64,
                })
            }
            reqwest::StatusCode::BAD_REQUEST => Err(AiError::ContentFiltering(
                "Content may have been filtered".to_string(),
            )),
            reqwest::StatusCode::UNAUTHORIZED => {
                Err(AiError::InvalidApiKey("Invalid API key".to_string()))
            }
            reqwest::StatusCode::TOO_MANY_REQUESTS => Err(AiError::RateLimit),
            reqwest::StatusCode::REQUEST_TIMEOUT => Err(AiError::Timeout),
            _ => Err(AiError::Provider(format!(
                "Unexpected response: {}",
                response.status()
            ))),
        }
    }
}

/// Stability AI Provider
#[derive(Clone)]
pub struct StabilityImageGenProvider {
    config: ImageGenConfig,
    client: reqwest::Client,
}

impl StabilityImageGenProvider {
    pub fn new(config: ImageGenConfig) -> Result<Self, AiError> {
        if config.api_key.is_none() {
            return Err(AiError::InvalidApiKey(
                "Stability API key required".to_string(),
            ));
        }

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(120))
            .build()
            .map_err(|e| AiError::Provider(e.to_string()))?;

        Ok(Self { config, client })
    }
}

#[async_trait]
impl ImageGenProvider for StabilityImageGenProvider {
    fn name(&self) -> &'static str {
        "stability-ai"
    }

    fn version(&self) -> &'static str {
        "1.0"
    }

    fn available_models(&self) -> Vec<&'static str> {
        vec!["stable-diffusion-xl", "stable-diffusion-xl-1024-v1-0"]
    }

    async fn generate(&self, request: ImageGenRequest) -> Result<ImageGenResponse, AiError> {
        let api_key = self
            .config
            .api_key
            .as_ref()
            .ok_or_else(|| AiError::InvalidApiKey("API key not configured".to_string()))?;

        let negative_prompt = request.negative_prompt.unwrap_or_default();

        let request_body = serde_json::json!({
            "text_prompts": [
                {"text": request.prompt, "weight": 1.0},
                {"text": negative_prompt, "weight": -1.0}
            ],
            "width": request.size.width(),
            "height": request.size.height(),
            "cfg_scale": 7.0,
            "samples": request.n.clamp(1, 10),
            "output_format": "png"
        });

        let response = self
            .client
            .post("https://api.stability.ai/v1/generation/stable-diffusion-xl-1024-v1-0/text-to-image")
            .header("Authorization", format!("Bearer {}", api_key))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .json(&request_body)
            .send()
            .await
            .map_err(|e| AiError::Provider(format!("API request failed: {}", e)))?;

        match response.status() {
            reqwest::StatusCode::OK => {
                let response_json: serde_json::Value = response
                    .json()
                    .await
                    .map_err(|e| AiError::Provider(format!("Parse response failed: {}", e)))?;

                let images: Vec<GeneratedImage> = response_json["artifacts"]
                    .as_array()
                    .ok_or_else(|| AiError::Provider("No images in response".to_string()))?
                    .iter()
                    .map(|img| GeneratedImage {
                        url: None,
                        b64_json: img["base64"].as_str().map(|s| s.to_string()),
                        revised_prompt: None,
                        size: format!("{}x{}", request.size.width(), request.size.height()),
                        format: "png".to_string(),
                    })
                    .collect();

                Ok(ImageGenResponse {
                    id: format!("sd-{}", chrono::Utc::now().timestamp()),
                    provider: "stability-ai".to_string(),
                    model: "stable-diffusion-xl".to_string(),
                    images,
                    created: chrono::Utc::now().timestamp() as u64,
                })
            }
            reqwest::StatusCode::BAD_REQUEST => {
                Err(AiError::Provider("Invalid request parameters".to_string()))
            }
            reqwest::StatusCode::UNAUTHORIZED => {
                Err(AiError::InvalidApiKey("Invalid API key".to_string()))
            }
            reqwest::StatusCode::TOO_MANY_REQUESTS => Err(AiError::RateLimit),
            _ => Err(AiError::Provider(format!(
                "Unexpected response: {}",
                response.status()
            ))),
        }
    }
}

/// HuggingFace Image Generation Provider
/// Uses HuggingFace Inference API for Stable Diffusion models
#[derive(Clone)]
pub struct HuggingFaceImageGenProvider {
    config: ImageGenConfig,
    client: reqwest::Client,
}

impl HuggingFaceImageGenProvider {
    pub fn new(config: ImageGenConfig) -> Result<Self, AiError> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(300))
            .build()
            .map_err(|e| AiError::Provider(e.to_string()))?;

        Ok(Self { config, client })
    }

    fn base_url(&self) -> String {
        self.config
            .base_url
            .clone()
            .unwrap_or_else(|| "https://api-inference.huggingface.co".to_string())
    }
}

#[async_trait]
impl ImageGenProvider for HuggingFaceImageGenProvider {
    fn name(&self) -> &'static str {
        "huggingface"
    }

    fn version(&self) -> &'static str {
        "1.0"
    }

    fn available_models(&self) -> Vec<&'static str> {
        vec![
            "stabilityai/stable-diffusion-xl-base-1.0",
            "stabilityai/stable-diffusion-xl-refiner-1.0",
            "stabilityai/stable-diffusion-2-1",
            "runwayml/stable-diffusion-v1-5",
            "prompthero/openjourney-v4",
            "Lykon/DreamShaper",
        ]
    }

    fn supports_model(&self, model: &str) -> bool {
        self.available_models()
            .iter()
            .any(|m| *m == model || model.contains(m.split('/').last().unwrap_or("")))
    }

    async fn generate(&self, request: ImageGenRequest) -> Result<ImageGenResponse, AiError> {
        let api_key =
            self.config.api_key.as_ref().ok_or_else(|| {
                AiError::InvalidApiKey("HuggingFace API key required".to_string())
            })?;

        let model = request
            .model
            .as_deref()
            .unwrap_or("stabilityai/stable-diffusion-xl-base-1.0");

        let negative_prompt = request.negative_prompt.unwrap_or_default();

        // HuggingFace API payload
        let request_body = serde_json::json!({
            "inputs": request.prompt,
            "parameters": {
                "negative_prompt": if !negative_prompt.is_empty() { negative_prompt } else { "none".to_string() },
                "width": request.size.width(),
                "height": request.size.height(),
                "num_inference_steps": 50,
                "guidance_scale": 7.5,
            }
        });

        let url = format!("{}/models/{}", self.base_url(), model);

        let mut req = self
            .client
            .post(&url)
            .header("Authorization", format!("Bearer {}", api_key))
            .header("Content-Type", "application/json");

        // Add waiting header if model might be loading
        if let Some(_) = &self.config.api_key {
            req = req.header("X-Wait-For-Model", "true");
        }

        let response = req
            .json(&request_body)
            .send()
            .await
            .map_err(|e| AiError::Provider(format!("API request failed: {}", e)))?;

        match response.status() {
            reqwest::StatusCode::OK => {
                let bytes = response
                    .bytes()
                    .await
                    .map_err(|e| AiError::Provider(format!("Failed to read response: {}", e)))?;

                let b64_json =
                    base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &bytes);

                let images = vec![GeneratedImage {
                    url: None,
                    b64_json: Some(b64_json),
                    revised_prompt: None,
                    size: format!("{}x{}", request.size.width(), request.size.height()),
                    format: "png".to_string(),
                }];

                Ok(ImageGenResponse {
                    id: format!("hf-{}", chrono::Utc::now().timestamp()),
                    provider: "huggingface".to_string(),
                    model: model.to_string(),
                    images,
                    created: chrono::Utc::now().timestamp() as u64,
                })
            }
            reqwest::StatusCode::BAD_REQUEST => {
                Err(AiError::Provider("Invalid request parameters".to_string()))
            }
            reqwest::StatusCode::UNAUTHORIZED => Err(AiError::InvalidApiKey(
                "Invalid or missing API key".to_string(),
            )),
            reqwest::StatusCode::TOO_MANY_REQUESTS => Err(AiError::RateLimit),
            reqwest::StatusCode::UNPROCESSABLE_ENTITY => {
                let error_text = response.text().await.unwrap_or_default();
                Err(AiError::Provider(format!("Model error: {}", error_text)))
            }
            _ => Err(AiError::Provider(format!(
                "Unexpected response: {}",
                response.status()
            ))),
        }
    }
}
