# HTTP/SSE Transport

The HTTP transport provides REST API access to MCP tools, with SSE (Server-Sent Events) for streaming responses.

## Overview

```
┌─────────────┐    HTTP Request    ┌─────────────────┐     RPC      ┌─────────────┐
│ AI Client   │ ─────────────────► │ TinyRobot MCP    │ ───────────► │ Tool        │
│ (Browser)   │ ◄──────────────── │ HTTP Transport  │ ◄─────────── │ Registry    │
└─────────────┘    SSE Response    └─────────────────┘              └─────────────┘
```

## HTTP Endpoints

### List Tools

**GET** `/mcp/tools`

Returns all available tools.

```bash
curl http://localhost:8080/mcp/tools
```

Response:
```json
{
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
```

### Call Tool

**POST** `/mcp/tools/{name}/call`

Invoke a tool by name.

```bash
curl -X POST http://localhost:8080/mcp/tools/time/call \
  -H "Content-Type: application/json" \
  -d '{}'
```

Response:
```json
{
  "content": [
    {
      "type": "text",
      "text": "{\"timestamp\":\"2025-01-31T14:30:00Z\"}"
    }
  ]
}
```

### Health Check

**GET** `/mcp/health`

Check server health.

```bash
curl http://localhost:8080/mcp/health
```

Response:
```json
{
  "status": "healthy",
  "version": "0.1.0",
  "tools_count": 25
}
```

## SSE Endpoints

### SSE Stream

**GET** `/mcp/sse`

Connect for streaming tool results and notifications.

```javascript
const eventSource = new EventSource('http://localhost:8080/mcp/sse', {
  headers: {
    'Authorization': 'Bearer your-api-key'
  }
});

eventSource.onmessage = (event) => {
  const data = JSON.parse(event.data);
  console.log('Received:', data);
};

eventSource.addEventListener('tool_complete', (event) => {
  const result = JSON.parse(event.data);
  console.log('Tool completed:', result);
});
```

### SSE Events

| Event Type | Description |
|------------|-------------|
| `message` | General messages |
| `tool_start` | Tool execution started |
| `tool_progress` | Progress update |
| `tool_complete` | Tool execution completed |
| `error` | Error occurred |

## Starting the Server

```bash
# Basic HTTP server
tinyrobot mcp serve --transport http --port 8080

# With SSE support
tinyrobot mcp serve --transport sse --port 8080

# With authentication
tinyrobot mcp serve --transport http --port 8080 --api-key my-secret-key

# With CORS enabled
tinyrobot mcp serve --transport http --port 8080 --cors

# Combined options
tinyrobot mcp serve \
  --transport sse \
  --port 8080 \
  --api-key my-secret-key \
  --cors \
  --allowlist time,echo
```

## Client Examples

### Python (requests)

```python
import requests

BASE_URL = "http://localhost:8080/mcp"
HEADERS = {"Authorization": "Bearer my-secret-key"}

# List tools
response = requests.get(f"{BASE_URL}/tools", headers=HEADERS)
tools = response.json()["tools"]

# Call tool
response = requests.post(
    f"{BASE_URL}/tools/time/call",
    headers=HEADERS,
    json={}
)
result = response.json()
print(result["content"][0]["text"])
```

### Python (SSE streaming)

```python
import sseclient
import requests

headers = {"Authorization": "Bearer my-secret-key"}
response = requests.get(
    'http://localhost:8080/mcp/sse',
    headers=headers,
    stream=True
)
events = sseclient.SSEClient(response)

for event in events:
    if event.event == 'tool_complete':
        data = json.loads(event.data)
        print(f"Tool complete: {data}")
```

### JavaScript (browser)

```javascript
const API_KEY = 'your-api-key';
const BASE_URL = 'http://localhost:8080/mcp';

// List tools
async function listTools() {
  const response = await fetch(`${BASE_URL}/tools`, {
    headers: { 'Authorization': `Bearer ${API_KEY}` }
  });
  return response.json();
}

// Call tool
async function callTool(toolName, args) {
  const response = await fetch(`${BASE_URL}/tools/${toolName}/call`, {
    method: 'POST',
    headers: {
      'Authorization': `Bearer ${API_KEY}`,
      'Content-Type': 'application/json'
    },
    body: JSON.stringify(args)
  });
  return response.json();
}

// SSE connection
function connectSSE() {
  const eventSource = new EventSource(`${BASE_URL}/sse`, {
    headers: { 'Authorization': `Bearer ${API_KEY}` }
  });

  eventSource.onmessage = (event) => {
    const data = JSON.parse(event.data);
    console.log('Message:', data);
  };

  return eventSource;
}
```

### curl Examples

```bash
# List tools
curl http://localhost:8080/mcp/tools

# Call tool
curl -X POST http://localhost:8080/mcp/tools/time/call \
  -H "Authorization: Bearer my-secret-key" \
  -H "Content-Type: application/json" \
  -d '{}'

# Health check
curl http://localhost:8080/mcp/health
```

## Authentication

### API Key

```bash
# Server with authentication
tinyrobot mcp serve --transport http --port 8080 --api-key my-secret-key

# Client with authentication
curl -H "Authorization: Bearer my-secret-key" http://localhost:8080/mcp/tools
```

### CORS

Enable CORS for browser clients:

```bash
tinyrobot mcp serve --transport http --port 8080 --cors --origins "*"
```

## Rate Limiting

| Endpoint | Rate Limit |
|----------|------------|
| `/mcp/tools` | 100 requests/minute |
| `/mcp/tools/*/call` | 1000 requests/minute |
| `/mcp/sse` | 10 connections/minute |

## Troubleshooting

| Issue | Solution |
|-------|----------|
| 404 Not Found | Check endpoint path |
| 401 Unauthorized | Verify API key |
| CORS error | Enable `--cors` flag |
| SSE not connecting | Check firewall rules |
| Timeout | Increase `--timeout` value |

## Performance

- HTTP transport has minimal overhead
- SSE is efficient for streaming
- Use connection pooling for high-volume clients
- Consider caching tool list responses
