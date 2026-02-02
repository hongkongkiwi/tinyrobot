# Streaming

Tinyrobot provides comprehensive streaming support for real-time communication and data transfer. This document describes streaming architecture, SSE, WebSocket, and HTTP streaming features.

## Overview

Streaming enables:

- **Real-time Updates**: Immediate data delivery
- **Reduced Latency**: No polling required
- **Efficient Bandwidth**: Chunked transfer
- **Backpressure Handling**: Flow control
- **Checkpoint Streaming**: Progress tracking

```
┌─────────────────────────────────────────────────────────────────┐
│                      Tinyrobot Streaming Architecture            │
│  ┌─────────────────────────────────────────────────────────────┐│
│  │  Streaming Layer                                             ││
│  │  ┌─────────┐  ┌─────────┐  ┌─────────┐  ┌─────────┐       ││
│  │  │   SSE   │  │ WS      │  │ HTTP    │  │ Custom  │       ││
│  │  │  Stream │  │ Stream  │  │ Stream  │  │ Streams │       ││
│  │  └─────────┘  └─────────┘  └─────────┘  └─────────┘       ││
│  └─────────────────────────────────────────────────────────────┘│
│                            │                                     │
│  ┌─────────────────────────┼─────────────────────────┐         │
│  │                         │                         │         │
│  ▼                         ▼                         ▼         │
│ ┌─────────────┐     ┌─────────────┐     ┌─────────────┐       │
│ │  Channel    │     │   Agent     │     │   Plugin    │       │
│ │  Streaming  │     │  Streaming  │     │  Streaming  │       │
│ └─────────────┘     └─────────────┘     └─────────────┘       │
└─────────────────────────────────────────────────────────────────┘
```

---

## Server-Sent Events (SSE)

SSE provides unidirectional streaming from server to client.

### SSE Endpoints

| Endpoint | Method | Description |
|----------|--------|-------------|
| `/mcp/sse` | GET | MCP event stream |
| `/events` | GET | General event stream |
| `/stream/agent/:id` | GET | Agent progress stream |

### SSE Event Types

| Event | Description |
|-------|-------------|
| `message` | General message |
| `token` | LLM token output |
| `tool_call` | Tool invocation started |
| `tool_progress` | Tool execution progress |
| `tool_complete` | Tool execution completed |
| `checkpoint` | Checkpoint saved |
| `error` | Error occurred |
| `complete` | Stream completed |

### SSE Client Example (JavaScript)

```javascript
const eventSource = new EventSource('http://localhost:8080/mcp/sse', {
  headers: {
    'Authorization': 'Bearer your-api-key'
  }
});

eventSource.onmessage = (event) => {
  const data = JSON.parse(event.data);
  console.log('Message:', data);
};

eventSource.addEventListener('token', (event) => {
  const token = JSON.parse(event.data);
  processToken(token);
});

eventSource.addEventListener('tool_complete', (event) => {
  const result = JSON.parse(event.data);
  console.log('Tool completed:', result);
});

eventSource.onerror = (error) => {
  console.error('SSE error:', error);
};
```

### SSE Client Example (Python)

```python
import sseclient
import requests

headers = {"Authorization": "Bearer your-api-key"}
response = requests.get(
    'http://localhost:8080/mcp/sse',
    headers=headers,
    stream=True
)

events = sseclient.SSEClient(response)

for event in events:
    if event.event == 'token':
        data = json.loads(event.data)
        process_token(data)
    elif event.event == 'tool_complete':
        data = json.loads(event.data)
        print(f"Tool complete: {data}")
```

---

## WebSocket Streaming

WebSocket provides bidirectional streaming for real-time communication.

### WebSocket Endpoints

| Endpoint | Description |
|----------|-------------|
| `/ws` | Main WebSocket connection |
| `/ws/agent/:id` | Agent-specific WebSocket |
| `/ws/channels/:channel` | Channel-specific WebSocket |

### WebSocket Protocol

#### Client to Server Messages

| Type | Description |
|------|-------------|
| `subscribe` | Subscribe to events |
| `unsubscribe` | Unsubscribe from events |
| `send` | Send a message |
| `ping` | Keep-alive ping |
| `cancel` | Cancel operation |

#### Server to Client Messages

| Type | Description |
|------|-------------|
| `message` | Incoming message |
| `token` | LLM token output |
| `tool_result` | Tool execution result |
| `status` | Status update |
| `pong` | Keep-alive pong |

### WebSocket Client Example (JavaScript)

```javascript
const ws = new WebSocket('ws://localhost:8080/ws');

ws.onopen = () => {
  console.log('Connected');

  // Subscribe to agent events
  ws.send(JSON.stringify({
    type: 'subscribe',
    channel: 'agent',
    agentId: 'main'
  }));
};

ws.onmessage = (event) => {
  const message = JSON.parse(event.data);

  switch (message.type) {
    case 'token':
      processToken(message.data);
      break;
    case 'tool_result':
      handleToolResult(message.data);
      break;
    case 'message':
      handleMessage(message.data);
      break;
  }
};

ws.onclose = () => {
  console.log('Disconnected');
};

// Send a message
ws.send(JSON.stringify({
  type: 'send',
  channel: 'whatsapp',
  message: 'Hello!'
}));
```

### WebSocket Client Example (Python)

```python
import websocket
import json

def on_message(ws, message):
    data = json.loads(message)
    if data['type'] == 'token':
        process_token(data['data'])
    elif data['type'] == 'tool_result':
        handle_tool_result(data['data'])

def on_open(ws):
    # Subscribe to events
    ws.send(json.dumps({
        'type': 'subscribe',
        'channel': 'agent',
        'agentId': 'main'
    }))

ws = websocket.WebSocketApp(
    'ws://localhost:8080/ws',
    on_message=on_message,
    on_open=on_open
)

ws.run_forever()
```

---

## HTTP Streaming

HTTP streaming allows chunked transfer encoding for large responses.

### Streaming Endpoints

| Endpoint | Method | Description |
|----------|--------|-------------|
| `/v1/chat/completions` | POST | Streaming chat completion |
| `/v1/responses` | POST | Streaming responses |
| `/stream/:resource` | GET | Generic stream |

### Chat Completions Streaming

```bash
curl -X POST http://localhost:8080/v1/chat/completions \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer your-api-key" \
  -d '{
    "model": "claude-sonnet-4-20250514",
    "messages": [{"role": "user", "content": "Hello"}],
    "stream": true
  }' \
  --no-buffer
```

### Streaming Response Format

```json
{
  "id": "chatcmpl-abc123",
  "object": "chat.completion.chunk",
  "created": 1699010000,
  "model": "claude-sonnet-4-20250514",
  "choices": [
    {
      "index": 0,
      "delta": {
        "role": "assistant",
        "content": "Hello"
      },
      "finish_reason": null
    }
  ]
}
```

### SSE for HTTP Streaming

```javascript
const response = await fetch('http://localhost:8080/v1/chat/completions', {
  method: 'POST',
  headers: {
    'Content-Type': 'application/json',
    'Authorization': 'Bearer your-api-key'
  },
  body: JSON.stringify({
    model: 'claude-sonnet-4-20250514',
    messages: [{ role: 'user', content: 'Hello' }],
    stream: true
  })
});

const reader = response.body.getReader();
const decoder = new TextDecoder();

while (true) {
  const { done, value } = await reader.read();
  if (done) break;

  const chunk = decoder.decode(value);
  const lines = chunk.split('\n').filter(line => line.trim());

  for (const line of lines) {
    if (line.startsWith('data: ')) {
      const data = JSON.parse(line.slice(6));
      processChunk(data);
    }
  }
}
```

---

## Plugin HTTP Streaming

Plugins can use streaming HTTP requests.

### stream_fetch

```rust
let stream = plugin.stream_fetch(StreamRequest {
    url: "https://api.example.com/stream",
    method: "GET",
    headers: HashMap::new(),
    body: None,
    timeout: 30000,
}).await?;

while let Some(chunk) = stream.next().await {
    process_chunk(chunk?);
}
```

### stream_to_file

```rust
plugin.stream_to_file(StreamRequest {
    url: "https://example.com/large-file.zip",
    path: "/tmp/downloads/file.zip",
}).await?;
```

---

## Streaming Configuration

```json5
{
  "streaming": {
    "enabled": true,
    "sse": {
      "enabled": true,
      "heartbeatIntervalMs": 30000,
      "maxConnections": 100,
      "retryIntervalMs": 5000
    },
    "websocket": {
      "enabled": true,
      "pingIntervalMs": 25000,
      "maxConnections": 100,
      "messageSizeLimit": 1048576
    },
    "http": {
      "enabled": true,
      "chunkSize": 8192,
      "timeout": 300000
    }
  }
}
```

---

## Backpressure Handling

Streaming implements backpressure to prevent overwhelming clients:

```
┌─────────────────────────────────────────────────────────────┐
│                    Backpressure Flow                          │
│                                                              │
│   Producer          Buffer         Consumer                   │
│   ┌─────┐         ┌───────┐       ┌─────┐                   │
│   │     │ ──────► │       │ ────► │     │                   │
│   │ Data│   Push  │ Queue │  Pull │ Ack │                   │
│   │     │         │       │       │     │                   │
│   └─────┘         └───────┘       └─────┘                   │
│                        │                                     │
│                   Flow Control                                │
│                   (watermark)                                 │
└─────────────────────────────────────────────────────────────┘
```

### Backpressure Configuration

| Setting | Description | Default |
|---------|-------------|---------|
| `highWatermark` | Queue high watermark | 1000 |
| `lowWatermark` | Queue low watermark | 100 |
| `timeoutMs` | Backpressure timeout | 30000 |
| `dropOldest` | Drop oldest on overflow | false |

---

## Heartbeat and Keep-Alive

Streams implement heartbeat for connection health:

### SSE Heartbeat

```javascript
// Server sends heartbeat every 30 seconds
eventSource.addEventListener('heartbeat', (event) => {
  console.log('Heartbeat received');
});
```

### WebSocket Ping/Pong

```javascript
// Client sends ping
ws.send(JSON.stringify({ type: 'ping' }));

// Server responds with pong
ws.send(JSON.stringify({ type: 'pong', timestamp: Date.now() }));
```

---

## Error Handling

| Error | Description | Handling |
|-------|-------------|----------|
| `stream_closed` | Connection closed | Reconnect |
| `timeout` | Stream timeout | Retry |
| `rate_limited` | Too many requests | Backoff |
| `protocol_error` | Invalid data | Close connection |

### Reconnection Strategy

```javascript
class StreamReconnector {
  constructor(url, options = {}) {
    this.url = url;
    this.maxRetries = options 5;
   .maxRetries || this.baseDelay = options.baseDelay || 1000;
    this.maxDelay = options.maxDelay || 30000;
  }

  connect() {
    let retries = 0;
    let delay = this.baseDelay;

    while (retries < this.maxRetries) {
      try {
       Stream(this const stream = create.url);
        stream.on('close', () => {
          // Exponential backoff
          setTimeout(() => {
            retries++;
            delay *= 2;
            this.connect();
          }, Math.min(delay, this.maxDelay));
        });
        return stream;
      } catch (error) {
        retries++;
        await sleep(delay);
        delay *= 2;
      }
    }
    throw new Error('Max retries exceeded');
  }
}
```

---

## Performance Considerations

### Connection Pooling

```javascript
// Reuse SSE connections
const pool = new SSEPool('http://localhost:8080/sse', {
  maxConnections: 5,
  retryDelay: 1000
});

const stream = pool.acquire();
```

### Batch Streaming

```javascript
// Batch multiple items into single stream
const batcher = new StreamBatcher({
  maxBatchSize: 100,
  maxBatchDelay: 100
});

for (const item of items) {
  batcher.add(item);
}

for await (const batch of batcher) {
  sendBatch(batch);
}
```

---

## See Also

- [MCP Protocol](mcp/README.md)
- [Agent System](agent.md)
- [Plugin System](plugins.md)
- [API Reference](api-reference.mdx)
