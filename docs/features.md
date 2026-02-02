# Feature Matrix

This document provides a comprehensive feature matrix showing Tinyrobot capabilities across different platforms and components.

## Platform Support

### Operating Systems

| Feature | macOS | Linux | Windows |
|---------|-------|-------|---------|
| Core Runtime | Supported | Supported | Supported |
| WebSocket Server | Supported | Supported | Supported |
| HTTP Server | Supported | Supported | Supported |
| TLS/HTTPS | Supported | Supported | Supported |
| Configuration Loading | Supported | Supported | Supported |
| State Management | Supported | Supported | Supported |
| Process Supervision | Supported | Supported | Supported |
| Signal Handling | Limited | Full | N/A |

---

## Channel Support Matrix

### Messaging Channels

| Channel | macOS | Linux | Windows | Native | WASM Plugin |
|---------|-------|-------|---------|--------|-------------|
| WhatsApp | Supported | Supported | Supported | Yes | No |
| Telegram | Supported | Supported | Supported | Yes | No |
| Discord | Supported | Supported | Supported | Yes | No |
| Slack | Supported | Supported | Supported | Yes | No |
| Microsoft Teams | Supported | Supported | Supported | Yes | No |
| Signal | Supported | Supported | Experimental | No | Yes |
| iMessage | Supported | No | No | Yes | No |
| Matrix | Supported | Supported | Supported | Yes | No |
| Line | Supported | Supported | Supported | Yes | No |
| Zalo | Supported | Supported | Supported | Yes | No |
| Skype | Supported | Supported | Supported | Yes | No |
| Google Chat | Supported | Supported | Supported | Yes | No |
| WebChat | Supported | Supported | Supported | Yes | No |

### SMS/Voice Channels

| Channel | macOS | Linux | Windows | Native | WASM Plugin |
|---------|-------|-------|---------|--------|-------------|
| Twilio SMS | Supported | Supported | Supported | Yes | No |
| Twilio Voice | Supported | Supported | Supported | Yes | No |
| MessageBird SMS | Supported | Supported | Supported | Yes | No |
| MessageBird Voice | Supported | Supported | Supported | Yes | No |

### Email Channels

| Channel | macOS | Linux | Windows | Native | WASM Plugin |
|---------|-------|-------|---------|--------|-------------|
| SMTP | Supported | Supported | Supported | Yes | No |
| Resend | Supported | Supported | Supported | Yes | No |
| Gmail | No | No | No | No | Yes |
| SendGrid | Supported | Supported | Supported | No | Yes |

### Media Channels

| Channel | macOS | Linux | Windows | Native | WASM Plugin |
|---------|-------|-------|---------|--------|-------------|
| Video Stream | Supported | Supported | Supported | Yes | No |
| Audio Output | Supported | Supported | Supported | Yes | No |
| Audio Recording | Supported | Supported | Supported | Yes | No |
| Mumble | Supported | Supported | Supported | No | Yes |
| Jellyfin | Supported | Supported | Supported | No | Yes |
| Plex | Supported | Supported | Supported | No | Yes |

### IoT/Home Automation

| Channel | macOS | Linux | Windows | Native | WASM Plugin |
|---------|-------|-------|---------|--------|-------------|
| Home Assistant | Supported | Supported | Supported | No | Yes |
| AstrBot | No | No | No | No | Yes |
| Weather | Supported | Supported | Supported | Yes | No |

### Webhook Channels

| Channel | macOS | Linux | Windows | Native | WASM Plugin |
|---------|-------|-------|---------|--------|-------------|
| Incoming Webhooks | Supported | Supported | Supported | Yes | No |
| Outgoing Webhooks | Supported | Supported | Supported | Yes | No |
| Webhook Transforms | Supported | Supported | Supported | Yes | No |

---

## Credential Backend Support

| Backend | macOS | Linux | Windows | Description |
|---------|-------|-------|---------|-------------|
| File (Encrypted) | Supported | Supported | Supported | AES-256-GCM encrypted |
| Memory | Supported | Supported | Supported | Testing only |
| macOS Keychain | Supported | No | No | Native keychain |
| Windows Credential Manager | No | No | Supported | Native credentials |
| Secret Service | No | Supported | No | GNOME Keyring/KWallet |
| Pass | No | Supported | No | pass password manager |
| KeePassXC | Supported | Supported | Supported | KeePass database |
| AWS SSM | Supported | Supported | Supported | AWS Parameter Store |
| Azure Key Vault | No | No | No | Planned |
| GCP Secret Manager | No | No | No | Planned |
| HashiCorp Vault | No | No | No | Planned |

---

## Plugin System

### Language Support

| Language | macOS | Linux | Windows | Runtime |
|----------|-------|-------|---------|---------|
| Rust | Supported | Supported | Supported | wasmtime |
| Go | Supported | Supported | Supported | wasmtime (TinyGo) |
| TypeScript/JavaScript | Supported | Supported | Supported | QuickJS |
| Python | No | No | No | Planned |

### Plugin Capabilities

| Capability | macOS | Linux | Windows | Notes |
|------------|-------|-------|---------|-------|
| HTTP Fetch | Supported | Supported | Supported | SSRF protected |
| WebSocket | Supported | Supported | Supported | Client only |
| Credentials | Supported | Supported | Supported | Isolated per plugin |
| Channels | Supported | Supported | Supported | Configurable |
| Email | Supported | Supported | Supported | Via SMTP |
| Media Fetch | Supported | Supported | Supported | Size limited |
| Webhook Send | Supported | Supported | Supported | Outgoing |
| Database Pool | Supported | Supported | Supported | PostgreSQL/MySQL |

### Resource Limits

| Resource | Limit | Configurable |
|----------|-------|--------------|
| Memory | 64 MB | Yes |
| Execution Timeout | 30s | Yes |
| HTTP Rate | 100/min | Yes |
| Log Rate | 1000/min | Yes |
| Body Size | 10 MB | Yes |
| Credentials | 100 | Yes |

---

## Agent System

### Ralph Loop Modes

| Mode | macOS | Linux | Windows | Description |
|------|-------|-------|---------|-------------|
| Disabled | Supported | Supported | Supported | Single pass |
| AutoRefine | Supported | Supported | Supported | Auto iteration |
| Manual | Supported | Supported | Supported | Human approval |
| Planning | Supported | Supported | Supported | Plan-first |

### Checkpoint Recovery

| Feature | macOS | Linux | Windows | Notes |
|---------|-------|-------|---------|-------|
| Tool Call Checkpoints | Supported | Supported | Supported | Auto |
| Message Checkpoints | Supported | Supported | Supported | Auto |
| Interval Checkpoints | Supported | Supported | Supported | Configurable |
| Manual Checkpoints | Supported | Supported | Supported | API |
| Recovery | Supported | Supported | Supported | Auto-retry |

### Error Recovery

| Feature | macOS | Linux | Windows | Notes |
|---------|-------|-------|---------|-------|
| Auto-Retry | Supported | Supported | Supported | Configurable |
| Fallback Model | Supported | Supported | Supported | LLM providers |
| Fallback Tool | Supported | Supported | Supported | Tool selection |
| Rate Limit Handling | Supported | Supported | Supported | Auto-backoff |
| Timeout Recovery | Supported | Supported | Supported | Configurable |

---

## Tools

### Built-in Tools

| Tool Category | macOS | Linux | Windows | Native | MCP |
|---------------|-------|-------|---------|--------|-----|
| Utility (echo, time, uuid) | Supported | Supported | Supported | Yes | Yes |
| System Info | Supported | Supported | Supported | Yes | Yes |
| File Operations | Supported | Supported | Supported | Yes | Yes |
| Directory Listing | Supported | Supported | Supported | Yes | Yes |
| File Search | Supported | Supported | Supported | Yes | Yes |
| Web Search | Supported | Supported | Supported | Yes | Yes |
| Web Fetch | Supported | Supported | Supported | Yes | Yes |
| Memory (Add/Search) | Supported | Supported | Supported | Yes | Yes |
| Ralph Loop Tools | Supported | Supported | Supported | Yes | Yes |

### Browser Automation

| Feature | macOS | Linux | Windows | Notes |
|---------|-------|-------|---------|-------|
| Navigate | Supported | Supported | Supported | Playwright |
| Click | Supported | Supported | Supported | Playwright |
| Type | Supported | Supported | Supported | Playwright |
| Scroll | Supported | Supported | Supported | Playwright |
| Screenshot | Supported | Supported | Supported | Playwright |
| Snapshot | Supported | Supported | Supported | Playwright |
| Tabs | Supported | Supported | Supported | Playwright |
| Console | Supported | Supported | Supported | Playwright |

### Screen Capture

| Feature | macOS | Linux | Windows | Notes |
|---------|-------|-------|---------|-------|
| Screenshot | Supported | Supported | Supported | Native APIs |
| Multi-monitor | Supported | Supported | Supported | Depends on OS |
| Region Capture | Supported | Supported | Supported | Configurable |
| Video Recording | Supported | Supported | Supported | Limited |

---

## Streaming

| Feature | macOS | Linux | Windows | Notes |
|---------|-------|-------|---------|-------|
| SSE | Supported | Supported | Supported | Full |
| WebSocket | Supported | Supported | Supported | Full |
| HTTP Streaming | Supported | Supported | Supported | Full |
| Server-Sent Events | Supported | Supported | Supported | Full |
| Chunked Transfer | Supported | Supported | Supported | Full |
| Backpressure | Supported | Supported | Supported | Configurable |
| Heartbeat | Supported | Supported | Supported | Configurable |

---

## MCP Protocol

| Transport | macOS | Linux | Windows | Description |
|-----------|-------|-------|---------|-------------|
| Stdio | Supported | Supported | Supported | CLI transport |
| SSE | Supported | Supported | Supported | HTTP streaming |
| HTTP | Supported | Supported | Supported | REST API |

| Feature | macOS | Linux | Windows | Notes |
|---------|-------|-------|---------|-------|
| Tool List | Supported | Supported | Supported | Full |
| Tool Call | Supported | Supported | Supported | Full |
| Tool Schema | Supported | Supported | Supported | Full |
| Authentication | Supported | Supported key |
| Rate | Supported | API Limiting | Supported | Supported | Supported | Configurable |
| CORS | Supported | Supported | Supported | Configurable |

---

## Database Support

| Database | macOS | Linux | Windows | Connection Pool |
|----------|-------|-------|---------|-----------------|
| PostgreSQL | Supported | Supported | Supported | Yes |
| MySQL | Supported | Supported | Supported | Yes |
| SQLite | Supported | Supported | Supported | No |
| Redis | Supported | Supported | Supported | Yes |
| MongoDB | No | No | No | Planned |

---

## LLM Provider Support

| Provider | macOS | Linux | Windows | Streaming | Tools |
|----------|-------|-------|---------|-----------|-------|
| Anthropic | Supported | Supported | Supported | Yes | Yes |
| OpenAI | Supported | Supported | Supported | Yes | Yes |
| Google Gemini | Supported | Supported | Supported | Yes | Yes |
| Hugging Face | Supported | Supported | Supported | Partial | Yes |
| Local Models | Supported | Supported | Supported | Depends | Yes |

---

## Security Features

| Feature | macOS | Linux | Windows | Notes |
|---------|-------|-------|---------|-------|
| TLS 1.3 | Supported | Supported | Supported | Native |
| Token Rotation | Supported | Supported | Supported | Configurable |
| Audit Logging | Supported | Supported | Supported | Full |
| Rate Limiting | Supported | Supported | Supported | Configurable |
| CSRF Protection | Supported | Supported | Supported | Configurable |
| Authentication | Supported | Supported | Supported | Multiple backends |
| Credential Encryption | Supported | Supported | Supported | AES-256-GCM |
| SSRF Protection | Supported | Supported | Supported | IP filtering |
| Plugin Sandboxing | Supported | Supported | Supported | WASM |

---

## Development Features

| Feature | macOS | Linux | Windows | Notes |
|---------|-------|-------|---------|-------|
| Hot Reload | Supported | Supported | Supported | Plugins |
| Debug Mode | Supported | Supported | Supported | Full |
| Profiling | Supported | Supported | Supported | Limited |
| Tracing | Supported | Supported | Supported | OpenTelemetry |
| Metrics | Supported | Supported | Supported | Prometheus |

---

## Deployment Options

| Option | macOS | Linux | Windows | Container |
|--------|-------|-------|---------|-----------|
| Binary | Supported | Supported | Supported | N/A |
| Docker | N/A | Supported | N/A | Yes |
| Kubernetes | N/A | Supported | N/A | Yes |
| systemd | N/A | Supported | N/A | N/A |
| Launchd | Supported | N/A | N/A | N/A |
| Windows Service | N/A | N/A | Supported | N/A |

---

## Summary Tables

### Core Features Status

| Status | Meaning |
|--------|---------|
| Supported | Fully functional, tested |
| Experimental | Works but may have issues |
| Partial | Limited functionality |
| Planned | On roadmap |
| No | Not available |

### Component Maturity

| Component | Maturity | Notes |
|-----------|----------|-------|
| Core Runtime | Stable | Production ready |
| Channels | Stable | 15+ channels |
| Agent System | Stable | Ralph Loop mature |
| Plugin System | Stable | WASM runtime stable |
| MCP Protocol | Stable | Full compliance |
| Streaming | Stable | SSE/WS/HTTP |
| Credentials | Stable | Multiple backends |

---

## See Also

- [Getting Started](getting-started.mdx)
- [Architecture](architecture.md)
- [Deployment Guides](deployment-guides.mdx)
- [Security](security.md)
