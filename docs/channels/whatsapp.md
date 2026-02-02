# WhatsApp Channel

The WhatsApp channel enables sending and receiving WhatsApp messages via the Twilio API.

## Features

- **Send Messages**: Text messages to any WhatsApp number
- **Media Sharing**: Send images, videos, documents, audio
- **Receive Messages**: Webhook-based message receiving
- **Group Support**: Send to WhatsApp groups
- **Rich Media**: Support for various media types

## Configuration

```json5
{
  "channels": {
    "whatsapp": {
      "enabled": true,
      "account_sid": "ACxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
      "auth_token": "your_auth_token",
      "from_number": "whatsapp:+14155238886",
      "webhook_url": "https://your-server.com/webhooks/whatsapp",
      "media_base_url": "https://your-server.com/media"
    }
  }
}
```

## Getting Started

1. Create a Twilio account
2. Get a WhatsApp-enabled phone number
3. Configure the credentials in `config.json5`

## Tools

| Tool | Description |
|------|-------------|
| `whatsapp_send` | Send a text message |
| `whatsapp_send_media` | Send media (image, video, document) |
| `whatsapp_send_template` | Send WhatsApp template message |

## Usage

### Send Text Message

```
AI: "Send a message to John on WhatsApp"

Tool: whatsapp_send({
  "to": "whatsapp:+1234567890",
  "message": "Hello! This is a test message from Tinyrobot."
})
Result: "Message sent successfully. SID: SMxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"
```

### Send Image

```
AI: "Send the snapshot to WhatsApp"

Tool: whatsapp_send_media({
  "to": "whatsapp:+1234567890",
  "media_url": "file:///var/lib/tinyrobot/video/snapshot_20250131_143022.jpg",
  "caption": "Front door camera snapshot"
})
Result: "Image sent successfully"
```

### Send Video Recording

```
AI: "Send the 1 minute video to WhatsApp"

Tool: whatsapp_send_media({
  "to": "whatsapp:+1234567890",
  "media_url": "file:///var/lib/tinyrobot/video/video_20250131_143100.mp4",
  "caption": "Front door - 1 minute recording"
})
Result: "Video sent successfully"
```

### Send to Group

```
AI: "Send update to the family group"

Tool: whatsapp_send({
  "to": "whatsapp:+1234567890-1234567890",  // Group ID format
  "message": "Package has been delivered!"
})
Result: "Message sent to group"
```

## Media Types

| Type | MIME Types | Max Size |
|------|-----------|----------|
| Images | image/jpeg, image/png, image/gif | 5MB |
| Video | video/mp4, video/3gp | 16MB |
| Audio | audio/mp3, audio/wav, audio/ogg | 16MB |
| Documents | application/pdf, etc. | 100MB |

## Webhook Events

When messages are received, TinyRobot can trigger hooks:

```json5
{
  "hooks": {
    "whatsapp_message": {
      "on": "channel_message",
      "channel": "whatsapp",
      "action": "handle_incoming_message"
    }
  }
}
```

## Security Considerations

- Protect Twilio credentials
- Validate webhook signatures
- Use HTTPS for webhooks
- Rate limiting for outbound messages

## Troubleshooting

| Issue | Solution |
|-------|----------|
| Messages not sending | Check account SID and auth token |
| Media not delivered | Ensure media URL is publicly accessible |
| Webhook errors | Verify webhook URL is reachable and uses HTTPS |

## See Also

- [Video Stream Channel](video.md) - For capturing video to share
- [Audio Output Channel](audio.md) - For audio announcements
