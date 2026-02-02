# Feature Parity Analysis: Tinyrobot vs OpenClaw/moltbot

## Executive Summary

| Category | OpenClaw (moltbot) | Tinyrobot | Gap |
|----------|-------------------|----------|-----|
| **Channels** | 20+ platforms | 17 platforms | Minor |
| **LLM Providers** | 10+ providers | 1 primary (Anthropic) | Major |
| **Tools** | 30+ tools | 5 tools | Major |
| **Plugins** | TypeScript/jiti | WASM/Component Model | Different approach |
| **Mobile Apps** | iOS, Android, macOS | None | Major |
| **Voice** | Full voice support | TTS only | Major |
| **Security** | Good | Excellent | Tinyrobot leads |

---

## 1. Channel Support

### OpenClaw (20+ platforms)
**Core Channels:**
- WhatsApp (Baileys)
- Telegram (grammY)
- Slack (Bolt)
- Discord (discord.js)
- Signal (signal-cli)
- iMessage (imsg + BlueBubbles extension)
- Google Chat
- WebChat
- LINE
- Matrix
- Microsoft Teams
- Zalo (2 variants)
- Mattermost
- Nextcloud Talk
- Nostr
- Tlon
- Twitch

**Tinyrobot (17 platforms)**
- Console
- Discord
- GoogleChat
- iMessage
- Line
- Matrix
- Signal
- Skype
- Slack
- Microsoft Teams
- Telegram
- Voice
- WhatsApp
- Webhook
- WebChat
- Zalo

### Missing in Tinyrobot
| Platform | Priority | Notes |
|----------|----------|-------|
| **BlueBubbles** | Medium | iMessage bridge for non-Mac |
| **Nostr** | Low | Decentralized social |
| **Twitch** | Medium | Streaming platform chat |
| **Mattermost** | Low | Enterprise Slack alternative |
| **Nextcloud Talk** | Low | Self-hosted alternative |

---

## 2. LLM Provider Support

### OpenClaw (10+ providers)
- **Anthropic** (Claude) - Primary
- **OpenAI** (GPT-4, etc.)
- **Google Gemini**
- **GitHub Copilot**
- **Ollama** (local)
- **AWS Bedrock**
- **Minimax**
- **OpenCode Zen**
- **Venice**
- **Chutes**
- **Z-AI**
- **Qwen Portal**

### Tinyrobot (1 primary)
- **Anthropic Claude** (primary)
- OpenAI compatibility layer (API only)

### Missing in Tinyrobot
| Provider | Priority | Use Case |
|----------|----------|----------|
| **OpenAI native** | Critical | GPT-4, GPT-4o, o1 |
| **Google Gemini** | High | Google's models, competitive pricing |
| **Ollama/local** | High | Privacy, offline, cost control |
| **AWS Bedrock** | Medium | Enterprise AWS deployments |
| **Azure OpenAI** | Medium | Microsoft enterprise |
| **GitHub Copilot** | Low | IDE integration |

---

## 3. Tool System

### OpenClaw Tools (30+)

**Browser Automation:**
- `browser_start`, `browser_stop`
- `browser_navigate`, `browser_act`
- `browser_snapshot`, `browser_screenshot`
- `browser_console`, `browser_tabs`, `browser_cookies`

**Canvas/Visual:**
- `canvas_push`, `canvas_reset`
- `canvas_eval`, `canvas_snapshot`

**Communication:**
- `message_send` (cross-channel)
- `sessions_list`, `sessions_history`, `sessions_send`, `sessions_spawn`
- `telegram_send`, `telegram_forward`
- `discord_send`, `discord_create_thread`, `discord_add_reaction`, `discord_kick`, `discord_ban`, `discord_create_channel`
- `slack_send`, `slack_create_channel`, `slack_invite`
- `whatsapp_send`

**System/Files:**
- `read_file`, `write_file`, `apply_patch`, `list_directory`
- `bash`, `bash_process` (with sandbox)

**Web:**
- `web_search`, `web_fetch`

**Scheduling:**
- `cron_schedule`, `cron_list`, `cron_delete`

**Media:**
- `generate_image` (DALL-E)
- `analyze_image`
- `tts_speak`

**Memory:**
- `memory_search`, `memory_recall`

**Infrastructure:**
- `gateway_status`, `gateway_config`, `gateway_reload`
- `node_invoke`, `node_list`, `node_describe`

### Tinyrobot Tools (5)
- `EchoTool` - Testing
- `TimeTool` - Time formatting
- `UuidTool` - UUID generation
- `SystemInfoTool` - System queries
- `BrowserTool` (planned)

### Missing Critical Tools

| Category | Tools | Priority |
|----------|-------|----------|
| **Browser** | Full Playwright/CDP automation | Critical |
| **Canvas** | A2UI visual workspace | High |
| **Files** | Read, write, patch, list | Critical |
| **Bash** | Shell execution with sandbox | High |
| **Web** | Search, fetch | Critical |
| **Image** | Generate, analyze | High |
| **Cross-channel** | Send to any channel | Critical |
| **Sessions** | List, history, send, spawn | Medium |

---

## 4. Plugin System

### OpenClaw
- **Runtime:** TypeScript via jiti
- **Hot Reload:** Yes
- **Ecosystem:** 10+ bundled extensions
- **SDK:** Rich TypeScript SDK
- **Distribution:** npm packages, GitHub

### Tinyrobot
- **Runtime:** WASM via wasmtime
- **Hot Reload:** Yes
- **Ecosystem:** None yet (needs building)
- **SDK:** WIT component model
- **Distribution:** WASM files

### Comparison
| Aspect | OpenClaw | Tinyrobot |
|--------|----------|----------|
| Developer Experience | Excellent (TypeScript) | Harder (Rust/WASM) |
| Security | Sandboxed (Docker) | Sandboxed (WASM) |
| Performance | Good | Excellent |
| Ecosystem | Rich (npm) | None yet |
| Build Required | No (jiti) | Yes (compile to WASM) |

### Recommendation
Tinyrobot's WASM approach is more secure but needs better DX. Consider:
1. TypeScript-to-WASM compiler for plugins
2. Plugin marketplace/registry
3. More example plugins

---

## 5. Mobile & Desktop Apps

### OpenClaw
| Platform | Features |
|----------|----------|
| **macOS App** | Menu bar, Voice Wake, Talk Mode, WebChat |
| **iOS App** | Canvas, Voice Wake, camera, screen recording |
| **Android App** | Canvas, Talk Mode, camera, screen recording |

### Tinyrobot
### Tinyrobot
- No native apps
- Web UI only (Leptos-based)

### Missing
| Feature | Priority | Notes |
|---------|----------|-------|
| **iOS Node** | High | Mobile companion app |
| **Android Node** | High | Mobile companion app |
| **macOS App** | Medium | Menu bar control |
| **Voice Wake** | Medium | Always-on listening |
| **Camera access** | Low | Photo/video capture |
| **Screen recording** | Low | Screenshot/recording |

---

## 6. Voice & Audio

### OpenClaw
- **Voice Wake** - Always-on trigger ("Hey Assistant")
- **Talk Mode** - Continuous conversation
- **TTS** - Multiple providers (ElevenLabs, OpenAI, Edge)
- **Voice Calls** - Telephony integration
- **Audio messages** - Send/receive voice

### Tinyrobot
- TTS providers framework (stub)
- No voice input/wake
- No voice call support

### Missing
| Feature | Priority |
|---------|----------|
| Voice wake/hotword | High |
| Talk mode | Medium |
| Voice message handling | Medium |
| Telephony integration | Low |

---

## 7. Memory & RAG

### OpenClaw
- **Vector DB:** sqlite-vec
- **Hybrid search:** Vector + BM25
- **Auto-indexing:** File watching
- **Embedding providers:** OpenAI, Gemini, local
- **Session memory:** Automatic context

### Tinyrobot
- Session storage (JSONL)
- No vector search
- No RAG capabilities

### Missing
| Feature | Priority |
|---------|----------|
| Vector embeddings | Critical |
| Hybrid search | High |
| File-based RAG | High |
| Memory search tool | Critical |
| Auto-indexing | Medium |

---

## 8. Security Features

### OpenClaw
- Token/password auth
- Tailscale identity
- Rate limiting (auth attempts)
- Token hashing
- Docker sandboxing
- Seccomp/AppArmor
- SSRF protection (basic)

### Tinyrobot
- Token/password auth ✓
- Tailscale identity ✓
- Rate limiting (comprehensive) ✓✓
- Token hashing + rotation ✓✓
- Audit logging ✓✓
- WASM sandboxing ✓✓
- SSRF protection (comprehensive) ✓✓
- Pluggable credential storage ✓✓

### Tinyrobot Leads In:
- More comprehensive SSRF protection
- Better audit logging
- WASM sandboxing (stronger than Docker)
- Pluggable credential backends
- Token rotation with grace periods

---

## 9. Configuration & CLI

### OpenClaw CLI Commands
```
openclaw onboard          # Setup wizard
openclaw gateway          # Gateway control
openclaw agent            # Run agent
openclaw message send     # Send messages
openclaw channels         # Channel management
openclaw models           # Model configuration
openclaw doctor           # Diagnostics
openclaw browser          # Browser automation
openclaw nodes            # Node management
openclaw pairing          # Device pairing
openclaw skills           # Skills management
openclaw plugins          # Plugin management
openclaw memory           # Memory management
openclaw cron             # Scheduled jobs
openclaw hooks            # Hook management
openclaw config           # Configuration
openclaw update           # Self-update
openclaw tui              # Terminal UI
```

### Tinyrobot CLI Commands
```
tinyrobot start            # Start server
tinyrobot stop             # Stop server
tinyrobot status           # Check status
tinyrobot config validate  # Validate config
tinyrobot config get       # Get value
tinyrobot config set       # Set value
tinyrobot migrate          # Run migrations
tinyrobot version          # Show version
```

### Missing in Tinyrobot
| Command | Priority | Purpose |
|---------|----------|---------|
| `onboard` wizard | High | First-time setup |
| `agent` run | Medium | Direct agent execution |
| `message send` | High | CLI messaging |
| `channels` mgmt | Medium | Channel config |
| `models` mgmt | Critical | Multi-provider config |
| `doctor` | Medium | Diagnostics |
| `browser` | High | Browser automation CLI |
| `nodes` | Medium | Device management |
| `skills` | Medium | Skills marketplace |
| `memory` | High | RAG management |
| `cron` | Medium | Scheduled jobs CLI |
| `hooks` | Low | Webhook management |
| `tui` | Low | Terminal UI |

---

## 10. Unique Features Missing in Tinyrobot

### High Priority
1. **Multi-LLM support** - Router/failover between providers
2. **Browser automation** - Playwright/CDP integration
3. **File operations** - Read, write, patch files
4. **Web search** - Search and fetch tools
5. **Canvas/A2UI** - Visual workspace for agents
6. **Memory/RAG** - Vector search, embeddings
7. **Cross-channel messaging** - Send to any channel

### Medium Priority
8. **Cron/scheduler** - More robust than current
9. **Webhook system** - Dynamic webhook registration
10. **Node protocol** - Device capability advertisement
11. **Skills registry** - ClawdHub-like marketplace
12. **Model auth profiles** - Multiple API keys per provider

### Low Priority
13. **Compacting session** - Auto context management
14. **Block streaming** - Response coalescing
15. **Voice features** - Wake, talk mode
16. **Mobile apps** - iOS/Android companions
17. **Native desktop** - macOS menu bar app

---

## Priority Roadmap

### Phase 1: Critical (Immediate)
1. **Multi-LLM provider support**
   - OpenAI native integration
   - Google Gemini
   - Ollama/local
   - Model router with failover

2. **Essential tools**
   - Browser automation (Playwright)
   - File operations
   - Web search/fetch
   - Bash execution with sandbox

3. **Memory/RAG system**
   - Vector embeddings (sqlite-vec)
   - Memory search tool
   - File indexing

### Phase 2: High Priority (Next)
4. **Cross-channel messaging**
5. **Canvas/A2UI system**
6. **Enhanced CLI**
   - `models` command
   - `memory` command
   - `browser` command
   - `onboard` wizard

7. **Improved cron/scheduler**

### Phase 3: Medium Priority (Later)
8. **Webhook system**
9. **Node/device protocol**
10. **Skills registry**
11. **Voice features**

### Phase 4: Nice to Have
12. **Mobile apps**
13. **Native desktop apps**
14. **Additional channels**

---

## Summary

### Current State
- **Tinyrobot excels in:** Security, sandboxing, audit, credential storage
- **OpenClaw excels in:** Feature breadth, mobile, voice, multi-LLM

### Biggest Gaps
1. **Multi-LLM support** - Critical for user choice
2. **Tool breadth** - Need browser, files, web search
3. **Memory/RAG** - Essential for context
4. **Mobile presence** - No iOS/Android apps

### Recommendation
Focus Phase 1 on multi-LLM and essential tools. These provide the most user value and are required for parity with modern AI assistants.
