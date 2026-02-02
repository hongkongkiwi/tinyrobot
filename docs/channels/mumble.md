# Mumble Channel

The Mumble channel provides integration with Mumble voice chat servers via the Murmur REST API. Mumble is a low-latency voice chat protocol commonly used for gaming and team communication.

## Features

- **Text Messages**: Send text messages to channels and users
- **Channel Management**: List channels, get channel information
- **User Management**: List users, get user info, kick/mute users
- **User Movement**: Move users between channels
- **Server Information**: Get server stats and version info

## Configuration

```json5
{
  "channels": {
    "mumble": {
      "enabled": true,
      "server_url": "https://mumble.example.com",
      "api_key": "your-mumble-api-key",
      "default_channel_id": 1,
      "enable_incoming": false,
      "poll_interval": 5
    }
  }
}
```

## Setup

1. Enable the Murmur REST API in your Mumble server configuration
2. Generate an API key for authentication
3. Configure the server URL and API key in Tinyrobot

## Tools

| Tool | Description |
|------|-------------|
| `mumble_send` | Send a text message to a channel |
| `mumble_send_private` | Send a private message to a user |
| `mumble_list_channels` | List all channels on the server |
| `mumble_list_users` | List all connected users |
| `mumble_get_user` | Get information about a specific user |
| `mumble_kick` | Kick a user from the server |
| `mumble_move` | Move a user to a different channel |
| `mumble_mute` | Mute or unmute a user |
| `mumble_server_info` | Get server information and statistics |

## Usage

### Send Message to Channel

```
AI: "Send an announcement to the General channel"

Tool: mumble_send({
  "channel_id": 2,
  "text": "Team meeting starting in 5 minutes!"
})
Result: "Message sent to channel 2"
```

### Send Private Message

```
AI: "Message User123 privately"

Tool: mumble_send_private({
  "session_id": 5,
  "text": "Please join the voice channel"
})
Result: "Private message sent to session 5"
```

### List Connected Users

```
AI: "Who is online in Mumble?"

Tool: mumble_list_users({})
Result: {
  "users": [
    {
      "session": 1,
      "name": "User123",
      "channel_id": 2,
      "is_muted": false
    }
  ]
}
```

### Move User to Channel

```
AI: "Move User123 to the AFK channel"

Tool: mumble_move({
  "session_id": 1,
  "channel_id": 5
})
Result: "User moved successfully"
```

### Mute Problematic User

```
AI: "Mute User456 who is causing issues"

Tool: mumble_mute({
  "session_id": 3,
  "muted": true
})
Result: "User muted successfully"
```

## Server Information

```json5
{
  "id": 1,
  "name": "Gaming Server",
  "uptime": 86400,
  "users_online": 12,
  "users_max": 100,
  "bandwidth": 1024000,
  "version": "1.4.0"
}
```

## Channel Structure

Channels in Mumble are hierarchical:

```
Root (0)
├── Lobby (1)
│   ├── General (2)
│   │   └── Gaming (3)
│   └── Voice Chat (4)
├── AFK (5)
└── Admin (6)
```

## Webhook Events

Configure webhooks for Mumble events:

```json5
{
  "hooks": {
    "mumble_user_joined": {
      "on": "channel_event",
      "channel": "mumble",
      "event": "user_connected",
      "action": "handle_user_joined"
    },
    "mumble_user_left": {
      "on": "channel_event",
      "channel": "mumble",
      "event": "user_disconnected",
      "action": "handle_user_left"
    }
  }
}
```

## Security Considerations

- Protect API keys carefully
- Restrict which users can perform administrative actions
- Log all moderation actions
- Consider rate limiting for message sending

## Troubleshooting

| Issue | Solution |
|-------|----------|
| Connection refused | Check server URL and API key |
| Authentication failed | Verify API key has correct permissions |
| User not found | Check session ID is correct |
| Channel not found | Verify channel ID exists |
| Action failed | Check user permissions |

## See Also

- [Mumble Official Site](https://www.mumble.info/)
- [Murmur Configuration](https://wiki.mumble.info/wiki/Murmur.ini)
- [Voice Output Channel](audio.md) - For voice announcements
