//! Real-time Streaming AI Capabilities
//!
//! Provides WebSocket-based real-time audio and video streaming capabilities
//! using OpenAI Realtime API, Deepgram, and other providers.

use super::AiError;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::mpsc;

/// Real-time session type
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RealtimeSessionType {
    Audio,
    Video,
    AudioVideo,
}

/// Connection state for real-time sessions
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionState {
    Connecting,
    Connected,
    Disconnected,
    Error(String),
}

impl Default for ConnectionState {
    fn default() -> Self {
        Self::Connecting
    }
}

/// Real-time event types
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RealtimeEvent {
    /// Audio/video data sent to the server
    InputAudio { data: Vec<u8>, timestamp_ms: u64 },

    /// Audio/video data received from the server
    OutputAudio { data: Vec<u8>, timestamp_ms: u64 },

    /// Transcription result
    Transcript {
        text: String,
        is_final: bool,
        timestamp_ms: u64,
    },

    /// LLM response delta
    ResponseDelta { text: String },

    /// Session configuration update
    SessionConfig { state: ConnectionState },

    /// Error event
    Error { message: String },

    /// Keep-alive ping
    Ping,

    /// Keep-alive pong
    Pong,
}

/// Configuration for real-time capabilities
#[derive(Debug, Clone, Default)]
pub struct RealtimeConfig {
    /// OpenAI API key for Realtime API
    pub openai_api_key: Option<String>,
    /// OpenAI Realtime API URL
    pub openai_realtime_url: Option<String>,
    /// Deepgram API key for streaming STT
    pub deepgram_api_key: Option<String>,
    /// Deepgram streaming URL
    pub deepgram_url: Option<String>,
    /// ElevenLabs API key for streaming TTS
    pub elevenlabs_api_key: Option<String>,
    /// Default voice for streaming TTS
    pub default_voice: Option<String>,
    /// Input sample rate (Hz)
    pub input_sample_rate: u32,
    /// Output sample rate (Hz)
    pub output_sample_rate: u32,
}

/// Real-time session handle
#[derive(Debug)]
pub struct RealtimeSession {
    pub id: String,
    pub session_type: RealtimeSessionType,
    pub state: ConnectionState,
    events_tx: mpsc::Sender<RealtimeEvent>,
    // events_rx is not Clone, so we don't derive Clone for RealtimeSession
}

impl Clone for RealtimeSession {
    fn clone(&self) -> Self {
        Self {
            id: self.id.clone(),
            session_type: self.session_type,
            state: self.state.clone(),
            events_tx: self.events_tx.clone(),
        }
    }
}

impl RealtimeSession {
    pub fn new(id: String, session_type: RealtimeSessionType) -> Self {
        let (events_tx, _) = mpsc::channel(100);
        Self {
            id,
            session_type,
            state: ConnectionState::Connecting,
            events_tx,
        }
    }

    /// Get event receiver for processing (consumes self since receiver is not Clone)
    pub fn into_receiver(self) -> (RealtimeSession, mpsc::Receiver<RealtimeEvent>) {
        let (events_tx, events_rx) = mpsc::channel(100);
        let mut session = self;
        session.events_tx = events_tx;
        (session, events_rx)
    }

    /// Send input audio to the session
    pub async fn send_audio(&self, data: Vec<u8>, timestamp_ms: u64) -> Result<(), AiError> {
        self.events_tx
            .send(RealtimeEvent::InputAudio { data, timestamp_ms })
            .await
            .map_err(|e| AiError::Provider(e.to_string()))
    }

    /// Check if session is connected
    pub fn is_connected(&self) -> bool {
        self.state == ConnectionState::Connected
    }
}

/// Trait for real-time streaming providers
#[async_trait]
pub trait RealtimeProvider: Send + Sync {
    /// Get provider name
    fn name(&self) -> &'static str;

    /// Get provider version
    fn version(&self) -> &'static str;

    /// Check if provider supports audio streaming
    fn supports_audio(&self) -> bool;

    /// Check if provider supports video streaming
    fn supports_video(&self) -> bool;

    /// Create a new real-time session
    async fn create_session(
        &self,
        config: &RealtimeConfig,
        session_type: RealtimeSessionType,
    ) -> Result<RealtimeSession, AiError>;

    /// Stream audio data to the session
    async fn stream_audio(
        &self,
        session: &RealtimeSession,
        audio_data: &[u8],
    ) -> Result<(), AiError>;

    /// Receive event from session
    async fn receive_event(&self, session: &mut RealtimeSession) -> Option<RealtimeEvent>;

    /// Close the session
    async fn close_session(&self, session: &RealtimeSession) -> Result<(), AiError>;
}

/// OpenAI Realtime API Provider
#[derive(Clone)]
pub struct OpenAIRealtimeProvider {
    config: RealtimeConfig,
}

impl OpenAIRealtimeProvider {
    pub fn new(config: RealtimeConfig) -> Self {
        Self { config }
    }

    fn get_wss_url(&self) -> String {
        self.config
            .openai_realtime_url
            .clone()
            .unwrap_or_else(|| "wss://api.openai.com/v1/realtime".to_string())
    }
}

#[async_trait]
impl RealtimeProvider for OpenAIRealtimeProvider {
    fn name(&self) -> &'static str {
        "openai-realtime"
    }

    fn version(&self) -> &'static str {
        "1.0"
    }

    fn supports_audio(&self) -> bool {
        true
    }

    fn supports_video(&self) -> bool {
        true
    }

    async fn create_session(
        &self,
        config: &RealtimeConfig,
        session_type: RealtimeSessionType,
    ) -> Result<RealtimeSession, AiError> {
        let _api_key = config
            .openai_api_key
            .as_ref()
            .ok_or_else(|| AiError::InvalidApiKey("OpenAI API key required".to_string()))?;

        let session = RealtimeSession::new(
            format!("openai-realtime-{}", chrono::Utc::now().timestamp()),
            session_type,
        );

        // In a full implementation, this would establish a WebSocket connection
        // For now, we return a session that can be used with the streaming API
        Ok(session)
    }

    async fn stream_audio(
        &self,
        session: &RealtimeSession,
        _audio_data: &[u8],
    ) -> Result<(), AiError> {
        if !session.is_connected() {
            return Err(AiError::Provider("Session not connected".to_string()));
        }
        Ok(())
    }

    async fn receive_event(&self, _session: &mut RealtimeSession) -> Option<RealtimeEvent> {
        None
    }

    async fn close_session(&self, _session: &RealtimeSession) -> Result<(), AiError> {
        Ok(())
    }
}

/// Deepgram Streaming STT Provider
#[derive(Clone)]
pub struct DeepgramStreamingProvider {
    config: RealtimeConfig,
    client: reqwest::Client,
}

impl DeepgramStreamingProvider {
    pub fn new(config: RealtimeConfig) -> Self {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(300))
            .build()
            .unwrap_or_default();
        Self { config, client }
    }
}

#[async_trait]
impl RealtimeProvider for DeepgramStreamingProvider {
    fn name(&self) -> &'static str {
        "deepgram-streaming"
    }

    fn version(&self) -> &'static str {
        "1.0"
    }

    fn supports_audio(&self) -> bool {
        true
    }

    fn supports_video(&self) -> bool {
        false
    }

    async fn create_session(
        &self,
        config: &RealtimeConfig,
        _session_type: RealtimeSessionType,
    ) -> Result<RealtimeSession, AiError> {
        let _api_key = config
            .deepgram_api_key
            .as_ref()
            .ok_or_else(|| AiError::InvalidApiKey("Deepgram API key required".to_string()))?;

        let _url = format!(
            "wss://api.deepgram.com/v1/listen?punctuate=true&interim_results=true&encoding=linear16&sample_rate={}",
            config.input_sample_rate
        );

        let session = RealtimeSession::new(
            format!("deepgram-{}", chrono::Utc::now().timestamp()),
            RealtimeSessionType::Audio,
        );

        // In a full implementation, this would establish a WebSocket connection
        Ok(session)
    }

    async fn stream_audio(
        &self,
        session: &RealtimeSession,
        _audio_data: &[u8],
    ) -> Result<(), AiError> {
        if !session.is_connected() {
            return Err(AiError::Provider("Session not connected".to_string()));
        }
        Ok(())
    }

    async fn receive_event(&self, _session: &mut RealtimeSession) -> Option<RealtimeEvent> {
        None
    }

    async fn close_session(&self, _session: &RealtimeSession) -> Result<(), AiError> {
        Ok(())
    }
}

/// Real-time router for managing multiple providers
pub struct RealtimeRouter {
    providers: std::collections::HashMap<String, Arc<dyn RealtimeProvider>>,
    default_audio_provider: String,
    default_video_provider: String,
}

impl Default for RealtimeRouter {
    fn default() -> Self {
        Self::new()
    }
}

impl RealtimeRouter {
    pub fn new() -> Self {
        Self {
            providers: std::collections::HashMap::new(),
            default_audio_provider: String::new(),
            default_video_provider: String::new(),
        }
    }

    /// Register a real-time provider
    pub fn register_provider(
        &mut self,
        name: impl Into<String>,
        provider: Arc<dyn RealtimeProvider>,
    ) {
        let name = name.into();
        if provider.supports_audio() && self.default_audio_provider.is_empty() {
            self.default_audio_provider = name.clone();
        }
        if provider.supports_video() && self.default_video_provider.is_empty() {
            self.default_video_provider = name.clone();
        }
        self.providers.insert(name, provider);
    }

    /// Get provider by name
    pub fn get_provider(&self, name: &str) -> Option<Arc<dyn RealtimeProvider>> {
        self.providers.get(name).cloned()
    }

    /// Get default audio provider
    pub fn default_audio_provider(&self) -> Option<Arc<dyn RealtimeProvider>> {
        self.get_provider(&self.default_audio_provider)
    }

    /// Get default video provider
    pub fn default_video_provider(&self) -> Option<Arc<dyn RealtimeProvider>> {
        self.get_provider(&self.default_video_provider)
    }

    /// Create an audio streaming session
    pub async fn create_audio_session(
        &self,
        config: &RealtimeConfig,
    ) -> Result<RealtimeSession, AiError> {
        let provider = self.default_audio_provider().ok_or_else(|| {
            AiError::Provider("No audio streaming provider available".to_string())
        })?;
        provider
            .create_session(config, RealtimeSessionType::Audio)
            .await
    }

    /// Create a video streaming session
    pub async fn create_video_session(
        &self,
        config: &RealtimeConfig,
    ) -> Result<RealtimeSession, AiError> {
        let provider = self.default_video_provider().ok_or_else(|| {
            AiError::Provider("No video streaming provider available".to_string())
        })?;
        provider
            .create_session(config, RealtimeSessionType::Video)
            .await
    }

    /// Create an audio/video streaming session
    pub async fn create_av_session(
        &self,
        config: &RealtimeConfig,
    ) -> Result<RealtimeSession, AiError> {
        let provider = self
            .default_video_provider()
            .or_else(|| self.default_audio_provider())
            .ok_or_else(|| AiError::Provider("No streaming provider available".to_string()))?;
        provider
            .create_session(config, RealtimeSessionType::AudioVideo)
            .await
    }
}
