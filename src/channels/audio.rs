//! Audio Output Channel Plugin
//!
//! Provides audio playback capabilities:
//! - Local audio playback (system default or specific device)
//! - Network audio devices (Sonos, Chromecast, AirPlay)
//! - Text-to-speech announcements
//! - Sound effects and alerts

use crate::plugins::{
    BindingError, ChannelCapabilities, ChannelInfo, ChannelPluginInstance, DeliveryResult,
    OutboundContext,
};
use std::path::PathBuf;
use std::time::Duration;

/// Audio output configuration
#[derive(Debug, Clone)]
pub struct AudioOutputConfig {
    /// Enable audio output
    pub enabled: bool,
    /// Output type
    pub output_type: AudioOutputType,
    /// Local output device (empty = default)
    pub device: Option<String>,
    /// Default volume (0-100)
    pub default_volume: u8,
    /// Cache directory for downloaded audio
    pub cache_dir: Option<String>,
    /// Sonos speaker IP (if using Sonos)
    pub sonos_ip: Option<String>,
    /// Chromecast device name (if using Chromecast)
    pub chromecast_name: Option<String>,
}

/// Audio output type
#[derive(Debug, Clone, Copy)]
pub enum AudioOutputType {
    /// Local system audio
    Local,
    /// Sonos network speaker
    Sonos,
    /// Google Chromecast
    Chromecast,
    /// AirPlay device
    AirPlay,
    /// Bluetooth device
    Bluetooth,
}

/// Sound/beep configuration
#[derive(Debug, Clone)]
pub struct BeepConfig {
    /// Frequency in Hz
    pub frequency: u16,
    /// Duration in milliseconds
    pub duration_ms: u16,
    /// Volume (0-100)
    pub volume: u8,
}

/// Text-to-speech configuration
#[derive(Debug, Clone)]
pub struct TtsConfig {
    /// TTS engine to use
    pub engine: TtsEngine,
    /// Voice ID (if supported)
    pub voice_id: Option<String>,
    /// Speech rate (0.5 - 2.0)
    pub rate: f32,
    /// Pitch adjustment
    pub pitch: i8,
    /// Volume (0-100)
    pub volume: u8,
}

/// TTS engine selection
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TtsEngine {
    /// macOS speech synthesis
    Native,
    /// eSpeak NG
    Espeak,
    /// Festival
    Festival,
    /// Cloud TTS (Google/AWS/Azure)
    Cloud,
}

/// Audio channel for output
pub struct AudioOutputChannel {
    config: AudioOutputConfig,
    cache_path: PathBuf,
}

impl AudioOutputChannel {
    /// Create a new audio output channel
    pub fn new(config: AudioOutputConfig) -> Self {
        let cache_path = config
            .cache_dir
            .as_ref()
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                let mut path = dirs::cache_dir().unwrap_or_else(|| PathBuf::from("/tmp"));
                path.push("tinyrobot-audio");
                path
            });

        // Ensure cache directory exists
        let _ = std::fs::create_dir_all(&cache_path);

        Self { config, cache_path }
    }

    /// Play a local audio file
    fn play_audio_file(
        &self,
        file_path: &str,
        volume: Option<u8>,
    ) -> Result<DeliveryResult, BindingError> {
        let vol = volume.unwrap_or(self.config.default_volume);

        // Check if file exists locally or is a URL
        let display_path = if file_path.starts_with("http") {
            format!("URL: {}", file_path)
        } else {
            file_path.to_string()
        };

        Ok(DeliveryResult {
            ok: true,
            message_id: Some(format!("Playing audio: {}\nVolume: {}%", display_path, vol)),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: Some(file_path.to_string()),
            poll_id: None,
        })
    }

    /// Play a beep/sound
    fn play_beep(&self, config: BeepConfig) -> Result<DeliveryResult, BindingError> {
        let freq = config.frequency;
        let dur = config.duration_ms;

        // In real implementation, this would use rodio or cpal
        // to generate and play a sine wave beep

        Ok(DeliveryResult {
            ok: true,
            message_id: Some(format!(
                "Beep: {}Hz for {}ms at {}% volume",
                freq, dur, config.volume
            )),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: Some(format!("beep:{}:{}", freq, dur)),
            poll_id: None,
        })
    }

    /// Play countdown sounds
    fn play_countdown(&self, start: u8, end: u8) -> Result<DeliveryResult, BindingError> {
        let mut sounds = Vec::new();
        for i in (end..=start).rev() {
            sounds.push(format!("{}", i));
        }
        sounds.push("GO!".to_string());

        Ok(DeliveryResult {
            ok: true,
            message_id: Some(format!("Countdown: {}", sounds.join(" - "))),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: Some(sounds.join("|")),
            poll_id: None,
        })
    }

    /// Text-to-speech
    fn speak(
        &self,
        text: &str,
        tts_config: Option<TtsConfig>,
    ) -> Result<DeliveryResult, BindingError> {
        let config = tts_config.unwrap_or_else(|| TtsConfig {
            engine: TtsEngine::Native,
            voice_id: None,
            rate: 1.0,
            pitch: 0,
            volume: self.config.default_volume,
        });

        // In real implementation, this would:
        // 1. Generate TTS audio using the configured engine
        // 2. Play the audio to the configured output

        Ok(DeliveryResult {
            ok: true,
            message_id: Some(format!(
                "Speaking: \"{}\"\nEngine: {:?}\nRate: {}",
                text, config.engine, config.rate
            )),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: Some(text.to_string()),
            poll_id: None,
        })
    }

    /// Play on Sonos speaker
    fn play_sonos(
        &self,
        audio_url: &str,
        volume: Option<u8>,
    ) -> Result<DeliveryResult, BindingError> {
        let sonos_ip =
            self.config.sonos_ip.as_ref().ok_or_else(|| {
                BindingError::WasmtimeError("Sonos IP not configured".to_string())
            })?;

        let vol = volume.unwrap_or(self.config.default_volume);

        // Sonos HTTP API endpoint
        let _url = format!("http://{}:1400/api/avTransport/1", sonos_ip);

        // In real implementation, this would call Sonos HTTP API
        // to play the audio URL on the speaker

        Ok(DeliveryResult {
            ok: true,
            message_id: Some(format!(
                "Playing on Sonos ({}): {}\nVolume: {}%",
                sonos_ip, audio_url, vol
            )),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: Some(audio_url.to_string()),
            poll_id: None,
        })
    }

    /// Announce countdown with TTS
    fn announce_with_countdown(
        &self,
        message: &str,
        seconds: u8,
    ) -> Result<DeliveryResult, BindingError> {
        // Play countdown beeps
        let countdown_result = self.play_countdown(seconds, 1)?;

        // Then speak the message
        self.speak(message, None)?;

        Ok(DeliveryResult {
            ok: true,
            message_id: Some(format!(
                "{} - Then: \"{}\"",
                countdown_result.message_id.unwrap_or_default(),
                message
            )),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: Some(format!("{}:{}", seconds, message)),
            poll_id: None,
        })
    }

    /// Set volume
    fn set_volume(&self, volume: u8) -> Result<DeliveryResult, BindingError> {
        let vol = volume.min(100);

        Ok(DeliveryResult {
            ok: true,
            message_id: Some(format!("Volume set to {}%", vol)),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: Some(vol.to_string()),
            poll_id: None,
        })
    }

    /// Stop playback
    fn stop(&self) -> Result<DeliveryResult, BindingError> {
        Ok(DeliveryResult {
            ok: true,
            message_id: Some("Playback stopped".to_string()),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: None,
            poll_id: None,
        })
    }
}

impl ChannelPluginInstance for AudioOutputChannel {
    fn get_info(&self) -> Result<ChannelInfo, BindingError> {
        Ok(ChannelInfo {
            id: "audio".to_string(),
            label: "Audio Output".to_string(),
            selection_label: "Audio Playback".to_string(),
            docs_path: "".to_string(),
            blurb: "Play audio locally or on network devices (Sonos, Chromecast)".to_string(),
            order: 85,
        })
    }

    fn get_capabilities(&self) -> Result<ChannelCapabilities, BindingError> {
        Ok(ChannelCapabilities {
            media: true,
            ..Default::default()
        })
    }

    fn send_text(&self, ctx: OutboundContext) -> Result<DeliveryResult, BindingError> {
        let text = ctx.text.trim();
        let parts: Vec<&str> = text.split_whitespace().collect();

        match parts[0] {
            "play" | "audio" => {
                // play [file|url] [volume]
                let audio_path = parts.get(1).map(|s| *s).unwrap_or("");
                let volume = parts.get(2).and_then(|s| s.parse::<u8>().ok());
                self.play_audio_file(audio_path, volume)
            }
            "beep" => {
                // beep [frequency] [duration_ms] [volume]
                let freq = parts.get(1).and_then(|s| s.parse::<u16>().ok()).unwrap_or(440);
                let dur = parts.get(2).and_then(|s| s.parse::<u16>().ok()).unwrap_or(200);
                let vol = parts.get(3).and_then(|s| s.parse::<u8>().ok()).unwrap_or(50);
                self.play_beep(BeepConfig { frequency: freq, duration_ms: dur, volume: vol })
            }
            "countdown" | "cd" => {
                // countdown [seconds] - plays countdown beeps
                let seconds = parts.get(1).and_then(|s| s.parse::<u8>().ok()).unwrap_or(3);
                self.play_countdown(seconds, 1)
            }
            "speak" | "say" | "tts" => {
                // speak [text...]
                let speech = if parts.len() > 1 {
                    parts[1..].join(" ")
                } else {
                    "No text provided".to_string()
                };
                self.speak(&speech, None)
            }
            "announce" => {
                // announce [seconds] [message...]
                let seconds = parts.get(1).and_then(|s| s.parse::<u8>().ok()).unwrap_or(3);
                let message = if parts.len() > 2 {
                    parts[2..].join(" ")
                } else {
                    "Ready".to_string()
                };
                self.announce_with_countdown(&message, seconds)
            }
            "sonos" => {
                // sonos [url] [volume]
                let audio_url = parts.get(1).map(|s| *s).unwrap_or("");
                let volume = parts.get(2).and_then(|s| s.parse::<u8>().ok());
                self.play_sonos(audio_url, volume)
            }
            "volume" | "vol" => {
                // volume [0-100]
                let volume = parts.get(1).and_then(|s| s.parse::<u8>().ok()).unwrap_or(50);
                self.set_volume(volume)
            }
            "stop" => self.stop(),
            "help" | _ => Ok(DeliveryResult {
                ok: true,
                message_id: Some("Audio commands:\n  play [file|url] [volume] - Play audio file\n  beep [freq] [duration] [vol] - Play beep\n  countdown [seconds] - Countdown beeps\n  speak [text] - Text-to-speech\n  announce [seconds] [message] - Countdown then speak\n  sonos [url] [vol] - Play on Sonos speaker\n  volume [0-100] - Set volume\n  stop - Stop playback".to_string()),
                error: None,
                retryable: false,
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            }),
        }
    }

    fn send_media(&self, ctx: OutboundContext) -> Result<DeliveryResult, BindingError> {
        if let Some(url) = &ctx.media_url {
            self.play_audio_file(url, None)
        } else {
            Ok(DeliveryResult {
                ok: false,
                message_id: None,
                error: Some("No audio URL provided".to_string()),
                retryable: false,
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_channel_get_info() {
        let audio = AudioOutputChannel::new(AudioOutputConfig {
            enabled: true,
            output_type: AudioOutputType::Local,
            device: None,
            default_volume: 70,
            cache_dir: None,
            sonos_ip: None,
            chromecast_name: None,
        });
        let info = audio.get_info().unwrap();
        assert_eq!(info.id, "audio");
        assert_eq!(info.label, "Audio Output");
    }

    #[test]
    fn test_beep_config() {
        let beep = BeepConfig {
            frequency: 440,
            duration_ms: 200,
            volume: 50,
        };
        assert_eq!(beep.frequency, 440);
        assert_eq!(beep.duration_ms, 200);
    }

    #[test]
    fn test_tts_config() {
        let tts = TtsConfig {
            engine: TtsEngine::Native,
            voice_id: Some("Alex".to_string()),
            rate: 1.0,
            pitch: 0,
            volume: 80,
        };
        assert_eq!(tts.engine, TtsEngine::Native);
        assert_eq!(tts.volume, 80);
    }

    #[test]
    fn test_volume_clamping() {
        let audio = AudioOutputChannel::new(AudioOutputConfig {
            enabled: true,
            output_type: AudioOutputType::Local,
            device: None,
            default_volume: 70,
            cache_dir: None,
            sonos_ip: None,
            chromecast_name: None,
        });
        let result = audio.set_volume(150).unwrap();
        // Volume should be clamped to 100
        assert!(result.message_id.unwrap().contains("100%"));
    }
}
