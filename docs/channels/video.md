# Video Stream Channel

The Video Stream channel provides capabilities for receiving video streams from various sources and capturing frames.

## Features

- **Stream Sources**: RTSP, HTTP, WebRTC
- **Frame Capture**: Take single snapshots or burst photos
- **Recording**: Record video clips with configurable duration
- **Countdown**: Visual/audio countdown before captures
- **Motion Detection**: Optional motion detection alerts

## Configuration

```json5
{
  "channels": {
    "videostream": {
      "enabled": true,
      "stream_url": "rtsp://camera.local:554/stream",
      "username": "admin",           // Optional
      "password": "secret",          // Optional
      "buffer_size": 30,
      "motion_detection": false,
      "storage_path": "/var/lib/tinyrobot/video",
      "countdown_enabled": true,
      "countdown_seconds": 3
    }
  }
}
```

## Tools

| Tool | Description |
|------|-------------|
| `videostream_status` | Check stream connection status |
| `videostream_snapshot` | Capture a single frame |
| `videostream_burst` | Capture multiple frames in burst mode |
| `videostream_record` | Record video clip |
| `videostream_record_send` | Record and prepare for sharing |

## Usage

### Take a Photo with Countdown

```
AI: "Take a photo from the front door camera"

Tool: videostream_snapshot
Result: "Countdown: 3, 2, 1, SNAP! Photo saved: snapshot_20250131_143022.jpg"
```

### Burst Photos

```
AI: "Take 5 photos with 2 second intervals"

Tool: videostream_burst({"count": 5, "interval": 2})
Result: "Burst complete: 5 photos saved"
```

### Record Video

```
AI: "Record a 30 second video"

Tool: videostream_record({"duration": 30})
Result: "Recording started. Duration: 30 seconds. File: recording_20250131_143045.mp4"
```

### Record and Send

```
AI: "Record a 1 minute video and send it to WhatsApp"

Tool: videostream_record_send({"duration": 60})
Result: "Video recorded: 60 seconds. File: video_20250131_143100.mp4"
// Then send via WhatsApp channel with the file URL
```

## File Locations

- **Snapshots**: `/var/lib/tinyrobot/video/snapshot_YYYYMMDD_HHMMSS.jpg`
- **Burst Photos**: `/var/lib/tinyrobot/video/burst_YYYYMMDD_HHMMSS_N_M.jpg`
- **Recordings**: `/var/lib/tinyrobot/video/recording_YYYYMMDD_HHMMSS.mp4`

## Security Considerations

- Limit access to stream URLs to authorized users
- Store authentication credentials securely
- Consider network isolation for camera streams

## See Also

- [Audio Output Channel](audio.md) - For audio announcements with countdown
- [WhatsApp Channel](whatsapp.md) - For sharing video via WhatsApp
