//! Text-to-Speech (TTS) Provider Trait and Implementations
//!
//! Defines the interface for TTS providers and provides implementations
//! for OpenAI, ElevenLabs, Google Cloud TTS, and Azure Speech.

use super::{AiError, AudioData};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// TTS request
#[derive(Debug, Clone)]
pub struct TtsRequest {
    pub text: String,
    pub voice: TtsVoice,
    pub model: Option<String>,
    pub speed: f32,
    pub pitch: f32,
    pub format: super::AudioFormat,
}

/// Voice information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtsVoice {
    pub id: String,
    pub name: Option<String>,
    pub gender: Option<VoiceGender>,
    pub language: Option<String>,
    pub provider: String,
}

/// Voice gender
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VoiceGender {
    Male,
    Female,
    Neutral,
}

/// TTS response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtsResponse {
    pub id: String,
    pub provider: String,
    pub model: String,
    pub voice: TtsVoice,
    pub text: String,
    pub audio: AudioData,
    pub duration_ms: u64,
}

/// Provider configuration
#[derive(Debug, Clone, Default)]
pub struct TtsConfig {
    pub api_key: Option<String>,
    pub base_url: Option<String>,
    pub region: Option<String>, // For Azure
}

/// Trait for TTS providers
#[async_trait]
pub trait TtsProvider: Send + Sync {
    /// Get provider name
    fn name(&self) -> &'static str;

    /// Get provider version
    fn version(&self) -> &'static str;

    /// Get available voices
    fn available_voices(&self) -> Vec<TtsVoice>;

    /// Get available models
    fn available_models(&self) -> Vec<&'static str>;

    /// Synthesize speech
    async fn synthesize(&self, request: TtsRequest) -> Result<TtsResponse, AiError>;
}

/// OpenAI TTS Provider
#[derive(Clone)]
pub struct OpenAiTtsProvider {
    config: TtsConfig,
    client: reqwest::Client,
}

impl OpenAiTtsProvider {
    pub fn new(config: TtsConfig) -> Result<Self, AiError> {
        if config.api_key.is_none() {
            return Err(AiError::InvalidApiKey(
                "OpenAI API key required".to_string(),
            ));
        }

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .map_err(|e| AiError::Provider(e.to_string()))?;

        Ok(Self { config, client })
    }
}

#[async_trait]
impl TtsProvider for OpenAiTtsProvider {
    fn name(&self) -> &'static str {
        "openai"
    }

    fn version(&self) -> &'static str {
        "1.0"
    }

    fn available_voices(&self) -> Vec<TtsVoice> {
        vec![
            TtsVoice {
                id: "alloy".to_string(),
                name: Some("Alloy".to_string()),
                gender: Some(VoiceGender::Neutral),
                language: Some("en".to_string()),
                provider: "openai".to_string(),
            },
            TtsVoice {
                id: "echo".to_string(),
                name: Some("Echo".to_string()),
                gender: Some(VoiceGender::Male),
                language: Some("en".to_string()),
                provider: "openai".to_string(),
            },
            TtsVoice {
                id: "fable".to_string(),
                name: Some("Fable".to_string()),
                gender: Some(VoiceGender::Male),
                language: Some("en".to_string()),
                provider: "openai".to_string(),
            },
            TtsVoice {
                id: "onyx".to_string(),
                name: Some("Onyx".to_string()),
                gender: Some(VoiceGender::Male),
                language: Some("en".to_string()),
                provider: "openai".to_string(),
            },
            TtsVoice {
                id: "nova".to_string(),
                name: Some("Nova".to_string()),
                gender: Some(VoiceGender::Female),
                language: Some("en".to_string()),
                provider: "openai".to_string(),
            },
            TtsVoice {
                id: "shimmer".to_string(),
                name: Some("Shimmer".to_string()),
                gender: Some(VoiceGender::Female),
                language: Some("en".to_string()),
                provider: "openai".to_string(),
            },
        ]
    }

    fn available_models(&self) -> Vec<&'static str> {
        vec!["tts-1", "tts-1-hd"]
    }

    async fn synthesize(&self, request: TtsRequest) -> Result<TtsResponse, AiError> {
        let api_key = self
            .config
            .api_key
            .as_ref()
            .ok_or_else(|| AiError::InvalidApiKey("API key not configured".to_string()))?;

        let model = request.model.as_deref().unwrap_or("tts-1");
        let speed = request.speed.clamp(0.25, 4.0);

        let request_body = serde_json::json!({
            "model": model,
            "input": request.text,
            "voice": request.voice.id,
            "speed": speed,
            "response_format": request.format.to_string()
        });

        let response = self
            .client
            .post("https://api.openai.com/v1/audio/speech")
            .header("Authorization", format!("Bearer {}", api_key))
            .header("Content-Type", "application/json")
            .json(&request_body)
            .send()
            .await
            .map_err(|e| AiError::Provider(format!("API request failed: {}", e)))?;

        match response.status() {
            reqwest::StatusCode::OK => {
                let bytes = response
                    .bytes()
                    .await
                    .map_err(|e| AiError::Provider(format!("Read audio failed: {}", e)))?;

                let audio = AudioData {
                    data: bytes.to_vec(),
                    format: request.format,
                    duration_ms: None,
                    sample_rate: None,
                };

                Ok(TtsResponse {
                    id: format!("tts-{}", chrono::Utc::now().timestamp()),
                    provider: "openai".to_string(),
                    model: model.to_string(),
                    voice: request.voice,
                    text: request.text.clone(),
                    audio,
                    duration_ms: (bytes.len() as f64 / 32.0) as u64, // Rough estimate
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

/// ElevenLabs TTS Provider
#[derive(Clone)]
pub struct ElevenLabsTtsProvider {
    config: TtsConfig,
    client: reqwest::Client,
}

impl ElevenLabsTtsProvider {
    pub fn new(config: TtsConfig) -> Result<Self, AiError> {
        if config.api_key.is_none() {
            return Err(AiError::InvalidApiKey(
                "ElevenLabs API key required".to_string(),
            ));
        }

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .map_err(|e| AiError::Provider(e.to_string()))?;

        Ok(Self { config, client })
    }
}

#[async_trait]
impl TtsProvider for ElevenLabsTtsProvider {
    fn name(&self) -> &'static str {
        "elevenlabs"
    }

    fn version(&self) -> &'static str {
        "1.0"
    }

    fn available_voices(&self) -> Vec<TtsVoice> {
        // This would typically be fetched from the API
        // Using some default voices for demonstration
        vec![
            TtsVoice {
                id: "21m00Tcm4TlvDq8ikWAM".to_string(),
                name: Some("Rachel".to_string()),
                gender: Some(VoiceGender::Female),
                language: Some("en".to_string()),
                provider: "elevenlabs".to_string(),
            },
            TtsVoice {
                id: "29vD33F1gD1k9sK3x5u0".to_string(),
                name: Some("Domi".to_string()),
                gender: Some(VoiceGender::Female),
                language: Some("en".to_string()),
                provider: "elevenlabs".to_string(),
            },
            TtsVoice {
                id: "nPczCjzJNmEGlO2K7l0x".to_string(),
                name: Some("Adam".to_string()),
                gender: Some(VoiceGender::Male),
                language: Some("en".to_string()),
                provider: "elevenlabs".to_string(),
            },
        ]
    }

    fn available_models(&self) -> Vec<&'static str> {
        vec![
            "eleven_monolingual_v1",
            "eleven_multilingual_v1",
            "eleven_multilingual_v2",
        ]
    }

    async fn synthesize(&self, request: TtsRequest) -> Result<TtsResponse, AiError> {
        let api_key = self
            .config
            .api_key
            .as_ref()
            .ok_or_else(|| AiError::InvalidApiKey("API key not configured".to_string()))?;

        let model = request.model.as_deref().unwrap_or("eleven_multilingual_v2");
        let speed = request.speed.clamp(0.5, 1.5);

        let request_body = serde_json::json!({
            "text": request.text,
            "model_id": model,
            "voice_settings": {
                "stability": 0.5,
                "similarity_boost": 0.75,
                "style": 0.0,
                "speed": speed
            }
        });

        let response = self
            .client
            .post(format!(
                "https://api.elevenlabs.io/v1/text-to-speech/{}",
                request.voice.id
            ))
            .header("Xi-Api-Key", api_key)
            .header("Content-Type", "application/json")
            .json(&request_body)
            .send()
            .await
            .map_err(|e| AiError::Provider(format!("API request failed: {}", e)))?;

        match response.status() {
            reqwest::StatusCode::OK => {
                let bytes = response
                    .bytes()
                    .await
                    .map_err(|e| AiError::Provider(format!("Read audio failed: {}", e)))?;

                let audio = AudioData {
                    data: bytes.to_vec(),
                    format: super::AudioFormat::Mp3,
                    duration_ms: None,
                    sample_rate: None,
                };

                Ok(TtsResponse {
                    id: format!("elevenlabs-{}", chrono::Utc::now().timestamp()),
                    provider: "elevenlabs".to_string(),
                    model: model.to_string(),
                    voice: request.voice,
                    text: request.text.clone(),
                    audio,
                    duration_ms: (bytes.len() as f64 / 32.0) as u64,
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

/// Google Cloud TTS Provider
#[derive(Clone)]
pub struct GoogleTtsProvider {
    config: TtsConfig,
    client: reqwest::Client,
}

impl GoogleTtsProvider {
    pub fn new(config: TtsConfig) -> Result<Self, AiError> {
        if config.api_key.is_none() {
            return Err(AiError::InvalidApiKey(
                "Google TTS API key required".to_string(),
            ));
        }

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .map_err(|e| AiError::Provider(e.to_string()))?;

        Ok(Self { config, client })
    }
}

#[async_trait]
impl TtsProvider for GoogleTtsProvider {
    fn name(&self) -> &'static str {
        "google"
    }

    fn version(&self) -> &'static str {
        "1.0"
    }

    fn available_voices(&self) -> Vec<TtsVoice> {
        vec![
            TtsVoice {
                id: "en-US-Neural2-A".to_string(),
                name: Some("Neural2 A".to_string()),
                gender: Some(VoiceGender::Female),
                language: Some("en-US".to_string()),
                provider: "google".to_string(),
            },
            TtsVoice {
                id: "en-US-Neural2-D".to_string(),
                name: Some("Neural2 D".to_string()),
                gender: Some(VoiceGender::Male),
                language: Some("en-US".to_string()),
                provider: "google".to_string(),
            },
        ]
    }

    fn available_models(&self) -> Vec<&'static str> {
        vec!["standard", "neural2"]
    }

    async fn synthesize(&self, request: TtsRequest) -> Result<TtsResponse, AiError> {
        let api_key = self
            .config
            .api_key
            .as_ref()
            .ok_or_else(|| AiError::InvalidApiKey("API key not configured".to_string()))?;

        let language_code = request.voice.language.as_deref().unwrap_or("en-US");

        let request_body = serde_json::json!({
            "input": { "text": request.text },
            "voice": {
                "languageCode": language_code,
                "name": request.voice.id,
                "ssmlGender": match request.voice.gender {
                    Some(VoiceGender::Male) => "MALE",
                    Some(VoiceGender::Female) => "FEMALE",
                    _ => "NEUTRAL",
                }
            },
            "audioConfig": {
                "audioEncoding": match request.format {
                    super::AudioFormat::Mp3 => "MP3",
                    super::AudioFormat::Wav => "LINEAR16",
                    super::AudioFormat::Ogg => "OGG_OPUS",
                    _ => "MP3",
                },
                "speakingRate": request.speed.clamp(0.25, 4.0),
                "pitch": request.pitch.clamp(-20.0, 20.0)
            }
        });

        let url = format!(
            "https://texttospeech.googleapis.com/v1/text:synthesize?key={}",
            api_key
        );

        let response = self
            .client
            .post(&url)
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

                let audio_content = response_json["audioContent"]
                    .as_str()
                    .ok_or_else(|| AiError::Provider("No audio content in response".to_string()))?;

                let audio_data = base64::Engine::decode(
                    &base64::engine::general_purpose::STANDARD,
                    audio_content,
                )
                .map_err(|e| AiError::AudioProcessing(format!("Base64 decode: {}", e)))?;

                let audio = AudioData {
                    data: audio_data,
                    format: request.format,
                    duration_ms: None,
                    sample_rate: None,
                };

                Ok(TtsResponse {
                    id: format!("google-tts-{}", chrono::Utc::now().timestamp()),
                    provider: "google".to_string(),
                    model: "neural2".to_string(),
                    voice: request.voice,
                    text: request.text.clone(),
                    audio,
                    duration_ms: 0,
                })
            }
            reqwest::StatusCode::BAD_REQUEST => {
                Err(AiError::Provider("Invalid request parameters".to_string()))
            }
            reqwest::StatusCode::UNAUTHORIZED => {
                Err(AiError::InvalidApiKey("Invalid API key".to_string()))
            }
            _ => Err(AiError::Provider(format!(
                "Unexpected response: {}",
                response.status()
            ))),
        }
    }
}
