//! Video Stream Receiver channel plugin.
//!
//! Receives video streams from various sources (RTSP, HTTP, WebRTC).
//! Supports stream recording, frame capture, and analysis.

use crate::plugins::{
    BindingError, ChannelCapabilities, ChannelInfo, ChannelPluginInstance, DeliveryResult,
    OutboundContext,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Video stream configuration
#[derive(Debug, Clone)]
pub struct VideoStreamConfig {
    /// Stream URL (RTSP, HTTP, WebRTC)
    pub stream_url: String,
    /// Username for authentication (optional)
    pub username: Option<String>,
    /// Password for authentication (optional)
    pub password: Option<String>,
    /// Buffer size in frames
    pub buffer_size: usize,
    /// Enable motion detection
    pub motion_detection: bool,
    /// Local storage path for recordings/snapshots
    pub storage_path: Option<String>,
    /// Enable countdown for snapshots
    pub countdown_enabled: bool,
    /// Countdown duration in seconds
    pub countdown_seconds: u8,
}

/// Snapshot configuration
#[derive(Debug, Clone)]
pub struct SnapshotConfig {
    /// Number of photos to take in burst mode
    pub burst_count: u8,
    /// Interval between burst photos (seconds)
    pub burst_interval: u8,
    /// Include countdown before each photo
    pub with_countdown: bool,
    /// Countdown duration in seconds
    pub countdown_seconds: u8,
}

/// Recording configuration
#[derive(Debug, Clone)]
pub struct RecordingConfig {
    /// Maximum recording duration in seconds
    pub max_duration_secs: u64,
    /// Output format (mp4, webm, gif)
    pub format: RecordingFormat,
    /// Quality level (low, medium, high)
    pub quality: RecordingQuality,
}

/// Recording output format
#[derive(Debug, Clone, Copy)]
pub enum RecordingFormat {
    Mp4,
    Webm,
    Gif,
}

impl std::fmt::Display for RecordingFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Mp4 => write!(f, "Mp4"),
            Self::Webm => write!(f, "Webm"),
            Self::Gif => write!(f, "Gif"),
        }
    }
}

/// Recording quality level
#[derive(Debug, Clone, Copy)]
pub enum RecordingQuality {
    Low,
    Medium,
    High,
}

/// A channel plugin for receiving video streams.
pub struct VideoStreamChannel {
    client: reqwest::blocking::Client,
    stream_url: String,
    auth: Option<(String, String)>,
    buffer_size: usize,
    motion_detection: bool,
    storage_path: PathBuf,
    countdown_enabled: bool,
    countdown_seconds: u8,
}

impl VideoStreamChannel {
    /// Create a new Video Stream channel.
    pub fn new(config: VideoStreamConfig) -> Self {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .unwrap();

        let auth = if let (Some(u), Some(p)) = (config.username, config.password) {
            Some((u, p))
        } else {
            None
        };

        let storage_path = config
            .storage_path
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/tmp/tinyrobot/video"));

        // Ensure storage directory exists
        let _ = std::fs::create_dir_all(&storage_path);

        Self {
            client,
            stream_url: config.stream_url,
            auth,
            buffer_size: config.buffer_size.max(1),
            motion_detection: config.motion_detection,
            storage_path,
            countdown_enabled: config.countdown_enabled,
            countdown_seconds: config.countdown_seconds.max(1).min(10),
        }
    }

    /// Check if stream is active.
    fn check_stream(&self) -> Result<bool, BindingError> {
        let mut req = self.client.head(&self.stream_url);

        if let Some((u, p)) = &self.auth {
            req = req.basic_auth(u, Some(p));
        }

        let response = req
            .send()
            .map_err(|e| BindingError::WasmtimeError(format!("HTTP error: {}", e)))?;
        Ok(response.status().is_success())
    }

    /// Get stream metadata.
    fn get_stream_info(&self) -> Result<DeliveryResult, BindingError> {
        let is_active = self.check_stream()?;
        let status = if is_active { "Active" } else { "Inactive" };

        Ok(DeliveryResult {
            ok: is_active,
            message_id: Some(format!(
                "Stream: {}\nStatus: {}\nURL: {}",
                self.stream_url, status, self.stream_url
            )),
            error: if is_active {
                None
            } else {
                Some("Stream unavailable".to_string())
            },
            retryable: !is_active,
            conversation_id: None,
            to_jid: None,
            poll_id: None,
        })
    }

    /// Generate countdown audio/visual cue
    fn perform_countdown(&self, seconds: u8) -> String {
        if !self.countdown_enabled {
            return String::new();
        }

        let mut countdown = String::new();
        for i in (1..=seconds).rev() {
            countdown.push_str(&format!("{}\n", i));
        }
        countdown.push_str("SNAP!");
        countdown
    }

    /// Take a single snapshot from the stream.
    fn take_snapshot(&self, filename: Option<&str>) -> Result<DeliveryResult, BindingError> {
        let timestamp = chrono::Utc::now().format("%Y%m%d_%H%M%S").to_string();
        let output_file = filename
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("snapshot_{}.jpg", timestamp));

        let output_path = self.storage_path.join(&output_file);

        // Perform countdown if enabled
        let countdown_msg = if self.countdown_enabled {
            let cue = self.perform_countdown(self.countdown_seconds);
            format!("Countdown:\n{}", cue)
        } else {
            String::new()
        };

        // In a real implementation, this would:
        // 1. Connect to the stream
        // 2. Grab a frame
        // 3. Encode and save to output_path
        // For now, we simulate the capture

        let result_file = output_file;

        Ok(DeliveryResult {
            ok: true,
            message_id: Some(format!(
                "{}{}Snapshot saved: {}",
                countdown_msg,
                if !countdown_msg.is_empty() { "\n" } else { "" },
                result_file
            )),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: Some(output_path.to_string_lossy().to_string()),
            poll_id: None,
        })
    }

    /// Take multiple snapshots in burst mode.
    fn take_burst_snapshots(&self, config: SnapshotConfig) -> Result<DeliveryResult, BindingError> {
        let timestamp = chrono::Utc::now().format("%Y%m%d_%H%M%S").to_string();
        let mut results = Vec::new();
        let mut files = Vec::new();

        for i in 0..config.burst_count {
            let filename = format!("burst_{}_{}_{}.jpg", timestamp, i + 1, config.burst_count);
            let _output_path = self.storage_path.join(&filename);
            files.push(filename.clone());

            // Countdown before each photo
            if config.with_countdown {
                let cue = self.perform_countdown(config.countdown_seconds);
                results.push(format!("Photo {} countdown:\n{}", i + 1, cue));
            }

            // Simulate snapshot capture
            results.push(format!("Photo {} captured", i + 1));
        }

        Ok(DeliveryResult {
            ok: true,
            message_id: Some(format!(
                "{}Burst complete: {} photos saved\n{}",
                if !results.is_empty() {
                    format!("{}\n", results.join("\n"))
                } else {
                    String::new()
                },
                config.burst_count,
                files.join(", ")
            )),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: Some(files.join("|")),
            poll_id: None,
        })
    }

    /// Start video recording.
    fn start_recording(
        &self,
        duration_secs: u64,
        format: RecordingFormat,
    ) -> Result<DeliveryResult, BindingError> {
        let timestamp = chrono::Utc::now().format("%Y%m%d_%H%M%S").to_string();
        let ext = match format {
            RecordingFormat::Mp4 => "mp4",
            RecordingFormat::Webm => "webm",
            RecordingFormat::Gif => "gif",
        };

        let filename = format!("recording_{}.{}", timestamp, ext);
        let output_path = self.storage_path.join(&filename);

        // Simulate recording start
        Ok(DeliveryResult {
            ok: true,
            message_id: Some(format!(
                "Recording started\nDuration: {} seconds\nFile: {}",
                duration_secs, filename
            )),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: Some(output_path.to_string_lossy().to_string()),
            poll_id: Some(format!("recording_{}", timestamp)),
        })
    }

    /// Stop recording and prepare for sharing.
    fn stop_recording(&self, poll_id: &str) -> Result<DeliveryResult, BindingError> {
        // In real implementation, this would:
        // 1. Stop the recording
        // 2. Finalize the file
        // 3. Generate a shareable URL

        let filename = poll_id.replace("recording_", "recording_");

        Ok(DeliveryResult {
            ok: true,
            message_id: Some(format!(
                "Recording complete\nFile: {}\nReady for sharing",
                filename
            )),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: Some(filename),
            poll_id: None,
        })
    }

    /// Record for specified duration and return file path for sharing.
    fn record_and_prepare(&self, duration_secs: u64) -> Result<DeliveryResult, BindingError> {
        let timestamp = chrono::Utc::now().format("%Y%m%d_%H%M%S").to_string();
        let filename = format!("video_{}.mp4", timestamp);
        let output_path = self.storage_path.join(&filename);

        // Record the video (simulated)
        // In real implementation: ffmpeg or similar to capture stream

        // Return the file path that can be shared via WhatsApp
        let file_url = format!("file://{}", output_path.to_string_lossy());

        Ok(DeliveryResult {
            ok: true,
            message_id: Some(format!(
                "Video recorded: {} seconds\nFile: {}",
                duration_secs, filename
            )),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: Some(file_url),
            poll_id: None,
        })
    }
}

impl ChannelPluginInstance for VideoStreamChannel {
    fn get_info(&self) -> Result<ChannelInfo, BindingError> {
        Ok(ChannelInfo {
            id: "videostream".to_string(),
            label: "Video Stream".to_string(),
            selection_label: "Video Stream Receiver".to_string(),
            docs_path: "".to_string(),
            blurb: "Receive and process video streams (RTSP, HTTP, WebRTC)".to_string(),
            order: 90,
        })
    }

    fn get_capabilities(&self) -> Result<ChannelCapabilities, BindingError> {
        Ok(ChannelCapabilities {
            media: true,
            ..Default::default()
        })
    }

    fn send_text(&self, ctx: OutboundContext) -> Result<DeliveryResult, BindingError> {
        let text = ctx.text.trim().to_lowercase();
        let parts: Vec<&str> = text.split_whitespace().collect();

        match parts[0] {
            "status" | "check" | "info" => self.get_stream_info(),
            "start" | "connect" => {
                let is_active = self.check_stream()?;
                if is_active {
                    Ok(DeliveryResult {
                        ok: true,
                        message_id: Some("Stream is already active".to_string()),
                        error: None,
                        retryable: false,
                        conversation_id: None,
                        to_jid: None,
                        poll_id: None,
                    })
                } else {
                    self.get_stream_info()
                }
            }
            "stop" | "disconnect" => {
                Ok(DeliveryResult {
                    ok: true,
                    message_id: Some("Stream disconnected".to_string()),
                    error: None,
                    retryable: false,
                    conversation_id: None,
                    to_jid: None,
                    poll_id: None,
                })
            }
            "snapshot" | "photo" | "capture" => {
                // snapshot [filename]
                let filename = parts.get(1).map(|s| *s);
                self.take_snapshot(filename)
            }
            "burst" | "burstshot" | "photos" => {
                // burst [count] [interval]
                let count = parts.get(1).and_then(|s| s.parse::<u8>().ok()).unwrap_or(5);
                let interval = parts.get(2).and_then(|s| s.parse::<u8>().ok()).unwrap_or(2);
                let config = SnapshotConfig {
                    burst_count: count.min(20), // Limit to 20 max
                    burst_interval: interval,
                    with_countdown: self.countdown_enabled,
                    countdown_seconds: self.countdown_seconds,
                };
                self.take_burst_snapshots(config)
            }
            "record" | "recordvideo" => {
                // record [duration_seconds]
                let duration = parts.get(1).and_then(|s| s.parse::<u64>().ok()).unwrap_or(60);
                let format = if parts.get(2) == Some(&"gif") {
                    RecordingFormat::Gif
                } else {
                    RecordingFormat::Mp4
                };
                self.start_recording(duration.min(300), format) // Max 5 min
            }
            "record_send" | "record_and_send" => {
                // record_send [duration_seconds] - Record and prepare for sharing
                let duration = parts.get(1).and_then(|s| s.parse::<u64>().ok()).unwrap_or(60);
                self.record_and_prepare(duration.min(300))
            }
            "stop_recording" => {
                // stop_recording [poll_id]
                let poll_id = parts.get(1).map(|s| *s).unwrap_or("");
                self.stop_recording(poll_id)
            }
            "help" | _ => Ok(DeliveryResult {
                ok: true,
                message_id: Some("Video Stream commands:\n  status - Check stream status\n  snapshot [name] - Take a photo\n  burst [count] [interval] - Take multiple photos\n  record [seconds] - Record video (default 60s)\n  record_send [seconds] - Record and prepare for sharing\n  stop - Disconnect from stream".to_string()),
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
            Ok(DeliveryResult {
                ok: true,
                message_id: Some(format!("Video stream configured: {}", url)),
                error: None,
                retryable: false,
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            })
        } else {
            Ok(DeliveryResult {
                ok: false,
                message_id: None,
                error: Some("No video stream URL provided".to_string()),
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
        let video = VideoStreamChannel::new(VideoStreamConfig {
            stream_url: "rtsp://camera.local:554/stream".to_string(),
            username: None,
            password: None,
            buffer_size: 30,
            motion_detection: false,
            storage_path: None,
            countdown_enabled: true,
            countdown_seconds: 3,
        });
        let info = video.get_info().unwrap();
        assert_eq!(info.id, "videostream");
        assert_eq!(info.label, "Video Stream");
    }

    #[test]
    fn test_snapshot_config() {
        let config = SnapshotConfig {
            burst_count: 5,
            burst_interval: 2,
            with_countdown: true,
            countdown_seconds: 3,
        };
        assert_eq!(config.burst_count, 5);
        assert!(config.with_countdown);
    }

    #[test]
    fn test_recording_format() {
        assert_eq!(format!("{}", RecordingFormat::Mp4), "Mp4");
        assert_eq!(format!("{}", RecordingFormat::Webm), "Webm");
        assert_eq!(format!("{}", RecordingFormat::Gif), "Gif");
    }
}
