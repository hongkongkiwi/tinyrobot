# Plan: Add Missing Upstream Features to Fork

## Goal
Add all upstream features that are missing from the fork, and fix pre-existing compilation issues.

## Execution Approach
- Port code directly from upstream, adapt to fork's API
- Fix pre-existing compilation errors in canvas, mod.rs, and other modules
- Verify with `cargo check` after each phase

## Tasks

### Phase 0: Fix Pre-existing Issues
- [ ] Fix canvas.rs compilation errors (missing fields on Canvas/CanvasError)
- [ ] Fix mod.rs compilation errors (missing WsServerState fields, match arm types)
- [ ] Fix other API mismatches

### Phase 1: Dependencies
- [ ] Add: chrono-tz, zeroize, hkdf, mdns-sd, rustls-pki-types, flate2, tar, crc32fast

### Phase 2: Links Module
- [x] Create `src/links/mod.rs` - URL extraction, HTML parsing, SSRF-protected fetching

### Phase 3: TLS Module
- [ ] Create `src/tls/mod.rs` - CA generation, certificate management, mTLS
- [ ] Create `src/tls/ca.rs` - Cluster CA generation

### Phase 4: Discovery Module
- [ ] Create `src/discovery/mod.rs` - mDNS service discovery

### Phase 5: Tailscale Module
- [ ] Create `src/tailscale/mod.rs` - Tailscale serve/funnel integration

### Phase 6: Inbound Channels
- [ ] Create `src/channels/inbound.rs` - Unified inbound handler
- [ ] Create `src/channels/discord_gateway.rs` - Discord Gateway
- [ ] Create `src/channels/slack_inbound.rs` - Slack Events API
- [ ] Create `src/channels/telegram_inbound.rs` - Telegram webhooks
- [ ] Update channels mod.rs

### Phase 7: Gateway Module (feature-gated)
- [ ] Create `src/gateway/mod.rs` - Remote gateway connection

### Phase 8: CLI Commands
- [ ] Add `backup` command
- [ ] Add `restore` command
- [ ] Add `tls init-ca`, `issue-cert`, `revoke-cert`, `show-ca` commands

### Phase 9: Server Enhancements
- [ ] Add CSRF protection to HTTP server
- [ ] Add `/metrics` Prometheus endpoint
- [ ] Add resource monitoring

## Verification
- Run `cargo check` after each phase
