//! Container registry for tracking sandbox containers

use serde::{Deserialize, Serialize};
use std::fs::{create_dir_all, read_to_string, write};
use std::path::PathBuf;

use crate::sandbox::constants::{
    resolve_sandbox_browser_registry_path, resolve_sandbox_registry_path,
    resolve_sandbox_state_dir,
};

/// Registry entry for a sandbox container
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryEntry {
    pub container_name: String,
    pub session_key: String,
    pub created_at_ms: u64,
    pub last_used_at_ms: u64,
    pub image: String,
    pub config_hash: Option<String>,
}

/// Container registry
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Registry {
    pub entries: Vec<RegistryEntry>,
}

/// Registry entry for a sandbox browser
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserRegistryEntry {
    pub container_name: String,
    pub session_key: String,
    pub created_at_ms: u64,
    pub last_used_at_ms: u64,
    pub image: String,
    pub cdp_port: u16,
    pub no_vnc_port: Option<u16>,
}

/// Browser registry
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BrowserRegistry {
    pub entries: Vec<BrowserRegistryEntry>,
}

/// Read container registry
pub async fn read_registry() -> Registry {
    let path = resolve_sandbox_registry_path();

    match read_to_string(&path) {
        Ok(raw) => {
            let parsed: Registry = serde_json::from_str(&raw).unwrap_or_default();
            if parsed.entries.is_empty() {
                Registry::default()
            } else {
                parsed
            }
        }
        Err(_) => Registry::default(),
    }
}

/// Write container registry
async fn write_registry(registry: &Registry) -> Result<(), String> {
    let state_dir = resolve_sandbox_state_dir();
    create_dir_all(&state_dir).map_err(|e| format!("Failed to create state dir: {}", e))?;

    let path = resolve_sandbox_registry_path();
    let json = serde_json::to_string_pretty(registry)
        .map_err(|e| format!("Failed to serialize registry: {}", e))?;

    write(&path, json).map_err(|e| format!("Failed to write registry: {}", e))?;

    Ok(())
}

/// Update container registry with a new entry
pub async fn update_registry(entry: RegistryEntry) -> Result<(), String> {
    let mut registry = read_registry().await;

    // Preserve created_at_ms and image from existing entry if updating
    let container_name = entry.container_name.clone();
    let existing = registry.entries.iter().find(|e| e.container_name == container_name);

    let new_entry = RegistryEntry {
        container_name,
        session_key: entry.session_key,
        created_at_ms: existing.map_or(entry.created_at_ms, |e| e.created_at_ms),
        last_used_at_ms: entry.last_used_at_ms,
        image: existing.map_or(entry.image.clone(), |e| e.image.clone()),
        config_hash: entry.config_hash.or(existing.and_then(|e| e.config_hash.clone())),
    };

    registry.entries.retain(|e| e.container_name != new_entry.container_name);
    registry.entries.push(new_entry);

    write_registry(&registry).await?;

    Ok(())
}

/// Remove entry from container registry
pub async fn remove_registry_entry(container_name: &str) -> Result<(), String> {
    let mut registry = read_registry().await;
    let original_len = registry.entries.len();

    registry.entries.retain(|e| e.container_name != container_name);

    if registry.entries.len() == original_len {
        return Ok(()); // No changes needed
    }

    write_registry(&registry).await?;

    Ok(())
}

/// Read browser registry
pub async fn read_browser_registry() -> BrowserRegistry {
    let path = resolve_sandbox_browser_registry_path();

    match read_to_string(&path) {
        Ok(raw) => {
            let parsed: BrowserRegistry = serde_json::from_str(&raw).unwrap_or_default();
            if parsed.entries.is_empty() {
                BrowserRegistry::default()
            } else {
                parsed
            }
        }
        Err(_) => BrowserRegistry::default(),
    }
}

/// Write browser registry
async fn write_browser_registry(registry: &BrowserRegistry) -> Result<(), String> {
    let state_dir = resolve_sandbox_state_dir();
    create_dir_all(&state_dir).map_err(|e| format!("Failed to create state dir: {}", e))?;

    let path = resolve_sandbox_browser_registry_path();
    let json = serde_json::to_string_pretty(registry)
        .map_err(|e| format!("Failed to serialize browser registry: {}", e))?;

    write(&path, json).map_err(|e| format!("Failed to write browser registry: {}", e))?;

    Ok(())
}

/// Update browser registry with a new entry
pub async fn update_browser_registry(entry: BrowserRegistryEntry) -> Result<(), String> {
    let mut registry = read_browser_registry().await;

    // Preserve created_at_ms and image from existing entry if updating
    let container_name = entry.container_name.clone();
    let existing = registry.entries.iter().find(|e| e.container_name == container_name);

    let new_entry = BrowserRegistryEntry {
        container_name,
        session_key: entry.session_key,
        created_at_ms: existing.map_or(entry.created_at_ms, |e| e.created_at_ms),
        last_used_at_ms: entry.last_used_at_ms,
        image: existing.map_or(entry.image.clone(), |e| e.image.clone()),
        cdp_port: entry.cdp_port,
        no_vnc_port: entry.no_vnc_port,
    };

    registry.entries.retain(|e| e.container_name != new_entry.container_name);
    registry.entries.push(new_entry);

    write_browser_registry(&registry).await?;

    Ok(())
}

/// Remove entry from browser registry
pub async fn remove_browser_registry_entry(container_name: &str) -> Result<(), String> {
    let mut registry = read_browser_registry().await;
    let original_len = registry.entries.len();

    registry
        .entries
        .retain(|e| e.container_name != container_name);

    if registry.entries.len() == original_len {
        return Ok(()); // No changes needed
    }

    write_browser_registry(&registry).await?;

    Ok(())
}
