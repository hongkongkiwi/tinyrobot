# Model Context Protocol (MCP) Server

Tinyrobot can expose its tools via the Model Context Protocol (MCP), allowing external AI clients to access Tinyrobot tools remotely.

## What is MCP?

MCP (Model Context Protocol) is a standardized protocol for AI assistants to interact with external tools and data sources. Tinyrobot implements an MCP server that exposes its internal tools and channel capabilities.

## Architecture

```
┌─────────────────────────────────────────────────────────────────┐
│                     External AI Client                           │
│         (Claude Code, Gemini CLI, OpenAI GPTs, etc.)            │
└────────────────────────────┬────────────────────────────────────┘
                             │
              ┌──────────────┼──────────────┐
              ▼              ▼              ▼
       ┌──────────┐  ┌──────────┐  ┌──────────┐
       │  Stdio   │  │   SSE    │  │   HTTP   │
       │ Transport│  │Transport │  │ Transport│
       └────┬─────┘  └────┬─────┘  └────┬─────┘
            │             │             │
            └─────────────┼─────────────┘
                          ▼
┌─────────────────────────────────────────────────────────────────┐
│                   Tinyrobot MCP Server                            │
│  ┌─────────────────────────────────────────────────────────────┐│
│  │ Tool Registry                                               ││
│  │  - Built-in tools (time, echo, etc.)                       ││
│  │  - Channel tools (whatsapp_send, video_snapshot, etc.)     ││
│  │  - Plugin tools (WASM-based)                               ││
│  └─────────────────────────────────────────────────────────────┘│
└─────────────────────────────────────────────────────────────────┘
```

## Transport Options

### 1. Stdio Transport

Standard I/O transport for CLI-based AI clients.

**Usage:**
```bash
# Start MCP server in stdio mode
tinyrobot mcp serve --transport stdio

# With custom tool filter
tinyrobot mcp serve --transport stdio --allowlist time,echo
```

**Client Configuration (Claude Code):**
```json
{
  "mcpServers": {
    "tinyrobot": {
      "command": "tinyrobot",
      "args": ["mcp", "serve", "--transport", "stdio"]
    }
  }
}
```

### 2. SSE Transport (Server-Sent Events)

Server-Sent Events for web-based AI interfaces.

**Usage:**
```bash
# Start SSE server on port 8080
tinyrobot mcp serve --transport sse --port 8080

# With authentication
tinyrobot mcp serve --transport sse --port 8080 --api-key your-api-key
```

**Client Configuration:**
```javascript
// Connect to SSE endpoint
const response = await fetch('http://localhost:8080/mcp/sse', {
  headers: { 'Authorization': 'Bearer your-api-key' }
});
const eventSource = new EventSource(response.url);
```

### 3. HTTP Transport

REST API for generic HTTP clients.

**Endpoints:**
| Method | Endpoint | Description |
|--------|----------|-------------|
| GET | /mcp/tools | List all available tools |
| POST | /mcp/tools/{name}/call | Invoke a tool |
| GET | /mcp/health | Health check |

**Usage:**
```bash
# Start HTTP server on port 8080
tinyrobot mcp serve --transport http --port 8080
```

**Example Tool Call:**
```bash
curl -X POST http://localhost:8080/mcp/tools/time/call \
  -H "Content-Type: application/json" \
  -d '{}'
```

## Tool Schema

MCP tools follow this schema:

```json
{
  "name": "tool_name",
  "description": "What the tool does",
  "inputSchema": {
    "type": "object",
    "properties": {
      "param1": {
        "type": "string",
        "description": "Parameter description"
      }
    },
    "required": ["param1"]
  }
}
```

## Available Tools

All Tinyrobot tools are exposed via MCP:

### Built-in Tools

| Tool | Description |
|------|-------------|
| `time` | Get current time |
| `echo` | Echo back input |

### Channel Tools

| Channel | Tools |
|---------|-------|
| WhatsApp | `whatsapp_send`, `whatsapp_send_media` |
| Video Stream | `videostream_snapshot`, `videostream_burst`, `videostream_record`, `videostream_record_send` |
| Audio Output | `audio_play`, `audio_beep`, `audio_speak`, `audio_announce`, `audio_countdown` |
| Telegram | `telegram_send`, `telegram_get_updates` |
| Discord | `discord_send`, `discord_get_messages` |
| Slack | `slack_send`, `slack_list_channels` |

See [Tools Reference](../tools-reference.mdx) for complete tool documentation.

## Configuration

### Command Line Options

```bash
tinyrobot mcp serve [OPTIONS]

Options:
  --transport <type>     Transport type: stdio, sse, http [default: stdio]
  --port <port>          Port for SSE/HTTP transport [default: 8080]
  --host <host>          Host to bind to [default: 127.0.0.1]
  --allowlist <list>     Comma-separated tool allowlist
  --denylist <list>      Comma-separated tool denylist
  --api-key <key>        API key for authentication
  --cors                 Enable CORS for HTTP transport
  --timeout <seconds>    Tool execution timeout [default: 30]
```

### Environment Variables

| Variable | Description |
|----------|-------------|
| `TINYROBOT_MCP_TRANSPORT` | Default transport type |
| `TINYROBOT_MCP_PORT` | Default port |
| `TINYROBOT_MCP_API_KEY` | API key for authentication |

## Security

### Authentication

All non-stdio transports support API key authentication:

```bash
tinyrobot mcp serve --transport http --port 8080 --api-key your-secret-key
```

Clients must include the API key in requests:

```bash
curl -X POST http://localhost:8080/mcp/tools/time/call \
  -H "Authorization: Bearer your-secret-key" \
  -H "Content-Type: application/json" \
  -d '{}'
```

### Tool Filtering

Limit which tools are exposed:

```bash
# Allow only specific tools
tinyrobot mcp serve --allowlist time,echo,whatsapp_send

# Block specific tools
tinyrobot mcp serve --denylist dangerous_tool,admin_tool
```

### Rate Limiting

Rate limits apply to tool invocations:

| Transport | Rate Limit |
|-----------|------------|
| Stdio | 100/minute per tool |
| SSE | 1000/minute per connection |
| HTTP | 100/minute per IP |

## Examples

### Claude Code Integration

```json
{
  "mcpServers": {
    "tinyrobot": {
      "command": "tinyrobot",
      "args": ["mcp", "serve", "--transport", "stdio"],
      "env": {
        "TINYROBOT_CONFIG": "/path/to/config.json5"
      }
    }
  }
}
```

### Remote Access via SSE

```bash
# Server
tinyrobot mcp serve --transport sse --port 8080 --api-key my-secret-key

# Client (Python)
import requests
from sseclient import SSEClient

headers = {"Authorization": "Bearer my-secret-key"}
events = SSEClient('http://localhost:8080/mcp/sse', headers=headers)

for event in events:
    print(event.data)
```

### Programmatic HTTP Access

```python
import requests

BASE_URL = "http://localhost:8080/mcp"
HEADERS = {"Authorization": "Bearer my-secret-key"}

# List tools
response = requests.get(f"{BASE_URL}/tools", headers=HEADERS)
tools = response.json()

# Call a tool
response = requests.post(
    f"{BASE_URL}/tools/time/call",
    headers=HEADERS,
    json={}
)
result = response.json()
```

## Troubleshooting

| Issue | Solution |
|-------|----------|
| Connection refused | Check server is running on correct port |
| 401 Unauthorized | Verify API key in Authorization header |
| Tool not found | Check tool name is in allowlist |
| Timeout errors | Increase `--timeout` value |
| CORS errors | Enable `--cors` flag for HTTP transport |

## See Also

- [MCP Protocol Specification](https://modelcontextprotocol.io/)
- [Tools Reference](../tools-reference.mdx)
- [Channels Documentation](../channels/)
