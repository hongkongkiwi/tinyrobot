# Audio Output Channel

The Audio Output channel provides audio playback capabilities for local system audio and network audio devices.

## Features

- **Local Playback**: System audio output
- **Network Devices**: Sonos, Chromecast, AirPlay, Bluetooth
- **Text-to-Speech**: Convert text to speech with multiple engines
- **Sound Effects**: Beeps, tones, alerts
- **Countdown Sounds**: Audio countdowns before actions

## Configuration

```json5
{
  "channels": {
    "audio": {
      "enabled": true,
      "output_type": "local",           // local, sonos, chromecast, airplay, bluetooth
      "device": "",                     // Empty = default device
      "default_volume": 70,             // 0-100
      "cache_dir": "/var/lib/tinyrobot/audio",
      "sonos_ip": "192.168.1.100",      // For Sonos output
      "chromecast_name": "Living Room"  // For Chromecast
    }
  }
}
```

## Tools

| Tool | Description |
|------|-------------|
| `audio_play` | Play an audio file |
| `audio_beep` | Play a beep with configurable frequency/duration |
| `audio_countdown` | Play countdown sounds |
| `audio_speak` | Text-to-speech synthesis |
| `audio_announce` | Countdown + TTS announcement |
| `audio_sonos` | Play audio on Sonos speaker |
| `audio_volume` | Set playback volume |
| `audio_stop` | Stop all playback |

## Usage

### Play Audio File

```
AI: "Play the welcome sound"

Tool: audio_play({"file": "/sounds/welcome.mp3", "volume": 80})
Result: "Playing audio: /sounds/welcome.mp3. Volume: 80%"
```

### Audio Countdown

```
AI: "Give me a 5 second countdown"

Tool: audio_countdown({"seconds": 5})
Result: "Countdown: 5 - 4 - 3 - 2 - 1 - GO!"
```

### Text-to-Speech

```
AI: "Announce: The front door has been opened"

Tool: audio_speak({"text": "The front door has been opened", "rate": 1.0})
Result: "Speaking: 'The front door has been opened'"
```

### Countdown + Announcement

```
AI: "In 3 seconds, announce that dinner is ready"

Tool: audio_announce({"seconds": 3, "message": "Dinner is ready! Please come to the kitchen."})
Result: "3... 2... 1... Then: 'Dinner is ready! Please come to the kitchen.'"
```

### Play on Sonos

```
AI: "Play this podcast on the living room Sonos"

Tool: audio_sonos({"url": "https://podcast.example.com/episode.mp3", "volume": 50})
Result: "Playing on Sonos (192.168.1.100): https://podcast.example.com/episode.mp3. Volume: 50%"
```

### Set Volume

```
AI: "Set audio volume to 50%"

Tool: audio_volume({"volume": 50})
Result: "Volume set to 50%"
```

## TTS Engines

| Engine | Platform | Quality |
|--------|----------|---------|
| Native | macOS | High (Siri voices) |
| Espeak | Linux | Low (robotic) |
| Festival | Linux | Medium |
| Cloud | All | Depends on provider |

## Common Use Cases

### Doorbell Announcement

```
// When motion detected:
Tool: audio_announce({
  "seconds": 3,
  "message": "Someone is at the front door"
})
```

### Timer Alert

```
// After a timer completes:
Tool: audio_countdown({"seconds": 3})
Tool: audio_speak({"text": "Timer complete"})
```

### Security Alert

```
// When security event detected:
Tool: audio_beep({"frequency": 880, "duration": 500, "volume": 100})
Tool: audio_speak({"text": "Security alert: Motion detected at front door"})
```

## See Also

- [Video Stream Channel](video.md) - For video with audio countdown
