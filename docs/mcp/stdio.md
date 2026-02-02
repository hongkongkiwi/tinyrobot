# Stdio Transport

The stdio transport uses standard input/output for MCP communication, ideal for CLI-based AI clients.

## Overview

```
┌─────────────┐     stdin      ┌─────────────────┐     RPC      ┌─────────────┐
│ AI Client   │ ─────────────► │ Tinyrobot MCP    │ ───────────► │ Tool        │
│ (Claude Code)│               │ Stdio Transport  │              │ Registry    │
└─────────────┘ ◄───────────── └─────────────────┘ ◄─────────── └─────────────┘
                 stdout
```

## Usage

### Starting the Server

```bash
# Basic usage
tinyrobot mcp serve --transport stdio

# With configuration
tinyrobot mcp serve \
  --transport stdio \
  --allowlist time,echo,whatsapp_send \
  --timeout 60
```

### Claude Code Configuration

Add to your `~/.claude/settings.json` or project `.claude/mcp.json`:

```json
{
  "mcpServers": {
    "tinyrobot": {
      "command": "tinyrobot",
      "args": ["mcp", "serve", "--transport", "stdio"],
      "env": {
        "TINYROBOT_CONFIG": "/path/to/your/config.json5"
      }
    }
  }
}
```

### Environment Variables

```bash
# Set config path
export TINYROBOT_CONFIG=/path/to/config.json5

# Set tool allowlist
export TINYROBOT_MCP_ALLOWLIST=time,echo,whatsapp_send

# Set timeout
export TINYROBOT_MCP_TIMEOUT=60
```

## Protocol

### Request Format

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "tools/call",
  "params": {
    "name": "time",
    "arguments": {}
  }
}
```

### Response Format

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "result": {
    "content": [
      {
        "type": "text",
        "text": "{\"timestamp\":\"2025-01-31T14:30:00Z\",\"timezone\":\"UTC\",\"unix\":1738336200}"
      }
    ]
  }
}
```

### Error Format

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "error": {
    "code": -32600,
    "message": "Tool not found: nonexistent_tool"
  }
}
```

## Supported Methods

| Method | Description |
|--------|-------------|
| `initialize` | Initialize the MCP connection |
| `tools/list` | List available tools |
| `tools/call` | Invoke a tool |
| `ping` | Health check |

### Initialize

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "initialize",
  "params": {
    "protocolVersion": "2024-11-05",
    "capabilities": {}
  }
}
```

### List Tools

```json
{
  "jsonrpc": "2.0",
  "id": 2,
  "method": "tools/list"
}
```

Response:
```json
{
  "jsonrpc": "2.0",
  "id": 2,
  "result": {
    "tools": [
      {
        "name": "time",
        "description": "Get the current time",
        "inputSchema": {
          "type": "object",
          "properties": {},
          "additionalProperties": false
        }
      }
    ]
  }
}
```

## Example Session

```bash
$ tinyrobot mcp serve --transport stdio

# Client sends:
{"jsonrpc":"2.0","id":1,"method":"tools/list"}

# Server responds:
{"jsonrpc":"2.0","id":1,"result":{"tools":[{"name":"time",...}]}}

# Client sends:
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"time","arguments":{}}}

# Server responds:
{"jsonrpc":"2.0","id":2,"result":{"content":[{"type":"text","text":"..."}]}}
```

## Troubleshooting

| Issue | Solution |
|-------|----------|
| No output | Check that stdin/stdout are not being buffered |
| Connection closed | Client may have timed out |
| JSON parse errors | Ensure valid JSON-RPC 2.0 format |
| Unknown method | Check MCP protocol version compatibility |

## Performance Considerations

- Stdio transport has lowest latency (no network overhead)
- Each request is processed sequentially
- For parallel tool calls, use HTTP transport instead
