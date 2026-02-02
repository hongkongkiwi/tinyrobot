# Channel Architecture

Tinyrobot provides a unified messaging architecture that supports multiple communication channels. This document describes all available channel types, their configuration, and platform compatibility.

## Overview

Channels in Tinyrobot are modular components that handle communication with different messaging platforms. Each channel implements a common interface, allowing agents to send and receive messages through various services without channel-specific code.

```
┌─────────────────────────────────────────────────────────────────┐
│                         Agent / Core                             │
└───────────────────────────────┬─────────────────────────────────┘
                                │
                    ┌───────────┴───────────┐
                    ▼                       ▼
            ┌─────────────┐         ┌─────────────┐
            │  Channel    │         │  Channel    │
            │  Registry   │         │  Interface  │
            └─────────────┘         └─────────────┘
                    │                       │
        ┌───────────┼───────────┬───────────┼───────────┐
        ▼           ▼           ▼           ▼           ▼
    ┌───────┐  ┌───────┐  ┌───────┐  ┌───────┐  ┌───────┐
    │WhatsApp│  │Telegram│  │Discord│  │ Slack │  │Email  │
    └───────┘  └───────┘  └───────┘  └───────┘  └───────┘
```

## Channel Types

### Messaging Platforms

#### WhatsApp

| Feature | Status | Notes |
|---------|--------|-------|
| Text messages | Supported | Full support |
| Media messages | Supported | Images, video, audio, documents |
| Multi-media | Supported | Multiple attachments per message |
| Location sharing | Supported | Send and receive locations |
| Contact sharing | Supported | vCard format |
| Call notifications | Supported | Incoming/outgoing call webhooks |

**Configuration:**
```json5
{
  "channels": {
    "whatsapp": {
      "enabled": true,
      "type": "whatsapp",
      "accountSid": "${WHATSAPP_ACCOUNT_SID}",
      "authToken": "${WHATSAPP_AUTH_TOKEN}",
      "phoneNumber": "+1234567890"
    }
  }
}
```

**Environment Variables:**
- `WHATSAPP_ACCOUNT_SID` - Twilio Account SID
- `WHATSAPP_AUTH_TOKEN` - Twilio Auth Token

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Supported | Full functionality |
| Linux | Supported | Full functionality |
| Windows | Supported | Full functionality |

---

#### Telegram

| Feature | Status | Notes |
|---------|--------|-------|
| Text messages | Supported | Markdown/HTML formatting |
| Media messages | Supported | Photos, videos, audio, documents |
| Inline keyboards | Supported | Interactive buttons |
| Inline mode | Supported | Bot commands in any chat |
| Webhooks | Supported | Real-time updates |
| Polls | Supported | Create and vote |

**Configuration:**
```json5
{
  "channels": {
    "telegram": {
      "enabled": true,
      "type": "telegram",
      "botToken": "${TELEGRAM_BOT_TOKEN}",
      "webhookUrl": "https://your-server.com/hooks/telegram"
    }
  }
}
```

**Environment Variables:**
- `TELEGRAM_BOT_TOKEN` - Telegram Bot API token

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Supported | Full functionality |
| Linux | Supported | Full functionality |
| Windows | Supported | Full functionality |

---

#### Discord

| Feature | Status | Notes |
|---------|--------|-------|
| Text messages | Supported | Rich formatting |
| Embeds | Supported | Rich embed support |
| Reactions | Supported | Add/remove reactions |
| Slash commands | Supported | Interactive commands |
| Message components | Supported | Buttons, select menus |
| Voice | Partial | Read-only for now |

**Configuration:**
```json5
{
  "channels": {
    "discord": {
      "enabled": true,
      "type": "discord",
      "botToken": "${DISCORD_BOT_TOKEN}",
      "guildId": "123456789",
      "channelId": "987654321"
    }
  }
}
```

**Environment Variables:**
- `DISCORD_BOT_TOKEN` - Discord Bot token

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Supported | Full functionality |
| Linux | Supported | Full functionality |
| Windows | Supported | Full functionality |

---

#### Slack

| Feature | Status | Notes |
|---------|--------|-------|
| Text messages | Supported | Block Kit formatting |
| Block Kit | Supported | Rich UI components |
| Interactive messages | Supported | Buttons, menus |
| File upload | Supported | Share files |
| Threads | Supported | Threaded replies |
| Reactions | Supported | Add emoji reactions |

**Configuration:**
```json5
{
  "channels": {
    "slack": {
      "enabled": true,
      "type": "slack",
      "botToken": "${SLACK_BOT_TOKEN}",
      "signingSecret": "${SLACK_SIGNING_SECRET}",
      "appToken": "${SLACK_APP_TOKEN}",
      "channelId": "C12345678"
    }
  }
}
```

**Environment Variables:**
- `SLACK_BOT_TOKEN` - Bot User OAuth Token
- `SLACK_SIGNING_SECRET` - App signing secret
- `SLACK_APP_TOKEN` - App-level token (for Socket Mode)

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Supported | Full functionality |
| Linux | Supported | Full functionality |
| Windows | Supported | Full functionality |

---

#### Microsoft Teams

| Feature | Status | Notes |
|---------|--------|-------|
| Text messages | Supported | Adaptive Cards |
| Adaptive Cards | Supported | Rich UI components |
| Mentions | Supported | @mentions support |
| Attachments | Supported | File sharing |
| Webhooks | Supported | Incoming webhooks |

**Configuration:**
```json5
{
  "channels": {
    "teams": {
      "enabled": true,
      "type": "teams",
      "tenantId": "${TEAMS_TENANT_ID}",
      "clientId": "${TEAMS_CLIENT_ID}",
      "clientSecret": "${TEAMS_CLIENT_SECRET}"
    }
  }
}
```

**Environment Variables:**
- `TEAMS_TENANT_ID` - Azure AD tenant ID
- `TEAMS_CLIENT_ID` - Application (client) ID
- `TEAMS_CLIENT_SECRET` - Client secret

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Supported | Full functionality |
| Linux | Supported | Full functionality |
| Windows | Supported | Full functionality |

---

### SMS and Voice

#### Twilio SMS

| Feature | Status | Notes |
|---------|--------|-------|
| SMS sending | Supported | Standard SMS |
| MMS | Supported | Media messages |
| Status callbacks | Supported | Delivery status |
| Phone numbers | Supported | Purchase/rent via API |

**Configuration:**
```json5
{
  "channels": {
    "twilio": {
      "enabled": true,
      "type": "twilio",
      "accountSid": "${TWILIO_ACCOUNT_SID}",
      "authToken": "${TWILIO_AUTH_TOKEN}",
      "fromNumber": "+1234567890"
    }
  }
}
```

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Supported | Full functionality |
| Linux | Supported | Full functionality |
| Windows | Supported | Full functionality |

---

#### MessageBird SMS

| Feature | Status | Notes |
|---------|--------|-------|
| SMS sending | Supported | Worldwide coverage |
| Number lookup | Supported | HLR lookup |
| Webhooks | Supported | Status callbacks |

**Configuration:**
```json5
{
  "channels": {
    "messagebird": {
      "enabled": true,
      "type": "messagebird",
      "apiKey": "${MESSAGEBIRD_API_KEY}",
      "fromNumber": "+1234567890"
    }
  }
}
```

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Supported | Full functionality |
| Linux | Supported | Full functionality |
| Windows | Supported | Full functionality |

---

### Email

#### Resend (Transactional Email)

| Feature | Status | Notes |
|---------|--------|-------|
| Email sending | Supported | Transactional email |
| HTML templates | Supported | Rich email content |
| Attachments | Supported | File attachments |
| Scheduled sending | Supported | Future delivery |

**Configuration:**
```json5
{
  "channels": {
    "resend": {
      "enabled": true,
      "type": "resend",
      "apiKey": "${RESEND_API_KEY}",
      "fromEmail": "bot@example.com",
      "fromName": "Tinyrobot Bot"
    }
  }
}
```

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Supported | Full functionality |
| Linux | Supported | Full functionality |
| Windows | Supported | Full functionality |

---

#### SMTP

| Feature | Status | Notes |
|---------|--------|-------|
| Email sending | Supported | Via SMTP server |
| TLS/SSL | Supported | Encrypted transport |
| Authentication | Supported | Multiple auth methods |
| Attachments | Supported | MIME attachments |

**Configuration:**
```json5
{
  "channels": {
    "smtp": {
      "enabled": true,
      "type": "smtp",
      "host": "smtp.example.com",
      "port": 587,
      "username": "${SMTP_USERNAME}",
      "password": "${SMTP_PASSWORD}",
      "fromEmail": "bot@example.com",
      "fromName": "Tinyrobot Bot"
    }
  }
}
```

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Supported | Full functionality |
| Linux | Supported | Full functionality |
| Windows | Supported | Full functionality |

---

### Webhooks

#### Outgoing Webhooks

| Feature | Status | Notes |
|---------|--------|-------|
| HTTP callbacks | Supported | JSON payload |
| Retry logic | Supported | Exponential backoff |
| Authentication | Supported | HMAC signatures |
| Custom headers | Supported | Include custom headers |

**Configuration:**
```json5
{
  "channels": {
    "webhook": {
      "enabled": true,
      "type": "webhook",
      "url": "https://your-server.com/webhook",
      "secret": "${WEBHOOK_SECRET}"
    }
  }
}
```

---

#### Incoming Webhooks

Tinyrobot accepts incoming webhooks at `/hooks/*` endpoints:

| Endpoint | Purpose |
|----------|---------|
| `POST /hooks/wake` | Wake the agent |
| `POST /hooks/agent` | Send message to agent |
| `POST /hooks/<mapping>` | Custom webhook mappings |

**Security:**
- Hooks token authentication
- Rate limiting
- Request validation

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Supported | Full functionality |
| Linux | Supported | Full functionality |
| Windows | Supported | Full functionality |

---

### Real-time Media

#### Video Stream

| Feature | Status | Notes |
|---------|--------|-------|
| Snapshot capture | Supported | JPEG/PNG images |
| Video recording | Supported | MP4/H.264 |
| Motion detection | Supported | Alert on motion |
| RTSP streams | Supported | IP camera support |

**Tools:**
- `videostream_snapshot` - Capture current frame
- `videostream_burst` - Capture rapid sequence
- `videostream_record` - Record to file
- `videostream_record_send` - Record and upload

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Supported | AVFoundation cameras |
| Linux | Supported | V4L2 cameras |
| Windows | Supported | DirectShow cameras |

---

#### Audio

| Feature | Status | Notes |
|---------|--------|-------|
| Audio playback | Supported | WAV/MP3/OGG |
| Text-to-Speech | Supported | Multiple engines |
| Voice announcements | Supported | Room announcements |
| Beep signals | Supported | Simple tones |
| Countdown audio | Supported | Audio countdowns |

**Tools:**
- `audio_play` - Play audio file
- `audio_speak` - Text-to-speech
- `audio_announce` - Room announcement
- `audio_beep` - Simple beep
- `audio_countdown` - Audio countdown

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Supported | Core Audio |
| Linux | Supported | ALSA/PulseAudio |
| Windows | Supported | WASAPI |

---

### Other Channels

#### Signal

| Feature | Status | Notes |
|---------|--------|-------|
| Text messages | Supported | Signal protocol E2E |
| Media messages | Supported | E2E encrypted |

**Configuration:**
```json5
{
  "channels": {
    "signal": {
      "enabled": true,
      "type": "signal",
      "signalService": "https://signal.example.com",
      "phoneNumber": "+1234567890"
    }
  }
}
```

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Supported | Requires Signal CLI |
| Linux | Supported | Requires Signal CLI |
| Windows | Partial | Experimental |

---

#### iMessage

| Feature | Status | Notes |
|---------|--------|-------|
| Text messages | Supported | Via bluebubbles/Airy |
| Media messages | Supported | Images, video |

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Supported | Requires jailbreak or server |
| Linux | Not Supported | No compatible backend |
| Windows | Not Supported | No compatible backend |

---

#### Matrix

| Feature | Status | Notes |
|---------|--------|-------|
| Text messages | Supported | Federated messaging |
| Media messages | Supported | Encrypted E2E |
| Rooms | Supported | Multiple rooms |

**Configuration:**
```json5
{
  "channels": {
    "matrix": {
      "enabled": true,
      "type": "matrix",
      "homeserver": "https://matrix.example.com",
      "username": "${MATRIX_USERNAME}",
      "password": "${MATRIX_PASSWORD}"
    }
  }
}
```

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Supported | Full functionality |
| Linux | Supported | Full functionality |
| Windows | Supported | Full functionality |

---

#### Line

| Feature | Status | Notes |
|---------|--------|-------|
| Text messages | Supported | Rich messages |
| Stickers | Supported | Line stickers |
| Images | Supported | Media support |

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Supported | Full functionality |
| Linux | Supported | Full functionality |
| Windows | Supported | Full functionality |

---

#### Zalo

| Feature | Status | Notes |
|---------|--------|-------|
| Text messages | Supported | Vietnamese messaging |
| Media messages | Supported | Images, video |

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Supported | Full functionality |
| Linux | Supported | Full functionality |
| Windows | Supported | Full functionality |

---

## Channel Status States

Each channel has a status that indicates its connection state:

| Status | Description |
|--------|-------------|
| `connected` | Channel is connected and ready |
| `disconnected` | Channel is disconnected |
| `connecting` | Channel is in the process of connecting |
| `error` | Channel encountered an error |
| `paused` | Channel is paused/suspended |
| `logged_out` | Channel was logged out explicitly |

---

## Channel Registry API

### List All Channels

```bash
curl http://localhost:8080/control/channels
```

Response:
```json
{
  "channels": [
    {
      "id": "whatsapp",
      "name": "WhatsApp",
      "status": "connected",
      "metadata": {
        "description": "Primary WhatsApp channel",
        "last_connected_at": 1709318400000
      }
    }
  ],
  "timestamp": 1709318400000
}
```

### Check Channel Status

```bash
curl http://localhost:8080/control/status
```

---

## Configuration Reference

### Channel Configuration Schema

```json5
{
  "channels": {
    "<channel-id>": {
      "enabled": true,
      "type": "<channel-type>",
      // Channel-specific configuration...
    }
  }
}
```

### Common Options

| Option | Type | Description |
|--------|------|-------------|
| `enabled` | Boolean | Enable/disable the channel |
| `type` | String | Channel type identifier |
| `description` | String | Human-readable description |
| `priority` | Number | Message routing priority |

---

## Best Practices

1. **Environment Variables**: Always use environment variables for secrets
2. **Error Handling**: Monitor channel status for connection issues
3. **Rate Limits**: Respect platform-specific rate limits
4. **Message Queuing**: Use message queuing for high-volume channels
5. **Health Checks**: Implement health checks for critical channels

---

## See Also

- [Tools Reference](tools-reference.mdx)
- [MCP Protocol](mcp/README.md)
- [API Reference](api-reference.mdx)
