//! Docker container management for sandbox

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command as AsyncCommand;

use crate::sandbox::constants::{
    DEFAULT_SANDBOX_IMAGE, HOT_CONTAINER_WINDOW_MS, SANDBOX_AGENT_WORKSPACE_MOUNT,
};
use crate::sandbox::types::{
    SandboxBrowserConfig, SandboxBrowserContext, SandboxConfig, SandboxDockerConfig,
    SandboxMode, SandboxScope, SandboxToolPolicy, SandboxWorkspaceAccess,
};
use crate::sandbox::{
    read_browser_registry, read_registry, remove_browser_registry_entry, remove_registry_entry,
    update_browser_registry, update_registry, BrowserRegistryEntry, RegistryEntry,
};

/// Docker exec result
#[derive(Debug, Clone)]
pub struct DockerResult {
    pub stdout: String,
    pub stderr: String,
    pub code: i32,
}

/// Execute a docker command
pub async fn exec_docker(args: &[&str], allow_failure: bool) -> Result<DockerResult, String> {
    let mut cmd = AsyncCommand::new("docker");
    cmd.args(args);

    let output = match cmd.output().await {
        Ok(output) => output,
        Err(e) => {
            if allow_failure {
                return Err(format!("docker command failed: {}", e));
            }
            return Err(format!("Failed to execute docker: {}", e));
        }
    };

    let code = output.status.code().unwrap_or(0);

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();

    if code != 0 && !allow_failure {
        return Err(stderr.trim().to_string());
    }

    Ok(DockerResult {
        stdout,
        stderr,
        code,
    })
}

/// Execute docker synchronously (for blocking operations)
fn exec_docker_sync(args: &[&str]) -> Result<DockerResult, String> {
    let output = Command::new("docker")
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Failed to execute docker: {}", e))?;

    let code = output.status.code().unwrap_or(0);
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();

    if code != 0 {
        return Err(stderr.trim().to_string());
    }

    Ok(DockerResult { stdout, stderr, code })
}

/// Check if a docker image exists
pub async fn docker_image_exists(image: &str) -> Result<bool, String> {
    let result = exec_docker(&["image", "inspect", image], true).await?;

    if result.code == 0 {
        return Ok(true);
    }

    if result.stderr.contains("No such image") {
        return Ok(false);
    }

    Err(format!("Failed to inspect image: {}", result.stderr))
}

/// Ensure docker image exists, pull if needed
pub async fn ensure_docker_image(image: &str) -> Result<(), String> {
    if docker_image_exists(image).await? {
        return Ok(());
    }

    if image == DEFAULT_SANDBOX_IMAGE {
        // Pull debian base and tag it
        exec_docker(&["pull", "debian:bookworm-slim"], false).await?;
        exec_docker(&["tag", "debian:bookworm-slim", DEFAULT_SANDBOX_IMAGE], false).await?;
        return Ok(());
    }

    Err(format!(
        "Sandbox image not found: {}. Build or pull it first.",
        image
    ))
}

/// Container state information
#[derive(Debug, Clone)]
pub struct ContainerState {
    pub exists: bool,
    pub running: bool,
}

/// Get container state
pub async fn docker_container_state(name: &str) -> Result<ContainerState, String> {
    let result = exec_docker(&["inspect", "-f", "{{.State.Running}}", name], true).await?;

    if result.code != 0 {
        return Ok(ContainerState {
            exists: false,
            running: false,
        });
    }

    Ok(ContainerState {
        exists: true,
        running: result.stdout.trim() == "true",
    })
}

/// Get mapped port for container
pub async fn read_docker_port(container_name: &str, port: u16) -> Result<Option<u16>, String> {
    let result = exec_docker(
        &["port", container_name, &format!("{}/tcp", port)],
        true,
    )
    .await?;

    if result.code != 0 {
        return Ok(None);
    }

    let line = result.stdout.trim().lines().next().unwrap_or("");
    let captured = regex::Regex::new(r":(\d+)\s*$")
        .unwrap()
        .captures(line);

    if let Some(caps) = captured {
        if let Some(port_str) = caps.get(1) {
            if let Ok(parsed_port) = port_str.as_str().parse::<u16>() {
                return Ok(Some(parsed_port));
            }
        }
    }

    Ok(None)
}

/// Ulimit value representation
pub enum UlimitValue {
    Single(u64),
    SoftHard(u64, u64),
}

/// Format ulimit value for docker
fn format_ulimit_value(name: &str, value: &UlimitValue) -> Option<String> {
    if name.trim().is_empty() {
        return None;
    }

    match value {
        UlimitValue::Single(v) => Some(format!("{}={}", name, v)),
        UlimitValue::SoftHard(soft, hard) => Some(format!("{}={}:{}", name, soft, hard)),
    }
}

/// Build docker create arguments for sandbox container
pub fn build_sandbox_create_args(
    name: &str,
    cfg: &SandboxDockerConfig,
    scope_key: &str,
    created_at_ms: Option<u64>,
    labels: Option<&[(String, String)]>,
    config_hash: Option<&str>,
) -> Vec<String> {
    let created_at_ms = created_at_ms.unwrap_or_else(|| chrono::Utc::now().timestamp_millis() as u64);
    let mut args = vec!["create".to_string(), "--name".to_string(), name.to_string()];

    // Labels
    args.push("--label".to_string());
    args.push("carapace.sandbox=1".to_string());
    args.push("--label".to_string());
    args.push(format!("carapace.scopeKey={}", scope_key));
    args.push("--label".to_string());
    args.push(format!("carapace.createdAtMs={}", created_at_ms));

    if let Some(hash) = config_hash {
        args.push("--label".to_string());
        args.push(format!("carapace.configHash={}", hash));
    }

    if let Some(labels) = labels {
        for (key, value) in labels {
            if !key.is_empty() && !value.is_empty() {
                args.push("--label".to_string());
                args.push(format!("{}={}", key, value));
            }
        }
    }

    // Read-only root
    if cfg.read_only_root {
        args.push("--read-only".to_string());
    }

    // Tmpfs mounts
    for tmpfs in &cfg.tmpfs {
        args.push("--tmpfs".to_string());
        args.push(tmpfs.clone());
    }

    // Network
    if !cfg.network.is_empty() {
        args.push("--network".to_string());
        args.push(cfg.network.clone());
    }

    // User
    if let Some(ref user) = cfg.user {
        args.push("--user".to_string());
        args.push(user.clone());
    }

    // Capabilities to drop
    for cap in &cfg.cap_drop {
        args.push("--cap-drop".to_string());
        args.push(cap.clone());
    }

    // Security options
    args.push("--security-opt".to_string());
    args.push("no-new-privileges".to_string());

    if let Some(ref seccomp) = cfg.seccomp_profile {
        args.push("--security-opt".to_string());
        args.push(format!("seccomp={}", seccomp));
    }

    if let Some(ref apparmor) = cfg.apparmor_profile {
        args.push("--security-opt".to_string());
        args.push(format!("apparmor={}", apparmor));
    }

    // DNS
    for dns in &cfg.dns {
        if !dns.trim().is_empty() {
            args.push("--dns".to_string());
            args.push(dns.trim().to_string());
        }
    }

    // Extra hosts
    for host in &cfg.extra_hosts {
        if !host.trim().is_empty() {
            args.push("--add-host".to_string());
            args.push(host.trim().to_string());
        }
    }

    // PIDs limit
    if let Some(pids) = cfg.pids_limit {
        if pids > 0 {
            args.push("--pids-limit".to_string());
            args.push(pids.to_string());
        }
    }

    // Memory
    if let Some(ref memory) = cfg.memory {
        args.push("--memory".to_string());
        args.push(memory.clone());
    }

    // Memory swap
    if let Some(ref swap) = cfg.memory_swap {
        args.push("--memory-swap".to_string());
        args.push(swap.clone());
    }

    // CPUs
    if let Some(cpus) = cfg.cpus {
        if cpus > 0.0 {
            args.push("--cpus".to_string());
            args.push(format!("{}", cpus));
        }
    }

    // Ulimits
    for ulimit in &cfg.ulimits {
        args.push("--ulimit".to_string());
        args.push(ulimit.clone());
    }

    // Bind mounts
    for bind in &cfg.binds {
        args.push("-v".to_string());
        args.push(bind.clone());
    }

    args
}

/// Create sandbox container
async fn create_sandbox_container(
    name: &str,
    cfg: &SandboxDockerConfig,
    workspace_dir: &PathBuf,
    workspace_access: SandboxWorkspaceAccess,
    agent_workspace_dir: &PathBuf,
    scope_key: &str,
    config_hash: Option<&str>,
) -> Result<(), String> {
    ensure_docker_image(&cfg.image).await?;

    let mut args = build_sandbox_create_args(name, cfg, scope_key, None, None, config_hash);

    // Working directory
    args.push("--workdir".to_string());
    args.push(cfg.workdir.clone());

    // Workspace mount
    let main_mount_suffix = if workspace_access == SandboxWorkspaceAccess::ReadOnly
        && workspace_dir == agent_workspace_dir
    {
        ":ro"
    } else {
        ""
    };
    args.push("-v".to_string());
    args.push(format!("{}:{}{}", workspace_dir.display(), cfg.workdir, main_mount_suffix));

    // Agent workspace mount
    if workspace_access != SandboxWorkspaceAccess::None && workspace_dir != agent_workspace_dir {
        let agent_mount_suffix = if workspace_access == SandboxWorkspaceAccess::ReadOnly {
            ":ro"
        } else {
            ""
        };
        args.push("-v".to_string());
        args.push(format!(
            "{}:{}{}",
            agent_workspace_dir.display(),
            SANDBOX_AGENT_WORKSPACE_MOUNT,
            agent_mount_suffix
        ));
    }

    // Image and entrypoint
    args.push(cfg.image.clone());
    args.push("sleep".to_string());
    args.push("infinity".to_string());

    // Create and start container
    exec_docker(&args.iter().map(|s| s.as_str()).collect::<Vec<_>>(), false).await?;
    exec_docker(&["start", name], false).await?;

    // Run setup command if provided
    if let Some(ref setup_cmd) = cfg.setup_command {
        if !setup_cmd.trim().is_empty() {
            exec_docker(
                &["exec", "-i", name, "sh", "-lc", setup_cmd],
                false,
            )
            .await?;
        }
    }

    Ok(())
}

/// Read container config hash label
async fn read_container_config_hash(container_name: &str) -> Result<Option<String>, String> {
    let result = exec_docker(
        &[
            "inspect",
            "-f",
            &format!("{{{{ index .Config.Labels \"carapace.configHash\" }}}}"),
            container_name,
        ],
        true,
    )
    .await?;

    if result.code != 0 {
        return Ok(None);
    }

    let raw = result.stdout.trim();
    if raw.is_empty() || raw == "<no value>" {
        return Ok(None);
    }

    Ok(Some(raw.to_string()))
}

/// Compute config hash for container
pub fn compute_sandbox_config_hash(
    docker: &SandboxDockerConfig,
    workspace_access: SandboxWorkspaceAccess,
    workspace_dir: &PathBuf,
    agent_workspace_dir: &PathBuf,
) -> String {
    use sha2::Digest;

    let mut hasher = sha2::Sha256::new();

    // Hash relevant config fields
    hasher.update(docker.image.as_bytes());
    hasher.update(docker.workdir.as_bytes());
    hasher.update(docker.network.as_bytes());
    hasher.update(format!("{:?}", workspace_access).as_bytes());
    hasher.update(workspace_dir.display().to_string().as_bytes());
    hasher.update(agent_workspace_dir.display().to_string().as_bytes());

    // Include binds
    for bind in &docker.binds {
        hasher.update(bind.as_bytes());
    }

    format!("{:x}", hasher.finalize())
}

/// Ensure sandbox container exists and is running
pub async fn ensure_sandbox_container(
    session_key: &str,
    workspace_dir: &PathBuf,
    agent_workspace_dir: &PathBuf,
    cfg: &SandboxConfig,
) -> Result<String, String> {
    let scope_key = resolve_sandbox_scope_key(cfg.scope, session_key);
    let slug = if cfg.scope == SandboxScope::Shared {
        "shared".to_string()
    } else {
        slugify_session_key(&scope_key)
    };
    let name = format!("{}{}", cfg.docker.container_prefix, slug);
    let container_name = if name.len() > 63 {
        name[..63].to_string()
    } else {
        name
    };

    let expected_hash = compute_sandbox_config_hash(
        &cfg.docker,
        cfg.workspace_access,
        workspace_dir,
        agent_workspace_dir,
    );

    let now = chrono::Utc::now().timestamp_millis();
    let state = docker_container_state(&container_name).await?;

    let mut has_container = state.exists;
    let running = state.running;
    let mut current_hash: Option<String> = None;
    let mut hash_mismatch = false;
    let mut registry_entry: Option<RegistryEntry> = None;

    if has_container {
        let registry = read_registry().await;
        registry_entry = registry.entries.iter().find(|e| e.container_name == container_name).cloned();
        current_hash = read_container_config_hash(&container_name).await?;
        if current_hash.is_none() {
            current_hash = registry_entry.as_ref().and_then(|e| e.config_hash.clone());
        }
        hash_mismatch = current_hash.is_none() || current_hash.as_deref() != Some(&expected_hash);

        if hash_mismatch {
            let last_used_at_ms = registry_entry.as_ref().and_then(|e| Some(e.last_used_at_ms));
            let is_hot = running
                && last_used_at_ms.map_or(false, |t| now.saturating_sub(t as i64) < HOT_CONTAINER_WINDOW_MS as i64);
            if is_hot {
                tracing::warn!(
                    "Sandbox config changed for {} (recently used). Recreate to apply.",
                    container_name
                );
            } else {
                exec_docker(&["rm", "-f", &container_name], true).await?;
                has_container = false;
            }
        }
    }

    if !has_container {
        create_sandbox_container(
            &container_name,
            &cfg.docker,
            workspace_dir,
            cfg.workspace_access,
            agent_workspace_dir,
            &scope_key,
            Some(&expected_hash),
        )
        .await?;
    } else if !running {
        exec_docker(&["start", &container_name], false).await?;
    }

    update_registry(RegistryEntry {
        container_name: container_name.clone(),
        session_key: scope_key.clone(),
        created_at_ms: now as u64,
        last_used_at_ms: now as u64,
        image: cfg.docker.image.clone(),
        config_hash: Some(expected_hash),
    })
    .await?;

    Ok(container_name)
}

/// Resolve sandbox scope key from session key
pub fn resolve_sandbox_scope_key(scope: SandboxScope, session_key: &str) -> String {
    let trimmed = session_key.trim();

    match scope {
        SandboxScope::Shared => "shared".to_string(),
        SandboxScope::Session => trimmed.to_string(),
        SandboxScope::Agent => {
            // Extract agent ID from session key (format: "agent:id:...")
            if let Some(agent_id) = trimmed.split(':').nth(1) {
                format!("agent:{}", agent_id)
            } else {
                format!("agent:{}", trimmed)
            }
        }
    }
}

/// Slugify session key for container naming
pub fn slugify_session_key(value: &str) -> String {
    use sha2::Digest;

    let trimmed = value.trim();
    // Use SHA256 and take first 8 hex chars as the hash
    let hash = hex::encode(&sha2::Sha256::digest(trimmed.as_bytes()))[..8].to_string();

    let safe: String = trimmed
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || c == &'.' || c == &'_' || c == &'-')
        .collect();

    let base = if safe.len() > 32 {
        safe[..32].to_string()
    } else {
        safe.clone()
    };

    if base.is_empty() {
        format!("session-{}", hash)
    } else {
        format!("{}-{}", base, hash)
    }
}

/// Ensure sandbox browser container exists
pub async fn ensure_sandbox_browser(
    scope_key: &str,
    workspace_dir: &PathBuf,
    agent_workspace_dir: &PathBuf,
    cfg: &SandboxConfig,
    evaluate_enabled: Option<bool>,
) -> Result<Option<SandboxBrowserContext>, String> {
    if !cfg.browser.enabled {
        return Ok(None);
    }

    if !is_tool_allowed(&cfg.tools, "browser") {
        return Ok(None);
    }

    let slug = if cfg.scope == SandboxScope::Shared {
        "shared".to_string()
    } else {
        slugify_session_key(scope_key)
    };
    let name = format!("{}{}", cfg.browser.container_prefix, slug);
    let container_name = if name.len() > 63 {
        name[..63].to_string()
    } else {
        name
    };

    let state = docker_container_state(&container_name).await?;

    if !state.exists {
        ensure_docker_image(&cfg.browser.image).await?;

        let mut args = build_sandbox_create_args(
            &container_name,
            &cfg.docker,
            scope_key,
            None,
            Some(&[("carapace.sandboxBrowser".to_string(), "1".to_string())]),
            None,
        );

        // Workspace mount
        let main_mount_suffix = if cfg.workspace_access == SandboxWorkspaceAccess::ReadOnly
            && workspace_dir == agent_workspace_dir
        {
            ":ro"
        } else {
            ""
        };
        args.push("-v".to_string());
        args.push(format!("{}:{}{}", workspace_dir.display(), cfg.docker.workdir, main_mount_suffix));

        if cfg.workspace_access != SandboxWorkspaceAccess::None && workspace_dir != agent_workspace_dir {
            let agent_mount_suffix = if cfg.workspace_access == SandboxWorkspaceAccess::ReadOnly {
                ":ro"
            } else {
                ""
            };
            args.push("-v".to_string());
            args.push(format!(
                "{}:{}{}",
                agent_workspace_dir.display(),
                SANDBOX_AGENT_WORKSPACE_MOUNT,
                agent_mount_suffix
            ));
        }

        // Port mappings
        args.push("-p".to_string());
        args.push(format!("127.0.0.1::{}", cfg.browser.cdp_port));

        if cfg.browser.enable_no_vnc && !cfg.browser.headless {
            args.push("-p".to_string());
            args.push(format!("127.0.0.1::{}", cfg.browser.no_vnc_port));
        }

        // Environment variables
        args.push("-e".to_string());
        args.push(format!(
            "CARAPACE_BROWSER_HEADLESS={}",
            if cfg.browser.headless { "1" } else { "0" }
        ));
        args.push("-e".to_string());
        args.push(format!(
            "CARAPACE_BROWSER_ENABLE_NOVNC={}",
            if cfg.browser.enable_no_vnc { "1" } else { "0" }
        ));
        args.push("-e".to_string());
        args.push(format!("CARAPACE_BROWSER_CDP_PORT={}", cfg.browser.cdp_port));
        args.push("-e".to_string());
        args.push(format!("CARAPACE_BROWSER_VNC_PORT={}", cfg.browser.vnc_port));
        args.push("-e".to_string());
        args.push(format!("CARAPACE_BROWSER_NOVNC_PORT={}", cfg.browser.no_vnc_port));

        // Image
        args.push(cfg.browser.image.clone());

        exec_docker(&args.iter().map(|s| s.as_str()).collect::<Vec<_>>(), false).await?;
        exec_docker(&["start", &container_name], false).await?;
    } else if !state.running {
        exec_docker(&["start", &container_name], false).await?;
    }

    // Get mapped ports
    let mapped_cdp = read_docker_port(&container_name, cfg.browser.cdp_port).await?;
    let mapped_cdp = match mapped_cdp {
        Some(p) => p,
        None => {
            return Err(format!(
                "Failed to resolve CDP port mapping for {}",
                container_name
            ));
        }
    };

    let mapped_no_vnc = if cfg.browser.enable_no_vnc && !cfg.browser.headless {
        read_docker_port(&container_name, cfg.browser.no_vnc_port).await?
    } else {
        None
    };

    let now = chrono::Utc::now().timestamp_millis();
    update_browser_registry(BrowserRegistryEntry {
        container_name: container_name.clone(),
        session_key: scope_key.to_string(),
        created_at_ms: now as u64,
        last_used_at_ms: now as u64,
        image: cfg.browser.image.clone(),
        cdp_port: mapped_cdp,
        no_vnc_port: mapped_no_vnc,
    })
    .await?;

    // Build browser context (bridge URL would be handled by browser module)
    let no_vnc_url = if mapped_no_vnc.is_some()
        && cfg.browser.enable_no_vnc
        && !cfg.browser.headless
    {
        Some(format!("http://127.0.0.1:{}/vnc.html?autoconnect=1&resize=remote", mapped_no_vnc.unwrap()))
    } else {
        None
    };

    Ok(Some(SandboxBrowserContext {
        bridge_url: format!("http://127.0.0.1:{}", mapped_cdp),
        no_vnc_url,
        container_name,
    }))
}

/// Check if a tool is allowed in sandbox
pub fn is_tool_allowed(policy: &SandboxToolPolicy, tool: &str) -> bool {
    // Check deny list first
    if policy.deny.iter().any(|d| d == tool) {
        return false;
    }

    // If allow list is empty, use default allow list
    if policy.allow.is_empty() {
        crate::sandbox::constants::DEFAULT_TOOL_ALLOW
            .iter()
            .any(|a| *a == tool)
    } else {
        policy.allow.iter().any(|a| a == tool)
    }
}
