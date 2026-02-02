//! CLI Install Hooks
//!
//! Provides commands for installing/uninstalling tinyrobot as a system service:
//! - Linux: systemd user service
//! - macOS: LaunchAgent
//! - Windows: Windows Service (or registry Run key for user-level)

use crate::cli::{
    get_config_dir, print_error, print_info, print_section, print_success, print_warning,
};
use colored::Colorize;
use std::path::PathBuf;

/// Install status information
#[derive(Debug, Clone)]
pub struct InstallStatus {
    /// Whether the service is installed
    pub installed: bool,
    /// Whether the service is currently running
    pub running: bool,
    /// Service file path
    pub service_path: Option<PathBuf>,
    /// Autostart enabled
    pub autostart: bool,
    /// Platform-specific details
    pub platform_details: String,
}

/// Get current installation status
pub async fn get_status() -> InstallStatus {
    #[cfg(target_os = "linux")]
    return get_linux_status().await;

    #[cfg(target_os = "macos")]
    return get_macos_status().await;

    #[cfg(target_os = "windows")]
    return get_windows_status().await;

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    return InstallStatus {
        installed: false,
        running: false,
        service_path: None,
        autostart: false,
        platform_details: "Unsupported platform".to_string(),
    };
}

/// Install Tinyrobot as a system service
pub async fn install() -> Result<(), Box<dyn std::error::Error>> {
    print_section("Installing tinyrobot Service");

    // Check current status first
    let status = get_status().await;
    if status.installed {
        print_warning("tinyrobot is already installed");
        print_info(format!(
            "Service path: {}",
            status.service_path.as_ref().unwrap().display()
        ));
        println!();
        println!(
            "Use {} to reinstall or {} to remove",
            "tinyrobot install --force".cyan(),
            "tinyrobot uninstall".cyan()
        );
        return Ok(());
    }

    #[cfg(target_os = "linux")]
    return install_linux().await;

    #[cfg(target_os = "macos")]
    return install_macos().await;

    #[cfg(target_os = "windows")]
    return install_windows().await;

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        print_error("Unsupported platform for service installation");
        Err("Unsupported platform".into())
    }
}

/// Uninstall Tinyrobot service
pub async fn uninstall() -> Result<(), Box<dyn std::error::Error>> {
    print_section("Uninstalling tinyrobot Service");

    #[cfg(target_os = "linux")]
    return uninstall_linux().await;

    #[cfg(target_os = "macos")]
    return uninstall_macos().await;

    #[cfg(target_os = "windows")]
    return uninstall_windows().await;

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        print_error("Unsupported platform for service uninstallation");
        Err("Unsupported platform".into())
    }
}

/// Display installation status
pub async fn show_status() {
    print_section("tinyrobot Installation Status");

    let status = get_status().await;

    println!(
        "{:<20} {}",
        "Installed:",
        if status.installed {
            "✓ Yes".green()
        } else {
            "✗ No".red()
        }
    );
    println!(
        "{:<20} {}",
        "Running:",
        if status.running {
            "✓ Yes".green()
        } else {
            "✗ No".red()
        }
    );
    println!(
        "{:<20} {}",
        "Autostart:",
        if status.autostart {
            "✓ Enabled".green()
        } else {
            "✗ Disabled".red()
        }
    );

    if let Some(path) = status.service_path {
        println!(
            "{:<20} {}",
            "Service path:",
            path.display().to_string().dimmed()
        );
    }

    if !status.platform_details.is_empty() {
        println!("{:<20} {}", "Details:", status.platform_details.dimmed());
    }
}

// Linux implementation

#[cfg(target_os = "linux")]
async fn get_linux_status() -> InstallStatus {
    let service_name = "tinyrobot.service";
    let user_service_dir = dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("systemd/user");
    let service_path = user_service_dir.join(service_name);

    let installed = service_path.exists();

    // Check if running
    let running = if installed {
        std::process::Command::new("systemctl")
            .args(["--user", "is-active", "--quiet", "tinyrobot"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    } else {
        false
    };

    // Check autostart
    let autostart = if installed {
        std::process::Command::new("systemctl")
            .args(["--user", "is-enabled", "--quiet", "tinyrobot"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    } else {
        false
    };

    InstallStatus {
        installed,
        running,
        service_path: if installed { Some(service_path) } else { None },
        autostart,
        platform_details: "systemd user service".to_string(),
    }
}

#[cfg(target_os = "linux")]
async fn install_linux() -> Result<(), Box<dyn std::error::Error>> {
    // Check if systemd is available
    if !std::process::Command::new("systemctl")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        print_error("systemd is not available on this system");
        return Err("systemd not found".into());
    }

    // Get paths
    let user_service_dir = dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("systemd/user");
    let service_path = user_service_dir.join("tinyrobot.service");

    // Create directory if needed
    std::fs::create_dir_all(&user_service_dir)?;

    // Get executable path
    let exe_path = std::env::current_exe()?;

    // Create service file
    let service_content = format!(
        r#"[Unit]
Description=tinyrobot AI Assistant
After=network.target

[Service]
Type=simple
ExecStart={} server
Restart=on-failure
RestartSec=5
Environment=RUST_LOG=info

[Install]
WantedBy=default.target
"#,
        exe_path.display()
    );

    std::fs::write(&service_path, service_content)?;
    print_success(format!(
        "Created service file at {}",
        service_path.display()
    ));

    // Reload systemd
    let _ = std::process::Command::new("systemctl")
        .args(["--user", "daemon-reload"])
        .output();

    // Enable service
    let enable_result = std::process::Command::new("systemctl")
        .args(["--user", "enable", "tinyrobot"])
        .output()?;

    if enable_result.status.success() {
        print_success("Enabled tinyrobot service");
    } else {
        print_warning("Could not enable service automatically");
    }

    println!();
    print_success("tinyrobot installed successfully!");
    println!();
    println!("To start the service now, run:");
    println!("  {}", "tinyrobot install --start".cyan());
    println!();
    println!("Or manually:");
    println!("  {}", "systemctl --user start tinyrobot".cyan());

    Ok(())
}

#[cfg(target_os = "linux")]
async fn uninstall_linux() -> Result<(), Box<dyn std::error::Error>> {
    let user_service_dir = dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("systemd/user");
    let service_path = user_service_dir.join("tinyrobot.service");

    if !service_path.exists() {
        print_warning("tinyrobot service is not installed");
        return Ok(());
    }

    // Stop service if running
    print_info("Stopping tinyrobot service...");
    let _ = std::process::Command::new("systemctl")
        .args(["--user", "stop", "tinyrobot"])
        .output();

    // Disable service
    print_info("Disabling tinyrobot service...");
    let _ = std::process::Command::new("systemctl")
        .args(["--user", "disable", "tinyrobot"])
        .output();

    // Remove service file
    std::fs::remove_file(&service_path)?;
    print_success(format!(
        "Removed service file at {}",
        service_path.display()
    ));

    // Reload systemd
    let _ = std::process::Command::new("systemctl")
        .args(["--user", "daemon-reload"])
        .output();

    print_success("tinyrobot uninstalled successfully");

    Ok(())
}

// macOS implementation

#[cfg(target_os = "macos")]
async fn get_macos_status() -> InstallStatus {
    let plist_name = "com.tinyrobot.agent.plist";
    let launch_agents_dir = dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Library/LaunchAgents");
    let plist_path = launch_agents_dir.join(plist_name);

    let installed = plist_path.exists();

    // Check if running
    let running = if installed {
        std::process::Command::new("launchctl")
            .args(["list", "com.tinyrobot.agent"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    } else {
        false
    };

    // Check if loaded (autostart)
    let autostart = running; // Simplified - if running, it's loaded

    InstallStatus {
        installed,
        running,
        service_path: if installed { Some(plist_path) } else { None },
        autostart,
        platform_details: "LaunchAgent".to_string(),
    }
}

#[cfg(target_os = "macos")]
async fn install_macos() -> Result<(), Box<dyn std::error::Error>> {
    let launch_agents_dir = dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Library/LaunchAgents");
    let plist_path = launch_agents_dir.join("com.tinyrobot.agent.plist");

    // Create directory if needed
    std::fs::create_dir_all(&launch_agents_dir)?;

    // Get executable path
    let exe_path = std::env::current_exe()?;

    // Create plist file
    let plist_content = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.tinyrobot.agent</string>
    <key>ProgramArguments</key>
    <array>
        <string>{}</string>
        <string>server</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <true/>
    <key>StandardOutPath</key>
    <string>{}/Library/Logs/tinyrobot.log</string>
    <key>StandardErrorPath</key>
    <string>{}/Library/Logs/tinyrobot.error.log</string>
</dict>
</plist>
"#,
        exe_path.display(),
        dirs::home_dir().unwrap_or_default().display(),
        dirs::home_dir().unwrap_or_default().display()
    );

    std::fs::write(&plist_path, plist_content)?;
    print_success(format!(
        "Created LaunchAgent plist at {}",
        plist_path.display()
    ));

    // Create logs directory
    let logs_dir = dirs::home_dir().unwrap_or_default().join("Library/Logs");
    let _ = std::fs::create_dir_all(&logs_dir);

    println!();
    print_success("tinyrobot installed successfully!");
    println!();
    println!("To load and start the service now, run:");
    println!("  {}", "tinyrobot install --start".cyan());
    println!();
    println!("Or manually:");
    println!(
        "  {}",
        "launchctl load ~/Library/LaunchAgents/com.tinyrobot.agent.plist".cyan()
    );

    Ok(())
}

#[cfg(target_os = "macos")]
async fn uninstall_macos() -> Result<(), Box<dyn std::error::Error>> {
    let plist_path = dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Library/LaunchAgents/com.tinyrobot.agent.plist");

    if !plist_path.exists() {
        print_warning("tinyrobot LaunchAgent is not installed");
        return Ok(());
    }

    // Unload service
    print_info("Unloading tinyrobot service...");
    let _ = std::process::Command::new("launchctl")
        .args(["unload", plist_path.to_str().unwrap_or("")])
        .output();

    // Remove plist file
    std::fs::remove_file(&plist_path)?;
    print_success(format!(
        "Removed LaunchAgent plist at {}",
        plist_path.display()
    ));

    print_success("tinyrobot uninstalled successfully");

    Ok(())
}

// Windows implementation

#[cfg(target_os = "windows")]
async fn get_windows_status() -> InstallStatus {
    // Check registry for Run key
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    let output = std::process::Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            "/v",
            "tinyrobot",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    let installed = match output {
        Ok(o) => o.status.success(),
        Err(_) => false,
    };

    // Check if process is running
    let running = if installed {
        std::process::Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq tinyrobot.exe"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).contains("tinyrobot.exe"))
            .unwrap_or(false)
    } else {
        false
    };

    InstallStatus {
        installed,
        running,
        service_path: None,
        autostart: installed,
        platform_details: "Registry Run key".to_string(),
    }
}

#[cfg(target_os = "windows")]
async fn install_windows() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    let exe_path = std::env::current_exe()?;
    let exe_str = format!("{} server", exe_path.display());

    let output = std::process::Command::new("reg")
        .args([
            "add",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            "/v",
            "tinyrobot",
            "/t",
            "REG_SZ",
            "/d",
            &exe_str,
            "/f",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;

    if output.status.success() {
        print_success("Added tinyrobot to startup registry");
        println!();
        print_success("tinyrobot installed successfully!");
        println!();
        println!("The application will start automatically on next login.");
        println!();
        println!("To start now, run:");
        println!("  {}", "tinyrobot server".cyan());
    } else {
        print_error("Failed to add to registry");
        return Err("Registry modification failed".into());
    }

    Ok(())
}

#[cfg(target_os = "windows")]
async fn uninstall_windows() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    // Remove from registry
    let output = std::process::Command::new("reg")
        .args([
            "delete",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            "/v",
            "tinyrobot",
            "/f",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;

    if output.status.success() {
        print_success("Removed tinyrobot from startup registry");
    } else {
        print_warning("tinyrobot was not in the startup registry");
    }

    // Kill running process
    let _ = std::process::Command::new("taskkill")
        .args(["/F", "/IM", "tinyrobot.exe"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    print_success("tinyrobot uninstalled successfully");

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_install_status_display() {
        let status = InstallStatus {
            installed: true,
            running: false,
            service_path: Some(PathBuf::from("/test/path")),
            autostart: true,
            platform_details: "Test".to_string(),
        };

        assert!(status.installed);
        assert!(!status.running);
        assert!(status.autostart);
    }
}
