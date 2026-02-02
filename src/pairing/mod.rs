//! DM Pairing Security Module
//!
//! Provides a pairing/approval system for direct messages (DMs) across channels.
//! Similar to OpenClaw's pairing system, this allows users to control who can
//! send messages to the bot via DMs.
//!
//! Security model:
//! - Default DM policy: `pairing` (require approval)
//! - Unknown senders receive a pairing code
//! - User approves via: `pairing.approve telegram ABC123`
//! - After approval, sender can message freely
//! - Group chats can require @mention to trigger responses

pub mod middleware;
pub mod registry;

pub use middleware::{PairingCheckResult, PairingMiddleware};
pub use registry::{PairingError, PairingRegistry, PairingRequest, PairingStatus};
