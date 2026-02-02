# Comprehensive Admin Web UI Design

**Date**: 2026-01-31
**Tech Stack**: Leptos 0.8 (Rust), WASM-based frontend
**Real-time**: WebSocket streaming for all metrics and events

---

## 1. Architecture Overview

```
┌─────────────────────────────────────────────────────────────────────────────┐
│                         Admin Web UI (Leptos 0.8 WASM)                       │
├─────────────┬─────────────┬─────────────┬─────────────┬─────────────────────┤
│  Dashboard  │   Plugins   │  Channels   │   Config    │     Settings        │
│  Overview   │  Manager    │  Manager    │   Editor    │     & Security      │
├─────────────┼─────────────┼─────────────┼─────────────┼─────────────────────┤
│  Resource   │  Audit      │   Tools     │  Credentials│    Real-time        │
│  Monitor    │   Logs      │  Registry   │   Manager   │    Event Stream     │
└─────────────┴─────────────┴─────────────┴─────────────┴─────────────────────┘
                                      │
                                      ▼
┌─────────────────────────────────────────────────────────────────────────────┐
│                        TinyRobot Control API (REST + WS)                      │
├─────────────────────────────────────────────────────────────────────────────┤
│  GET /control/status        │  GET /control/channels    │  POST /control/config│
│  GET /control/plugins/*     │  POST /control/plugins/*  │  DELETE /control/...│
│  GET /ws/events             │  GET /ws/metrics          │  GET /ws/logs       │
└─────────────────────────────────────────────────────────────────────────────┘
```

### Project Structure

```
src/
├── ui/
│   ├── main.rs                    # Leptos app entry point
│   ├── lib.rs                     # Library exports
│   ├── components/
│   │   ├── mod.rs
│   │   ├── layout/                # App shell, sidebar, header
│   │   │   ├── mod.rs
│   │   │   ├── app_shell.rs
│   │   │   ├── sidebar.rs
│   │   │   └── header.rs
│   │   ├── common/                # Reusable UI components
│   │   │   ├── mod.rs
│   │   │   ├── button.rs
│   │   │   ├── modal.rs
│   │   │   ├── table.rs
│   │   │   ├── badge.rs
│   │   │   ├── card.rs
│   │   │   ├── input.rs
│   │   │   ├── select.rs
│   │   │   ├── tabs.rs
│   │   │   ├── toast.rs
│   │   │   ├── spinner.rs
│   │   │   └── chart.rs           # Charts for metrics
│   │   └── icons/                 # Icon components
│   │       ├── mod.rs
│   │       ├── plugin.rs
│   │       ├── channel.rs
│   │       ├── metrics.rs
│   │       └── system.rs
│   ├── pages/
│   │   ├── mod.rs
│   │   ├── dashboard/
│   │   │   ├── mod.rs
│   │   │   ├── overview.rs        # Main dashboard
│   │   │   └── metrics.rs         # Real-time metrics
│   │   ├── plugins/
│   │   │   ├── mod.rs
│   │   │   ├── list.rs            # Plugin list with filtering
│   │   │   ├── detail.rs          # Plugin detail view
│   │   │   ├── install.rs         # Plugin installation
│   │   │   └── config.rs          # Plugin configuration editor
│   │   ├── channels/
│   │   │   ├── mod.rs
│   │   │   ├── list.rs
│   │   │   └── detail.rs
│   │   ├── config/
│   │   │   ├── mod.rs
│   │   │   ├── editor.rs          # JSON5 config editor
│   │   │   └── validator.rs
│   │   ├── audit/
│   │   │   ├── mod.rs
│   │   │   └── logs.rs
│   │   ├── credentials/
│   │   │   ├── mod.rs
│   │   │   └── manager.rs
│   │   ├── resources/
│   │   │   ├── mod.rs
│   │   │   └── monitor.rs
│   │   └── settings/
│   │       ├── mod.rs
│   │       └── security.rs
│   ├── state/
│   │   ├── mod.rs
│   │   ├── global_state.rs        # App-wide state (Leptos store)
│   │   ├── websocket.rs           # WebSocket connection manager
│   │   ├── auth.rs                # Auth state
│   │   └── stores/                # Page-specific stores
│   ├── api/
│   │   ├── mod.rs
│   │   ├── client.rs              # REST API client
│   │   ├── types.rs               # API types
│   │   └── endpoints.rs           # Endpoint definitions
│   └── utils/
│       ├── mod.rs
│       ├── formatters.rs          # Time, bytes, numbers
│       └── validators.rs
```

---

## 2. Dashboard Overview Page

### Components

```
┌─────────────────────────────────────────────────────────────────────────────┐
│  Dashboard                              ──────────────────────────────────  │
│                                                                              │
│  ┌─────────────────────┐  ┌─────────────────────┐  ┌─────────────────────┐ │
│  │ System Status       │  │ Active Plugins      │  │ Connected Channels  │ │
│  │ ● Online (98.5%)    │  │ 12 / 15 loaded      │  │ 8 / 12 connected    │ │
│  │ Uptime: 14d 3h 22m  │  │ 3 updating...       │  │ 2 errors            │ │
│  └─────────────────────┘  └─────────────────────┘  └─────────────────────┘ │
│                                                                              │
│  ┌───────────────────────────────────────────────────────────────────────┐  │
│  │ Real-time Resource Usage (Live Chart)                                 │  │
│  │                                                                       │  │
│  │  Memory: ████████████░░░░░░░░░░░░  640MB / 1024MB                    │  │
│  │  CPU:    ████████░░░░░░░░░░░░░░░░  45%                                │  │
│  │  Network: ██░░░░░░░░░░░░░░░░░░░░░░  2.4 MB/s                         │  │
│  │                                                                       │  │
│  └───────────────────────────────────────────────────────────────────────┘  │
│                                                                              │
│  ┌─────────────────────┐  ┌─────────────────────┐                           │
│  │ Recent Alerts       │  │ Activity Feed       │                           │
│  │ ⚠️ Plugin X high CPU│  │ ✓ Plugin Y loaded   │                           │
│  │ ⚠️ Rate limit hit   │  │ ✓ Channel Z connect │                           │
│  │ ✓ Issue resolved    │  │ ⚠️ Config updated   │                           │
│  └─────────────────────┘  └─────────────────────┘                           │
└─────────────────────────────────────────────────────────────────────────────┘
```

### Data Points

```rust
// API Response: GET /control/status
struct DashboardOverview {
    // System Info
    version: String,
    uptime_seconds: i64,
    platform: String,
    arch: String,

    // Counts
    total_plugins: usize,
    loaded_plugins: usize,
    active_plugins: usize,
    total_channels: usize,
    connected_channels: usize,

    // Real-time metrics (updated via WS)
    memory_usage_bytes: u64,
    memory_limit_bytes: u64,
    cpu_percent: f64,
    network_bytes_per_sec: u64,
    active_connections: usize,

    // Recent data
    recent_alerts: Vec<Alert>,
    activity_feed: Vec<ActivityEvent>,
}

// WebSocket Events for Dashboard
enum DashboardEvent {
    MetricUpdate(MetricUpdate),
    Alert(Alert),
    Activity(ActivityEvent),
    PluginStateChange(PluginStateChange),
    ChannelStateChange(ChannelStateChange),
}
```

---

## 3. Plugin Management (Full CRUD)

### Plugin List View

```
┌─────────────────────────────────────────────────────────────────────────────┐
│  Plugins                                         [+ Install New Plugin]     │
├─────────────────────────────────────────────────────────────────────────────┤
│  Search: [───────────────]  Filter: [All kinds ▼]  Sort: [Status ▼]        │
├─────────────────────────────────────────────────────────────────────────────┤
│  ┌──────────────────────────────────────────────────────────────────────┐  │
│  │ Name            │ Kind    │ Version │ Status    │ Resources │ Actions│ │
│  ├──────────────────────────────────────────────────────────────────────┤  │
│  │ discord-bot     │ Channel │ 2.1.0   │ ● Running │ 32MB/64MB │ [⚙️]   │ │
│  │                 │         │         │           │ CPU 12%   │ [⟳]     │ │
│  │                 │         │         │           │           │ [🗑]     │ │
│  ├──────────────────────────────────────────────────────────────────────┤  │
│  │ file-operations │ Tool    │ 1.5.2   │ ● Running │ 16MB/64MB │ [⚙️]   │ │
│  │                 │         │         │           │ CPU 3%    │ [⟳]     │ │
│  ├──────────────────────────────────────────────────────────────────────┤  │
│  │ github-webhook  │ Webhook │ 1.0.0   │ ⚠️ Error  │ 8MB/64MB  │ [⚙️]   │ │
│  │                 │         │         │ Config err│ CPU 0%    │ [⟳]     │ │
│  │                 │         │         │           │           │ [🗑]     │ │
│  ├──────────────────────────────────────────────────────────────────────┤  │
│  │ slack-service   │ Service │ 3.2.1   │ ○ Stopped │ -         │ [⚙️]   │ │
│  │                 │         │         │           │           │ [▶️]     │ │
│  └──────────────────────────────────────────────────────────────────────┘  │
└─────────────────────────────────────────────────────────────────────────────┘
```

### Plugin Detail View

```
┌─────────────────────────────────────────────────────────────────────────────┐
│  discord-bot                                     [▶️ Start] [⏸ Stop] [⟳ Reload]│
├─────────────────────────────────────────────────────────────────────────────┤
│                                                                              │
│  ┌─ Overview ───────────────────────┐  ┌─ Capabilities ────────────────────┐│
│  │ Kind: Channel                    │  │ □ send_message                    ││
│  │ Version: 2.1.0                   │  │ □ receive_message                 ││
│  │ Author: TinyRobot Team            │  │ □ manage_channels                 ││
│  │ License: MIT                     │  │ □ presence                        ││
│  │ Loaded: 2024-01-15 10:30:00 UTC  │  │                                    ││
│  └──────────────────────────────────┘  └───────────────────────────────────┘│
│                                                                              │
│  ┌─ Resource Usage (Live) ─────────────────────────────────────────────────┐│
│  │ Memory: ████████████████████░░░░░░░░░░░░░░░░░░░░░░░░░░░ 32MB / 64MB   ││
│  │ CPU:    ████████████░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░ 12%          ││
│  │ Network: ██░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░ 1.2 MB/s    ││
│  │ File Ops: 450 / 1000 per min                                            ││
│  └────────────────────────────────────────────────────────────────────────┘│
│                                                                              │
│  ┌─ Rate Limiting ────────────────────────────────────────────────────────┐│
│  │ Requests: 1,234 / 1,000 per minute  ⚠️ Near limit                       ││
│  │ Remaining: 0  │  Reset in: 23s                                          ││
│  │ Denied: 45    │  Burst: 20                                              ││
│  └────────────────────────────────────────────────────────────────────────┘│
│                                                                              │
│  ┌─ Configuration ────────────────────────────────────────────────────────┐│
│  │ {                                                                     ││
│  │   "token": "***hidden***",                                            ││
│  │   "server_id": "123456789",                                           ││
│  │   "channels": ["general", "alerts"],                                   ││
│  │   "prefix": "!",                                                       ││
│  │   "log_level": "info"                                                  ││
│  │ }                                                                     ││
│  │                                       [Save Config]                     ││
│  └────────────────────────────────────────────────────────────────────────┘│
│                                                                              │
│  ┌─ Audit Log ────────────────────────────────────────────────────────────┐│
│  │ 10:30:15 INSTALL    Plugin installed                                   ││
│  │ 10:30:16 LOAD       Plugin loaded successfully                         ││
│  │ 10:31:00 CRED_ACCESS Credential "token" accessed                       ││
│  │ 10:32:45 HTTP_REQ   GET /api/channels                                  ││
│  │ 10:35:22 ERROR      Connection timeout to Discord                     ││
│  └────────────────────────────────────────────────────────────────────────┘│
└─────────────────────────────────────────────────────────────────────────────┘
```

### Plugin Installation

```
┌─────────────────────────────────────────────────────────────────────────────┐
│  Install New Plugin                                                        │
├─────────────────────────────────────────────────────────────────────────────┤
│                                                                              │
│  Installation Source:                                                       │
│  ┌──────────────────────────────────────────────────────────────────────┐  │
│  │ ○ Upload WASM file              [Choose File...] plugin.wasm         │  │
│  │ ○ Install from registry         [Browse Registry ▼]                   │  │
│  │ ○ Install from URL              [https://...────────]                  │  │
│  └──────────────────────────────────────────────────────────────────────┘  │
│                                                                              │
│  Manifest Preview:                                                          │
│  ┌──────────────────────────────────────────────────────────────────────┐  │
│  │ {                                                                     │  │
│  │   "id": "my-plugin",                                                  │  │
│  │   "name": "My Plugin",                                                │  │
│  │   "kind": "tool",                                                     │  │
│  │   "version": "1.0.0",                                                 │  │
│  │   "capabilities": ["http_fetch", "file_read"]                         │  │
│  │ }                                                                     │  │
│  └──────────────────────────────────────────────────────────────────────┘  │
│                                                                              │
│  Capability Requests:                                                       │
│  □ http_fetch    - Allow HTTP requests                                     │
│  □ file_read     - Read files from sandbox                                 │
│  □ file_write    - Write files to sandbox                                  │
│  □ credential    - Access stored credentials                               │
│  □ process       - Spawn external processes                                │
│                                                                              │
│  [Cancel]                                                   [Install Plugin]│
└─────────────────────────────────────────────────────────────────────────────┘
```

### API Endpoints for Plugin CRUD

```rust
// GET /control/plugins - List all plugins
struct PluginListResponse {
    plugins: Vec<PluginInfo>,
}

struct PluginInfo {
    id: String,
    name: String,
    kind: PluginKind,
    version: String,
    author: Option<String>,
    license: Option<String>,
    status: PluginStatus, // Loading, Loaded, Running, Error, Stopped
    loaded_at: Option<String>,
    last_error: Option<String>,
    manifest: PluginManifest,
}

// GET /control/plugins/:id - Get plugin details
// POST /control/plugins - Install new plugin (multipart form with wasm + manifest)
// PUT /control/plugins/:id/config - Update plugin configuration
// DELETE /control/plugins/:id - Uninstall plugin
// POST /control/plugins/:id/reload - Hot reload plugin
// POST /control/plugins/:id/start - Start plugin
// POST /control/plugins/:id/stop - Stop plugin
```

---

## 4. Channel Management

```
┌─────────────────────────────────────────────────────────────────────────────┐
│  Channels                                                                     │
├─────────────────────────────────────────────────────────────────────────────┤
│  Search: [───────────────]  Filter: [All status ▼]                           │
├─────────────────────────────────────────────────────────────────────────────┤
│  ┌──────────────────────────────────────────────────────────────────────┐   │
│  │ Name          │ Type     │ Status     │ Last Connected    │ Actions  │   │
│  ├──────────────────────────────────────────────────────────────────────┤   │
│  │ #general      │ Discord  │ ● Running  │ 2 min ago         │ [⚙️][⟳] │   │
│  │ #alerts       │ Discord  │ ● Running  │ 2 min ago         │ [⚙️][⟳] │   │
│  │ @user1        │ Telegram │ ● Running  │ 5 min ago         │ [⚙️][⟳] │   │
│  │ #support      │ Slack    │ ⚠️ Error   │ 2 hours ago       │ [⚙️][⟳] │   │
│  │ webhook       │ Webhook  │ ● Running  │ -                 │ [⚙️]     │   │
│  └──────────────────────────────────────────────────────────────────────┘   │
└─────────────────────────────────────────────────────────────────────────────┘

Channel Detail View:
┌─ Status ────────────────────┐  ┌─ Configuration ──────────────────────────┐
│ Status: ⚠️ Error            │  │ {                                        │
│ Error: Connection timeout   │  │   "token": "***hidden***",               │
│ Retry count: 3/5            │  │   "server": "discord.gg/xxx",            │
│ Last success: 2h ago        │  │   "channels": ["general", "alerts"],     │
└─────────────────────────────┘  │   "prefix": "!",                          │
                                │   "log_level": "info"                       │
                                │ }                                          │
                                └─────────────────────────────────────────────┘
```

---

## 5. Configuration Editor

```
┌─────────────────────────────────────────────────────────────────────────────┐
│  Configuration                                            [Validate] [Save]  │
├─────────────────────────────────────────────────────────────────────────────┤
│                                                                              │
│  Config Path: plugins.[discord-bot]                                           │
│                                                                              │
│  ┌───────────────────────────────────────────────────────────────────────┐  │
│  │ {                                                                       │  │
│  │   "token": "***hidden***",                                             │  │
│  │   "server_id": "123456789",                                            │  │
│  │   "channels": [                                                         │  │
│  │     {                                                                   │  │
│  │       "id": "general",                                                  │  │
│  │       "name": "General Chat",      ← Edit field selected               │  │
│  │       "permissions": ["read", "write"]                                  │  │
│  │     },                                                                  │  │
│  │     {                                                                   │  │
│  │       "id": "alerts",                                                   │  │
│  │       "name": "Alerts",                                                 │  │
│  │       "permissions": ["read"]                                           │  │
│  │     }                                                                   │  │
│  │   ],                                                                    │  │
│  │   "prefix": "!",                                                        │  │
│  │   "log_level": "info"                                                   │  │
│  │ }                                                                       │  │
│  └───────────────────────────────────────────────────────────────────────┘  │
│                                                                              │
│  Validation: ✓ Valid JSON5                                                  │
│  Warnings:  ⚠️ Field "server_id" is deprecated, use "guild_id" instead     │
│                                                                              │
│  Config History:                                                             │
│  ● Today 10:30  - Updated token                                             │
│  ● Today 09:15  - Added alerts channel                                      │
│  ● Yesterday    - Initial configuration                                     │
└─────────────────────────────────────────────────────────────────────────────┘
```

---

## 6. Audit Logs Viewer

```
┌─────────────────────────────────────────────────────────────────────────────┐
│  Audit Logs                                                   [Export]      │
├─────────────────────────────────────────────────────────────────────────────┤
│  Filter: [All types ▼]  [All plugins ▼]  [All severity ▼]  [Time range ▼]  │
├─────────────────────────────────────────────────────────────────────────────┤
│  Timestamp          │ Type              │ Plugin      │ Message            │
│ ────────────────────┼───────────────────┼─────────────┼────────────────────│
│  2026-01-31 10:35:22│ ⚠️ RATE_LIMIT     │ discord-bot │ Rate limit exceeded│
│  2026-01-31 10:35:20│ ✓ HTTP_REQUEST    │ github-hook │ GET /payload       │
│  2026-01-31 10:35:18│ ⚠️ CAPABILITY_DEN │ file-tool   │ file_write denied  │
│  2026-01-31 10:35:15│ ✓ CRED_ACCESS     │ slack-bot   │ token accessed     │
│  2026-01-31 10:35:12│ ✓ PLUGIN_LOAD     │ system      │ discord-bot loaded │
│  2026-01-31 10:35:10│ ⚠️ RESOURCE_WARN  │ youtube-dl  │ Memory at 90%      │
│  2026-01-31 10:35:08│ ✓ FILE_OP         │ file-tool   │ Read /data/file.txt│
└─────────────────────────────────────────────────────────────────────────────┘
```

---

## 7. Resource Monitor (Real-time Charts)

```
┌─────────────────────────────────────────────────────────────────────────────┐
│  Resource Monitor                                         [Last 1h ▼]        │
├─────────────────────────────────────────────────────────────────────────────┤
│                                                                              │
│  ┌─ Memory Usage ──────────────────────────────────────────────────────────┐│
│  │                                                                         ││
│  │  MB                                                                          ││
│  │ 1024 ┤                                                                    ││
│  │  768 ┤███████████████████████████████████████                           ││
│  │  512 ┤███████████████████████████████████████████████████████████████     ││
│  │  256 ┤███████████████████████████████████████████████████████████████     ││
│  │    0 ┼───────────────────────────────────────────────────────────────   ││
│  │       └───────────────────────────────────────────────────────────────   ││
│  │         10:00    10:15    10:30    10:45    11:00    11:15    11:30       ││
│  │                                                                         ││
│  │  Peak: 896MB  │  Avg: 640MB  │  Current: 768MB  │  Limit: 1024MB          ││
│  └────────────────────────────────────────────────────────────────────────┘│
│                                                                              │
│  ┌─ CPU Usage ─────────────────────────────────────────────────────────────┐│
│  │                                                                         ││
│  │  %                                                                           ││
│  │ 100 ┤                                                                    ││
│  │  75 ┤████████████                                                      ││
│  │  50 ┤██████████████████████████                                         ││
│  │  25 ┤████████████████████████████████████████████                        ││
│  │   0 ┼────────────────────────────────────────────────────────────────  ││
│  │       └───────────────────────────────────────────────────────────────   ││
│  │                                                                         ││
│  │  Peak: 78%  │  Avg: 45%  │  Current: 52%  │  Limit: 50% (warning at 80%) ││
│  └────────────────────────────────────────────────────────────────────────┘│
│                                                                              │
│  ┌─ Per-Plugin Resource Usage ─────────────────────────────────────────────┐│
│  │ Plugin           │ Memory   │ CPU    │ Network  │ FileOps  │ Status     ││
│  │ discord-bot      │ 32MB     │ 12%    │ 1.2MB/s  │ 450/min  │ ● Running  ││
│  │ file-operations  │ 16MB     │ 3%     │ 0.1MB/s  │ 890/min  │ ● Running  ││
│  │ youtube-dl       │ 128MB    │ 45%    │ 5.2MB/s  │ 50/min   │ ● Running  ││
│  │ github-hook      │ 8MB      │ 0%     │ 0.0MB/s  │ 10/min   │ ● Running  ││
│  └────────────────────────────────────────────────────────────────────────┘│
└─────────────────────────────────────────────────────────────────────────────┘
```

---

## 8. Credentials Manager

```
┌─────────────────────────────────────────────────────────────────────────────┐
│  Credentials                                                                │
├─────────────────────────────────────────────────────────────────────────────┤
│  [+ Add Credential]                                                         │
├─────────────────────────────────────────────────────────────────────────────┤
│  ┌───────────────────────────────────────────────────────────────────────┐   │
│  │ Kind        │ ID              │ Plugin       │ Last Used    │ Actions │   │
│  ├───────────────────────────────────────────────────────────────────────┤   │
│  │ API Token   │ discord-default │ discord-bot  │ 2 min ago    │ [👁][🗑] │   │
│  │ OAuth Token │ github-app      │ github-hook  │ 5 min ago    │ [👁][🗑] │   │
│  │ API Key     │ openai-primary  │ llm-provider │ 1 min ago    │ [👁][🗑] │   │
│  │ Password    │ smtp-relay      │ email-bot    │ 1 hour ago   │ [👁][🗑] │   │
│  └───────────────────────────────────────────────────────────────────────┘   │
└─────────────────────────────────────────────────────────────────────────────┘

View Credential Modal:
┌─────────────────────────────────────────────────────────────────────────────┐
│  View Credential                                                            │
├─────────────────────────────────────────────────────────────────────────────┤
│  Kind: API Token                                                            │
│  ID: discord-default                                                        │
│  Plugin: discord-bot                                                        │
│  Created: 2024-01-10                                                        │
│  Last Used: 2 min ago                                                       │
│  Usage Count: 1,234                                                         │
│                                                                              │
│  Value: [••••••••••••••••••••••••••••••••••••••••••••••••••••••••]  [Copy] │
│                                                                              │
│  [Delete Credential]                                                        │
└─────────────────────────────────────────────────────────────────────────────┘
```

---

## 9. WebSocket Protocol for Real-time Updates

### Client → Server Messages

```rust
enum ClientWsMessage {
    // Subscription management
    Subscribe {
        channels: Vec<WsChannel>,
    },
    Unsubscribe {
        channels: Vec<WsChannel>,
    },

    // CRUD operations
    PluginOperation {
        plugin_id: String,
        operation: PluginOperation,
    },
    ConfigUpdate {
        path: String,
        value: serde_json::Value,
        base_hash: Option<String>,
    },

    // Requests
    RequestMetrics {
        interval_seconds: u64,
        duration_seconds: u64,
    },
    RequestAuditLogs {
        filter: AuditFilter,
        limit: usize,
    },
}
```

### Server → Client Messages

```rust
enum ServerWsMessage {
    // Metrics (streamed based on interval)
    MetricUpdate {
        timestamp: i64,
        memory_bytes: u64,
        cpu_percent: f64,
        network_bytes_per_sec: u64,
        active_connections: usize,
    },

    // Alerts
    Alert {
        severity: AlertSeverity,
        source: String,
        message: String,
        timestamp: i64,
    },

    // Audit events
    AuditEvent {
        timestamp: i64,
        event_type: AuditEventType,
        plugin_id: Option<String>,
        message: String,
        details: Option<serde_json::Value>,
    },

    // State changes
    PluginStateChange {
        plugin_id: String,
        old_status: PluginStatus,
        new_status: PluginStatus,
        error: Option<String>,
    },
    ChannelStateChange {
        channel_id: String,
        old_status: ChannelStatus,
        new_status: ChannelStatus,
        error: Option<String>,
    },

    // Configuration changes
    ConfigChanged {
        path: String,
        new_value: serde_json::Value,
        changed_by: String,
        timestamp: i64,
    },

    // Rate limit status
    RateLimitUpdate {
        plugin_id: String,
        remaining: u32,
        reset_seconds: u64,
        is_exempt: bool,
    },

    // Acknowledgments
    Ack {
        request_id: String,
        success: bool,
        error: Option<String>,
        result: Option<serde_json::Value>,
    },
}
```

### WebSocket Channels

```rust
enum WsChannel {
    Metrics,          // Real-time resource metrics (1Hz default)
    Alerts,           // All alerts and warnings
    Audit,            // All audit events
    PluginState,      // Plugin status changes
    ChannelState,     // Channel status changes
    ConfigChanges,    // Configuration modifications
    RateLimits,       // Rate limit updates
}
```

---

## 10. State Management (Leptos 0.8)

```rust
// Global app state using Leptos store
#[derive(Clone)]
struct AppState {
    // Connection state
    ws_connected: RwSignal<bool>,
    ws_connection_id: RwSignal<Option<String>>,

    // Dashboard data
    system_info: RwSignal<Option<SystemInfo>>,
    metrics: RwSignal<MetricsSnapshot>,
    alerts: RwSignal<Vec<Alert>>,
    recent_activity: RwSignal<Vec<ActivityEvent>>,

    // Plugin state
    plugins: RwSignal<Vec<PluginInfo>>,
    plugin_details: FxHashMap<String, RwSignal<PluginDetail>>,

    // Channel state
    channels: RwSignal<Vec<ChannelInfo>>,

    // Config state
    config: RwSignal<serde_json::Value>,
    config_dirty: RwSignal<bool>,
    config_validation_errors: RwSignal<Vec<ConfigError>>,

    // UI state
    current_page: RwSignal<Page>,
    sidebar_collapsed: RwSignal<bool>,
    toasts: RwSignal<Vec<Toast>>,
    modals: RwSignal<Vec<Modal>>,

    // User state
    auth: RwSignal<Option<AuthState>>,
}

// WebSocket connection manager
struct WsManager {
    connection: WebSocket,
    subscriptions: RwSignal<FxHashSet<WsChannel>>,
    message_queue: RwSignal<Vec<ClientWsMessage>>,
    reconnect_attempts: RwSignal<u32>,
    on_message: EventCallback<ServerWsMessage>,
}
```

---

## 11. API Endpoints Summary

| Method | Path | Purpose |
|--------|------|---------|
| GET | /control/status | Dashboard overview |
| GET | /control/plugins | List all plugins |
| GET | /control/plugins/:id | Get plugin details |
| POST | /control/plugins | Install plugin |
| PUT | /control/plugins/:id/config | Update plugin config |
| DELETE | /control/plugins/:id | Uninstall plugin |
| POST | /control/plugins/:id/reload | Hot reload |
| POST | /control/plugins/:id/start | Start plugin |
| POST | /control/plugins/:id/stop | Stop plugin |
| GET | /control/channels | List channels |
| GET | /control/channels/:id | Get channel details |
| POST | /control/channels/:id/test | Test channel connection |
| GET | /control/config | Get full config |
| POST | /control/config | Update config |
| POST | /control/config/validate | Validate config |
| GET | /control/audit | Get audit logs |
| GET | /control/credentials | List credentials |
| POST | /control/credentials | Add credential |
| DELETE | /control/credentials/:id | Delete credential |
| GET | /control/resources | Get resource usage |
| GET | /control/ratelimits | Get rate limit status |
| GET | /health | Health check |
| WS | /ws/events | Real-time event stream |
| WS | /ws/metrics | Real-time metrics |

---

## 12. Implementation Phases

### Phase 1: Foundation
- Set up Leptos 0.8 project
- Create app shell (sidebar, header, routing)
- Implement API client
- Set up WebSocket connection manager
- Build common UI components (button, modal, table, badge, toast)

### Phase 2: Dashboard
- Dashboard overview page
- Real-time metrics display
- Alert notifications
- Activity feed

### Phase 3: Plugin Management
- Plugin list with filtering/sorting
- Plugin detail view
- Plugin installation UI
- Plugin configuration editor
- Hot reload functionality

### Phase 4: Channels & Config
- Channel management
- Configuration editor with validation
- Config history viewer

### Phase 5: Monitoring & Security
- Resource usage charts
- Audit log viewer
- Credentials manager
- Rate limiting display

### Phase 6: Polish
- Charts and visualizations
- Keyboard shortcuts
- Dark/light theme
- Mobile responsiveness
- Accessibility improvements
