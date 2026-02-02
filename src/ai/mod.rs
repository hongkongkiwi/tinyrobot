//! AI Capabilities Provider System
//!
//! Provides a unified interface for AI capabilities including
//! image generation, text-to-speech (TTS), and speech-to-text (STT).
//! Multiple providers can implement each capability.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Errors that can occur during AI capability operations.
#[derive(Debug, thiserror::Error)]
pub enum AiError {
    #[error("Provider error: {0}")]
    Provider(String),

    #[error("Invalid API key: {0}")]
    InvalidApiKey(String),

    #[error("Model not found: {0}")]
    ModelNotFound(String),

    #[error("Rate limit exceeded")]
    RateLimit,

    #[error("Request timeout")]
    Timeout,

    #[error("Audio processing error: {0}")]
    AudioProcessing(String),

    #[error("Content filtering: {0}")]
    ContentFiltering(String),
}

// Re-export capability modules
pub mod imagegen;
pub mod realtime;
pub mod stt;
pub mod tts;

// Re-export types
pub use imagegen::{
    ImageGenConfig, ImageGenProvider, ImageGenRequest, ImageGenResponse, ImageQuality, ImageSize,
    ImageStyle,
};
pub use realtime::{
    ConnectionState, DeepgramStreamingProvider, OpenAIRealtimeProvider, RealtimeConfig,
    RealtimeEvent, RealtimeProvider, RealtimeRouter, RealtimeSession, RealtimeSessionType,
};
pub use stt::{SttConfig, SttProvider, SttRequest, SttResponse};
pub use tts::{TtsConfig, TtsProvider, TtsRequest, TtsResponse};

/// Common audio format for TTS/STT
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioFormat {
    Mp3,
    Wav,
    Ogg,
    Flac,
    Aac,
    Opus,
}

impl Default for AudioFormat {
    fn default() -> Self {
        Self::Mp3
    }
}

impl std::fmt::Display for AudioFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AudioFormat::Mp3 => write!(f, "mp3"),
            AudioFormat::Wav => write!(f, "wav"),
            AudioFormat::Ogg => write!(f, "ogg"),
            AudioFormat::Flac => write!(f, "flac"),
            AudioFormat::Aac => write!(f, "aac"),
            AudioFormat::Opus => write!(f, "opus"),
        }
    }
}

/// Audio data with metadata
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AudioData {
    pub data: Vec<u8>,
    #[serde(skip)]
    pub format: AudioFormat,
    #[serde(skip)]
    pub duration_ms: Option<u64>,
    #[serde(skip)]
    pub sample_rate: Option<u32>,
}

impl AudioData {
    pub fn new(data: Vec<u8>, format: AudioFormat) -> Self {
        Self {
            data,
            format,
            duration_ms: None,
            sample_rate: None,
        }
    }
}

/// Provider information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderInfo {
    pub name: String,
    pub version: String,
    pub capabilities: Vec<String>,
}

/// AI Router - manages all AI capability providers
pub struct AiRouter {
    /// Image generation providers
    imagegen_providers: std::collections::HashMap<String, Arc<dyn ImageGenProvider>>,
    /// TTS providers
    tts_providers: std::collections::HashMap<String, Arc<dyn TtsProvider>>,
    /// STT providers
    stt_providers: std::collections::HashMap<String, Arc<dyn SttProvider>>,
    /// Default providers
    defaults: AiDefaults,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AiDefaults {
    pub imagegen: String,
    pub tts: String,
    pub stt: String,
}

impl AiRouter {
    /// Create a new AI router with defaults
    pub fn new(defaults: AiDefaults) -> Self {
        Self {
            imagegen_providers: std::collections::HashMap::new(),
            tts_providers: std::collections::HashMap::new(),
            stt_providers: std::collections::HashMap::new(),
            defaults,
        }
    }

    /// Auto-register all available providers based on configuration
    pub fn auto_register(&mut self, config: &AiConfig) {
        // Image generation providers
        if let Some(openai_config) = &config.openai {
            if openai_config.api_key.is_some() {
                if let Ok(provider) =
                    imagegen::OpenAiImageGenProvider::new(imagegen::ImageGenConfig {
                        api_key: openai_config.api_key.clone(),
                        organization_id: openai_config.organization_id.clone(),
                        base_url: None,
                    })
                {
                    self.register_imagegen("openai", Arc::new(provider));
                    if self.defaults.imagegen.is_empty() {
                        self.defaults.imagegen = "openai".to_string();
                    }
                }
            }
        }

        if let Some(stability_config) = &config.stability {
            if stability_config.api_key.is_some() {
                if let Ok(provider) =
                    imagegen::StabilityImageGenProvider::new(imagegen::ImageGenConfig {
                        api_key: stability_config.api_key.clone(),
                        organization_id: None,
                        base_url: None,
                    })
                {
                    self.register_imagegen("stability-ai", Arc::new(provider));
                    if self.defaults.imagegen.is_empty() {
                        self.defaults.imagegen = "stability-ai".to_string();
                    }
                }
            }
        }

        // HuggingFace image generation provider
        if let Some(hf_config) = &config.huggingface {
            if hf_config.api_key.is_some() {
                if let Ok(provider) =
                    imagegen::HuggingFaceImageGenProvider::new(imagegen::ImageGenConfig {
                        api_key: hf_config.api_key.clone(),
                        organization_id: None,
                        base_url: None,
                    })
                {
                    self.register_imagegen("huggingface", Arc::new(provider));
                    if self.defaults.imagegen.is_empty() {
                        self.defaults.imagegen = "huggingface".to_string();
                    }
                }
            }
        }

        // TTS providers
        if let Some(openai_config) = &config.openai {
            if openai_config.api_key.is_some() {
                if let Ok(provider) = tts::OpenAiTtsProvider::new(tts::TtsConfig {
                    api_key: openai_config.api_key.clone(),
                    base_url: None,
                    region: None,
                }) {
                    self.register_tts("openai", Arc::new(provider));
                    if self.defaults.tts.is_empty() {
                        self.defaults.tts = "openai".to_string();
                    }
                }
            }
        }

        if let Some(elevenlabs_config) = &config.elevenlabs {
            if elevenlabs_config.api_key.is_some() {
                if let Ok(provider) = tts::ElevenLabsTtsProvider::new(tts::TtsConfig {
                    api_key: elevenlabs_config.api_key.clone(),
                    base_url: None,
                    region: None,
                }) {
                    self.register_tts("elevenlabs", Arc::new(provider));
                    if self.defaults.tts.is_empty() {
                        self.defaults.tts = "elevenlabs".to_string();
                    }
                }
            }
        }

        if let Some(google_config) = &config.google {
            if google_config.api_key.is_some() {
                if let Ok(provider) = tts::GoogleTtsProvider::new(tts::TtsConfig {
                    api_key: google_config.api_key.clone(),
                    base_url: None,
                    region: None,
                }) {
                    self.register_tts("google", Arc::new(provider));
                    if self.defaults.tts.is_empty() {
                        self.defaults.tts = "google".to_string();
                    }
                }
            }
        }

        // STT providers
        if let Some(openai_config) = &config.openai {
            if openai_config.api_key.is_some() {
                if let Ok(provider) = stt::OpenAiSttProvider::new(stt::SttConfig {
                    api_key: openai_config.api_key.clone(),
                    base_url: None,
                    region: None,
                }) {
                    self.register_stt("openai", Arc::new(provider));
                    if self.defaults.stt.is_empty() {
                        self.defaults.stt = "openai".to_string();
                    }
                }
            }
        }

        if let Some(deepgram_config) = &config.deepgram {
            if deepgram_config.api_key.is_some() {
                if let Ok(provider) = stt::DeepgramSttProvider::new(stt::SttConfig {
                    api_key: deepgram_config.api_key.clone(),
                    base_url: None,
                    region: None,
                }) {
                    self.register_stt("deepgram", Arc::new(provider));
                    if self.defaults.stt.is_empty() {
                        self.defaults.stt = "deepgram".to_string();
                    }
                }
            }
        }

        if let Some(assemblyai_config) = &config.assemblyai {
            if assemblyai_config.api_key.is_some() {
                if let Ok(provider) = stt::AssemblyAiSttProvider::new(stt::SttConfig {
                    api_key: assemblyai_config.api_key.clone(),
                    base_url: None,
                    region: None,
                }) {
                    self.register_stt("assemblyai", Arc::new(provider));
                    if self.defaults.stt.is_empty() {
                        self.defaults.stt = "assemblyai".to_string();
                    }
                }
            }
        }
    }

    /// Register an image generation provider
    pub fn register_imagegen(
        &mut self,
        name: impl Into<String>,
        provider: Arc<dyn ImageGenProvider>,
    ) {
        self.imagegen_providers.insert(name.into(), provider);
    }

    /// Register a TTS provider
    pub fn register_tts(&mut self, name: impl Into<String>, provider: Arc<dyn TtsProvider>) {
        self.tts_providers.insert(name.into(), provider);
    }

    /// Register an STT provider
    pub fn register_stt(&mut self, name: impl Into<String>, provider: Arc<dyn SttProvider>) {
        self.stt_providers.insert(name.into(), provider);
    }

    /// Get an image generation provider by name
    pub fn get_imagegen(&self, name: &str) -> Option<Arc<dyn ImageGenProvider>> {
        self.imagegen_providers.get(name).cloned()
    }

    /// Get the default image generation provider
    pub fn default_imagegen(&self) -> Option<Arc<dyn ImageGenProvider>> {
        self.get_imagegen(&self.defaults.imagegen)
    }

    /// Get a TTS provider by name
    pub fn get_tts(&self, name: &str) -> Option<Arc<dyn TtsProvider>> {
        self.tts_providers.get(name).cloned()
    }

    /// Get the default TTS provider
    pub fn default_tts(&self) -> Option<Arc<dyn TtsProvider>> {
        self.get_tts(&self.defaults.tts)
    }

    /// Get an STT provider by name
    pub fn get_stt(&self, name: &str) -> Option<Arc<dyn SttProvider>> {
        self.stt_providers.get(name).cloned()
    }

    /// Get the default STT provider
    pub fn default_stt(&self) -> Option<Arc<dyn SttProvider>> {
        self.get_stt(&self.defaults.stt)
    }

    /// List available image generation models
    pub fn available_imagegen_models(&self) -> Vec<String> {
        let mut models: Vec<String> = Vec::new();
        for provider in self.imagegen_providers.values() {
            models.extend(
                provider
                    .available_models()
                    .into_iter()
                    .map(|s| s.to_string()),
            );
        }
        models.sort();
        models.dedup();
        models
    }

    /// List available TTS voices
    pub fn available_tts_voices(&self) -> Vec<ProviderInfo> {
        self.tts_providers
            .values()
            .map(|p| ProviderInfo {
                name: p.name().to_string(),
                version: p.version().to_string(),
                capabilities: p.available_voices().iter().map(|v| v.id.clone()).collect(),
            })
            .collect()
    }

    /// List available STT models
    pub fn available_stt_models(&self) -> Vec<String> {
        let mut models: Vec<String> = Vec::new();
        for provider in self.stt_providers.values() {
            models.extend(
                provider
                    .available_models()
                    .into_iter()
                    .map(|s| s.to_string()),
            );
        }
        models.sort();
        models.dedup();
        models
    }

    /// Check if any providers are configured
    pub fn has_providers(&self) -> bool {
        !self.imagegen_providers.is_empty()
            || !self.tts_providers.is_empty()
            || !self.stt_providers.is_empty()
    }
}

/// AI configuration - providers are auto-registered from this config
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AiConfig {
    pub openai: Option<OpenAiAiConfig>,
    pub stability: Option<StabilityAiConfig>,
    pub elevenlabs: Option<ElevenLabsAiConfig>,
    pub google: Option<GoogleAiConfig>,
    pub deepgram: Option<DeepgramAiConfig>,
    pub assemblyai: Option<AssemblyAiAiConfig>,
    pub huggingface: Option<HuggingFaceAiConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HuggingFaceAiConfig {
    pub api_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenAiAiConfig {
    pub api_key: Option<String>,
    pub organization_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StabilityAiConfig {
    pub api_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElevenLabsAiConfig {
    pub api_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleAiConfig {
    pub api_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeepgramAiConfig {
    pub api_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssemblyAiAiConfig {
    pub api_key: Option<String>,
}
