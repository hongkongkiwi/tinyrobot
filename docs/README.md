# Tinyrobot Documentation

Tinyrobot is a Rust-based AI gateway that provides messaging integrations, tool execution, and plugin support for AI agents.

## Architecture Overview

Tinyrobot follows a modular architecture with several key subsystems:

```
┌─────────────────────────────────────────────────────────────────┐
│                        AI Agents                                 │
│    (Claude, Gemini, OpenAI, Anthropic, custom LLM providers)    │
└────────────────────────────┬────────────────────────────────────┘
                             │
              ┌──────────────┼──────────────┐
              ▼              ▼              ▼
┌─────────────────┐ ┌─────────────────┐ ┌─────────────────┐
│   Skills        │ │   Tools         │ │   Channels      │
│  (Claude Code)  │ │  (Native + WASM)│ │  (Messaging)    │
└─────────────────┘ └─────────────────┘ └─────────────────┘
        │                   │                   │
        └───────────────────┼───────────────────┘
                            ▼
┌─────────────────────────────────────────────────────────────────┐
│                    Tinyrobot Gateway                             │
│  ┌─────────────┐  ┌─────────────┐  ┌─────────────────────────┐  │
│  │ Plugin Host │  │ Tool Registry│  │ Channel Registry        │  │
│  │ (WASM)      │  │              │  │                         │  │
│  └─────────────┘  └─────────────┘  └─────────────────────────┘  │
│  ┌─────────────┐  ┌─────────────┐  ┌─────────────────────────┐  │
│  │ Skills      │  │ Sessions    │  │ Message Dispatch        │  │
│  │ Executor    │  │ Store       │  │                         │  │
│  └─────────────┘  └─────────────┘  └─────────────────────────┘  │
└─────────────────────────────────────────────────────────────────┘
                            │
              ┌─────────────┼─────────────┐
              ▼             ▼             ▼
       ┌──────────┐  ┌──────────┐  ┌──────────┐
       │ Channels │  │  HTTP    │  │ WebSocket│
       └──────────┘  └──────────┘  └──────────┘
```

## Documentation Structure

### Getting Started

- [Getting Started](getting-started.mdx) - Quick start guide, installation, basic configuration

### Core Concepts

- [Core Concepts](core-concepts.mdx) - Sessions, channels, plugins, tools, skills explained
- [Architecture](architecture.md) - Component diagrams, request flows, design decisions
- [Security](security.md) - Threat model, implementation checklist, anti-patterns
- [Skills System](skills-system.md) - Claude Code skill integration, skill manifest format

### Agent System

- [Agent System](agent.md) - Ralph Loop, checkpoint recovery, error recovery
  - Ralph Loop modes (Disabled, AutoRefine, Manual, Planning)
  - Task planning and execution
  - Checkpoint-based crash recovery
  - Automatic error recovery strategies

### Channel Architecture

- [Channel Architecture](channels.md) - All messaging channels and integrations
  - Messaging platforms (WhatsApp, Telegram, Discord, Slack, etc.)
  - SMS and Voice (Twilio, MessageBird)
  - Email (SMTP, Resend)
  - Webhooks (incoming and outgoing)
  - Real-time media (video, audio)
  - Platform compatibility matrix

### Credential Storage

- [Credential Storage](credentials.md) - Secure credential management
  - File backend (encrypted)
  - Memory backend (testing)
  - AWS SSM Parameter Store
  - Pass (Linux password manager)
  - KeePassXC
  - Secret Service (Linux)
  - macOS Keychain
  - Windows Credential Manager
  - Security features and SSRF protection

### Plugin System

- [Plugin System](plugins.md) - WASM plugin development and security
  - Plugin types (Channel, Tool, Service, Hook, Webhook)
  - Host functions (HTTP, credentials, channels, email, media)
  - Capability-based security
  - Resource limits and sandboxing
  - Multi-language support (Rust, Go, TypeScript/JavaScript)
  - Plugin signing and trust levels

### Tools

- [Tools Reference](tools.md) - All built-in tools documentation
  - Utility tools (echo, time, uuid, system_info)
  - Browser automation (navigate, click, type, screenshot)
  - File operations (read_file, write_file, list_dir, search)
  - Memory tools (memory_add, memory_search)
  - Web tools (web_search, web_fetch)
  - Ralph Loop tools (review_code, apply_refinement)
  - Screen capture
  - Parallel execution

### Streaming

- [Streaming](streaming.md) - Real-time streaming features
  - Server-Sent Events (SSE)
  - WebSocket streaming
  - HTTP streaming
  - Plugin HTTP streaming
  - Backpressure handling
  - Heartbeat and keep-alive

### Model Context Protocol (MCP)

- [MCP Server](mcp/README.md) - MCP server documentation
  - [Stdio Transport](mcp/stdio.md) - Standard I/O transport
  - [HTTP/SSE Transport](mcp/http.md) - HTTP with Server-Sent Events
  - Tool schema and invocation
  - Client integration examples

### Feature Matrix

- [Feature Matrix](features.md) - Comprehensive platform compatibility
  - Operating system support
  - Channel support by platform
  - Credential backend support
  - Plugin capabilities
  - Tool availability
  - Security features
  - Deployment options

### Protocol Reference

- [WebSocket Protocol](protocol/websocket.md) - JSON-RPC over WebSocket
- [HTTP API](protocol/http.md) - REST endpoints, hooks
- [Pairing](protocol/pairing.md) - Node and device pairing
- [Configuration](protocol/config.md) - Config file format
- [Credentials](protocol/credentials.md) - Secret storage

### Development

- [API Reference](api-reference.mdx) - Complete API documentation
- [Deployment Guides](deployment-guides.mdx) - Production deployment
- [Connector Security](connector-security.md) - Channel security best practices
- [Feature Parity](feature-parity-analysis.md) - Moltbot/OpenClaw compatibility
- [Plugin Development](plugin-development.mdx) - Creating Rust, Go, and JS/WASM plugins

## Quick Links

| Topic | File | Description |
|-------|------|-------------|
| First steps | [getting-started.mdx](getting-started.mdx) | Install and configure |
| Architecture | [architecture.md](architecture.md) | System design |
| Agent System | [agent.md](agent.md) | Ralph Loop, checkpoints |
| Channels | [channels.md](channels.md) | Messaging integrations |
| Credentials | [credentials.md](credentials.md) | Secret storage |
| Plugins | [plugins.md](plugins.md) | WASM plugin system |
| Tools | [tools.md](tools.md) | Built-in tools |
| Streaming | [streaming.md](streaming.md) | SSE, WebSocket, HTTP |
| MCP Protocol | [mcp/README.md](mcp/README.md) | MCP server |
| Features | [features.md](features.md) | Platform compatibility |
| Security | [security.md](security.md) | Threat model |
| Tools Reference | [tools-reference.mdx](tools-reference.mdx) | Tool documentation |
| Skills | [skills-system.md](skills-system.md) | Claude Code skills |
| WS Protocol | [protocol/websocket.md](protocol/websocket.md) | WebSocket API |
| Config | [protocol/config.md](protocol/config.md) | Configuration |

## Key Concepts

### Sessions

Sessions track conversation state and history. Each session has:
- Unique session key
- Associated agent/account
- Message history (stored in JSONL format)
- Context window management

### Channels

Channels handle message delivery to external services. Each channel:
- Has a channel ID (e.g., "telegram", "discord")
- Supports send/receive operations
- May have multiple accounts
- Handles authentication and rate limits

### Tools

Tools are functions that agents can invoke:
- Built-in tools (time, echo, etc.)
- WASM plugin tools (custom functionality)
- Channel-specific tools (send_message, etc.)

### Ralph Loop

The Ralph Loop enables iterative refinement of agent outputs:
- **Plan**: Create task plan
- **Execute**: Perform the task
- **Review**: Self-review the output
- **Refine**: Improve based on feedback
- Repeat until quality criteria met

### Plugins

Plugins extend Tinyrobot functionality:
- Written in Rust, Go, or TypeScript/JavaScript
- Compiled to WebAssembly
- Run in a sandboxed environment
- Capability-based security model

### Streaming

Real-time data transfer for:
- Agent token output
- Tool execution progress
- Channel events
- Webhook payloads

## License

Tinyrobot is licensed under the MIT License.
