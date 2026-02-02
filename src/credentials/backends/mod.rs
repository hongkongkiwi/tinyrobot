//! Credential storage backend implementations
//!
//! This module provides pluggable credential storage backends:
//! - File-based storage with encryption (default)
//! - In-memory storage (for testing)
//! - Environment variables
//! - OS-native keychain (optional)
//! - AWS Systems Manager Parameter Store (ssm)
//! - Pass password manager (pass)
//! - KeePassXC database (keepassxc)

pub mod environment;
pub mod file;
pub mod memory;

// Cloud-based backends
#[cfg(feature = "aws-ssm")]
pub mod aws_ssm;

// Third-party password manager backends
#[cfg(feature = "pass")]
pub mod pass;

#[cfg(feature = "keepassxc")]
pub mod keepassxc;

// Re-export commonly used backends
pub use environment::EnvironmentStorageBackend;
pub use file::FileStorageBackend;
pub use memory::MemoryStorageBackend;

// Cloud-based backend re-exports
#[cfg(feature = "aws-ssm")]
pub use aws_ssm::AwsSsmStorageBackend;

#[cfg(feature = "pass")]
pub use pass::PassStorageBackend;

#[cfg(feature = "keepassxc")]
pub use keepassxc::KeePassXcStorageBackend;
