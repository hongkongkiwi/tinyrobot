//! Speech-to-Text (STT) Provider Trait and Implementations
//!
//! Defines the interface for STT providers and provides implementations
//! for OpenAI Whisper, Deepgram, AssemblyAI, and Google Speech.

use super::{AiError, AudioData};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// STT request
#[derive(Debug, Clone)]
pub struct SttRequest {
    pub audio: AudioData,
    pub language: Option<String>,
    pub model: Option<String>,
    pub enable_punctuation: bool,
    pub enable_diarization: bool,
}

/// STT response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SttResponse {
    pub id: String,
    pub provider: String,
    pub model: String,
    pub text: String,
    pub language: Option<String>,
    pub confidence: Option<f64>,
    pub duration: Option<f64>,
    pub segments: Option<Vec<TranscriptSegment>>,
}

/// A segment of the transcript with timing
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptSegment {
    pub id: u32,
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub confidence: f64,
}

/// Provider configuration
#[derive(Debug, Clone, Default)]
pub struct SttConfig {
    pub api_key: Option<String>,
    pub base_url: Option<String>,
    pub region: Option<String>,
}

/// Trait for STT providers
#[async_trait]
pub trait SttProvider: Send + Sync {
    /// Get provider name
    fn name(&self) -> &'static str;

    /// Get provider version
    fn version(&self) -> &'static str;

    /// Get available models
    fn available_models(&self) -> Vec<&'static str>;

    /// Transcribe audio
    async fn transcribe(&self, request: SttRequest) -> Result<SttResponse, AiError>;
}

/// OpenAI Whisper STT Provider
#[derive(Clone)]
pub struct OpenAiSttProvider {
    config: SttConfig,
    client: reqwest::Client,
}

impl OpenAiSttProvider {
    pub fn new(config: SttConfig) -> Result<Self, AiError> {
        if config.api_key.is_none() {
            return Err(AiError::InvalidApiKey(
                "OpenAI API key required".to_string(),
            ));
        }

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(300))
            .build()
            .map_err(|e| AiError::Provider(e.to_string()))?;

        Ok(Self { config, client })
    }
}

#[async_trait]
impl SttProvider for OpenAiSttProvider {
    fn name(&self) -> &'static str {
        "openai"
    }

    fn version(&self) -> &'static str {
        "1.0"
    }

    fn available_models(&self) -> Vec<&'static str> {
        vec!["whisper-1"]
    }

    async fn transcribe(&self, request: SttRequest) -> Result<SttResponse, AiError> {
        let api_key = self
            .config
            .api_key
            .as_ref()
            .ok_or_else(|| AiError::InvalidApiKey("API key not configured".to_string()))?;

        let model = request.model.as_deref().unwrap_or("whisper-1").to_string();

        let mut form = reqwest::multipart::Form::new();
        form = form.text("model", model.clone());
        form = form.text("response_format", "verbose_json".to_string());

        if let Some(lang) = &request.language {
            form = form.text("language", lang.clone());
        }
        if request.enable_punctuation {
            form = form.text("prompt", "Include proper punctuation.".to_string());
        }

        let audio_part = reqwest::multipart::Part::bytes(request.audio.data)
            .file_name("audio.wav")
            .mime_str("audio/wav")
            .map_err(|e| AiError::AudioProcessing(format!("Create audio part: {}", e)))?;

        form = form.part("file", audio_part);

        let response = self
            .client
            .post("https://api.openai.com/v1/audio/transcriptions")
            .header("Authorization", format!("Bearer {}", api_key))
            .multipart(form)
            .send()
            .await
            .map_err(|e| AiError::Provider(format!("API request failed: {}", e)))?;

        match response.status() {
            reqwest::StatusCode::OK => {
                let response_json: serde_json::Value = response
                    .json()
                    .await
                    .map_err(|e| AiError::Provider(format!("Parse response failed: {}", e)))?;

                let text = response_json["text"]
                    .as_str()
                    .ok_or_else(|| AiError::Provider("No text in response".to_string()))?
                    .to_string();

                let language = response_json["language"].as_str().map(|s| s.to_string());
                let duration = response_json["duration"].as_f64();
                let confidence = response_json["confidence"].as_f64();

                Ok(SttResponse {
                    id: format!("stt-{}", chrono::Utc::now().timestamp()),
                    provider: "openai".to_string(),
                    model,
                    text,
                    language,
                    confidence,
                    duration,
                    segments: None,
                })
            }
            reqwest::StatusCode::BAD_REQUEST => {
                Err(AiError::Provider("Invalid request parameters".to_string()))
            }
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

/// Deepgram STT Provider
#[derive(Clone)]
pub struct DeepgramSttProvider {
    config: SttConfig,
    client: reqwest::Client,
}

impl DeepgramSttProvider {
    pub fn new(config: SttConfig) -> Result<Self, AiError> {
        if config.api_key.is_none() {
            return Err(AiError::InvalidApiKey(
                "Deepgram API key required".to_string(),
            ));
        }

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(300))
            .build()
            .map_err(|e| AiError::Provider(e.to_string()))?;

        Ok(Self { config, client })
    }
}

#[async_trait]
impl SttProvider for DeepgramSttProvider {
    fn name(&self) -> &'static str {
        "deepgram"
    }

    fn version(&self) -> &'static str {
        "1.0"
    }

    fn available_models(&self) -> Vec<&'static str> {
        vec!["nova-2", "nova", "enhanced", "base"]
    }

    async fn transcribe(&self, request: SttRequest) -> Result<SttResponse, AiError> {
        let api_key = self
            .config
            .api_key
            .as_ref()
            .ok_or_else(|| AiError::InvalidApiKey("API key not configured".to_string()))?;

        let model = request.model.as_deref().unwrap_or("nova-2");

        let mut params = vec![
            ("model", model),
            (
                "punctuate",
                if request.enable_punctuation {
                    "true"
                } else {
                    "false"
                },
            ),
            ("smart_format", "true"),
            ("utterances", "true"),
        ];

        if let Some(lang) = &request.language {
            params.push(("language", lang));
        }
        if request.enable_diarization {
            params.push(("diarize", "true"));
        }

        let url = format!(
            "https://api.deepgram.com/v1/listen?{}",
            serde_urlencoded::to_string(params).map_err(|e| AiError::Provider(e.to_string()))?
        );

        let response = self
            .client
            .post(&url)
            .header("Authorization", format!("Token {}", api_key))
            .header(
                "Content-Type",
                match request.audio.format {
                    super::AudioFormat::Wav => "audio/wav",
                    super::AudioFormat::Mp3 => "audio/mpeg",
                    super::AudioFormat::Flac => "audio/flac",
                    super::AudioFormat::Ogg => "audio/ogg",
                    _ => "audio/wav",
                },
            )
            .body(request.audio.data)
            .send()
            .await
            .map_err(|e| AiError::Provider(format!("API request failed: {}", e)))?;

        match response.status() {
            reqwest::StatusCode::OK | reqwest::StatusCode::ACCEPTED => {
                let response_json: serde_json::Value = response
                    .json()
                    .await
                    .map_err(|e| AiError::Provider(format!("Parse response failed: {}", e)))?;

                let results = &response_json["results"];
                let channel = &results["channels"]
                    .as_array()
                    .and_then(|c| c.first())
                    .ok_or_else(|| AiError::Provider("No channels in response".to_string()))?;

                let alternatives = &channel["alternatives"]
                    .as_array()
                    .and_then(|a| a.first())
                    .ok_or_else(|| AiError::Provider("No alternatives in response".to_string()))?;

                let text = alternatives["transcript"]
                    .as_str()
                    .ok_or_else(|| AiError::Provider("No transcript in response".to_string()))?
                    .to_string();

                let confidence = alternatives["confidence"].as_f64();
                let duration = results["duration"].as_f64();

                // Extract segments
                let mut segments = Vec::new();
                if let Some(utterances) = alternatives["utterances"].as_array() {
                    for (idx, utt) in utterances.iter().enumerate() {
                        segments.push(TranscriptSegment {
                            id: idx as u32,
                            start: utt["start"].as_f64().unwrap_or(0.0),
                            end: utt["end"].as_f64().unwrap_or(0.0),
                            text: utt["transcript"].as_str().unwrap_or("").to_string(),
                            confidence: utt["confidence"].as_f64().unwrap_or(0.0),
                        });
                    }
                }

                Ok(SttResponse {
                    id: format!("deepgram-{}", chrono::Utc::now().timestamp()),
                    provider: "deepgram".to_string(),
                    model: model.to_string(),
                    text,
                    language: request.language.clone(),
                    confidence,
                    duration,
                    segments: Some(segments),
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

/// AssemblyAI STT Provider
#[derive(Clone)]
pub struct AssemblyAiSttProvider {
    config: SttConfig,
    client: reqwest::Client,
}

impl AssemblyAiSttProvider {
    pub fn new(config: SttConfig) -> Result<Self, AiError> {
        if config.api_key.is_none() {
            return Err(AiError::InvalidApiKey(
                "AssemblyAI API key required".to_string(),
            ));
        }

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(300))
            .build()
            .map_err(|e| AiError::Provider(e.to_string()))?;

        Ok(Self { config, client })
    }
}

#[async_trait]
impl SttProvider for AssemblyAiSttProvider {
    fn name(&self) -> &'static str {
        "assemblyai"
    }

    fn version(&self) -> &'static str {
        "1.0"
    }

    fn available_models(&self) -> Vec<&'static str> {
        vec!["default"]
    }

    async fn transcribe(&self, request: SttRequest) -> Result<SttResponse, AiError> {
        let api_key = self
            .config
            .api_key
            .as_ref()
            .ok_or_else(|| AiError::InvalidApiKey("API key not configured".to_string()))?;

        // Upload audio first
        let upload_response = self
            .client
            .post("https://api.assemblyai.com/v2/upload")
            .header("Authorization", api_key)
            .body(request.audio.data)
            .send()
            .await
            .map_err(|e| AiError::Provider(format!("Upload failed: {}", e)))?;

        if upload_response.status() != reqwest::StatusCode::OK {
            return Err(AiError::Provider("Failed to upload audio".to_string()));
        }

        let upload_json: serde_json::Value = upload_response
            .json()
            .await
            .map_err(|e| AiError::Provider(format!("Parse upload response: {}", e)))?;

        let audio_url = upload_json["upload_url"]
            .as_str()
            .ok_or_else(|| AiError::Provider("No upload URL".to_string()))?
            .to_string();

        // Create transcript
        let mut transcript_request = serde_json::json!({
            "audio_url": audio_url,
            "punctuate": request.enable_punctuation,
            "speaker_labels": request.enable_diarization
        });

        if let Some(lang) = &request.language {
            transcript_request["language_code"] = serde_json::Value::String(lang.to_string());
        }

        let transcript_response = self
            .client
            .post("https://api.assemblyai.com/v2/transcript")
            .header("Authorization", api_key)
            .header("Content-Type", "application/json")
            .json(&transcript_request)
            .send()
            .await
            .map_err(|e| AiError::Provider(format!("Create transcript failed: {}", e)))?;

        if transcript_response.status() != reqwest::StatusCode::OK {
            return Err(AiError::Provider("Failed to create transcript".to_string()));
        }

        let transcript_json: serde_json::Value = transcript_response
            .json()
            .await
            .map_err(|e| AiError::Provider(format!("Parse transcript response: {}", e)))?;

        let transcript_id = transcript_json["id"]
            .as_str()
            .ok_or_else(|| AiError::Provider("No transcript ID".to_string()))?
            .to_string();

        // Poll for completion
        let result = loop {
            let status_response = self
                .client
                .get(format!(
                    "https://api.assemblyai.com/v2/transcript/{}",
                    transcript_id
                ))
                .header("Authorization", api_key)
                .send()
                .await
                .map_err(|e| AiError::Provider(format!("Check status failed: {}", e)))?;

            let status_json: serde_json::Value = status_response
                .json()
                .await
                .map_err(|e| AiError::Provider(format!("Parse status: {}", e)))?;

            let status = status_json["status"]
                .as_str()
                .ok_or_else(|| AiError::Provider("No status".to_string()))?;

            match status {
                "completed" => break status_json,
                "error" => {
                    let error_msg = status_json["error"].as_str().unwrap_or("Unknown error");
                    return Err(AiError::Provider(format!(
                        "Transcription error: {}",
                        error_msg
                    )));
                }
                _ => {
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                }
            }
        };

        let text = result["text"]
            .as_str()
            .ok_or_else(|| AiError::Provider("No text in response".to_string()))?
            .to_string();

        let duration = result["audio_duration"].as_f64();
        let language = result["language_code"].as_str().map(|s| s.to_string());

        Ok(SttResponse {
            id: format!("assemblyai-{}", chrono::Utc::now().timestamp()),
            provider: "assemblyai".to_string(),
            model: "default".to_string(),
            text,
            language,
            confidence: None,
            duration,
            segments: None,
        })
    }
}
