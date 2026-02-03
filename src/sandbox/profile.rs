//! AppArmor profile generation for sandbox containers

use std::fs::{create_dir_all, remove_file, write};
use std::path::PathBuf;

use crate::sandbox::constants::resolve_sandbox_state_dir;

/// AppArmor profile name for carapace sandbox
pub const APPARMOR_SANDBOX_PROFILE_NAME: &str = "docker-carapace-sandbox";

/// AppArmor profile directory
pub const APPARMOR_PROFILES_DIR: &str = "/etc/carapace/apparmor-profiles";

/// Generate AppArmor profile content
pub fn generate_apparmor_profile() -> &'static str {
    r#"# AppArmor profile for Carapace sandbox containers
# This profile provides additional security hardening beyond seccomp

#include <tunables/global>

profile docker-carapace-sandbox flags=(attach_disconnected,mediate_deleted) {
  #include <abstractions/base>
  #include <abstractions/bash>
  #include <abstractions/consoles>
  #include <abstractions/nameservice>

  # Deny dangerous capabilities
  deny capability sys_admin,
  deny capability sys_module,
  deny capability sys_rawio,
  deny capability sys_time,
  deny capability sys_ptrace,
  deny capability sys_pacct,
  deny capability sys_boot,
  deny capability sys_nice,
  deny capability sys_resource,
  deny capability mknod,
  deny capability setuid,
  deny capability setgid,
  deny capability net_admin,
  deny capability net_raw,
  deny capability ipc_lock,
  deny capability ipc_owner,
  deny capability lease,
  deny capability audit_control,
  deny capability audit_write,
  deny capability setfcap,
  deny capability mac_override,
  deny capability mac_admin,

  # Allow basic file access
  / r,
  /** r,

  # Allow workspace access
  /workspace/** rwk,
  /agent/** rwk,
  /tmp/** rwk,
  /var/tmp/** rwk,
  /run/** rwk,

  # Allow execution of common binaries
  /bin/** rix,
  /sbin/** rix,
  /usr/bin/** rix,
  /usr/sbin/** rix,
  /usr/local/bin/** rix,
  /usr/local/sbin/** rix,

  # Deny access to sensitive kernel interfaces
  deny /proc/sys/** w,
  deny /proc/sysrq-trigger rw,
  deny /proc/kcore rw,
  deny /proc/kmem rw,
  deny /proc/kallsyms rw,
  deny /proc/timer_list rw,
  deny /proc/sched_debug rw,
  deny /proc/{*,**}/{cmdline,environ,maps,mem,root,fd,fdinfo,cwd,exe} r,
  deny /sys/** w,
  deny /sys/firmware/** rw,
  deny /sys/kernel/** rw,
  deny /sys/power/** rw,

  # Allow necessary /proc access
  /proc/ r,
  /proc/** r,
  /proc/[0-9]*/attr/current rw,
  /proc/[0-9]*/fd/ r,
  /proc/[0-9]*/task/[0-9]*/attr/current rw,

  # Allow necessary /sys access
  /sys/ r,
  /sys/devices/system/cpu/ r,
  /sys/devices/system/cpu/** r,

  # Deny access to device files
  deny /dev/mem rw,
  deny /dev/kmem rw,
  deny /dev/port rw,
  deny /dev/zero rw,
  deny /dev/full rw,
  /dev/random r,
  /dev/urandom r,

  # Allow basic device access
  /dev/null rw,
  /dev/zero rw,
  /dev/random r,
  /dev/urandom r,
  /dev/tty rw,
  /dev/console rw,
  /dev/pts/* rw,
  /dev/ptmx rw,

  # Deny network raw access (unless explicitly needed)
  deny network raw,
  deny network packet,

  # Allow basic networking
  network inet stream,
  network inet6 stream,
  network unix stream,
  network unix dgram,

  # Deny mounting
  deny mount,
  deny remount,
  deny umount,

  # Deny module loading
  deny /lib/modules/** w,
  deny /usr/lib/modules/** w,

  # Deny access to bootloader
  deny /boot/** w,
  deny /vmlinuz* rw,
  deny /initrd* rw,

  # Deny access to security-sensitive files
  deny /etc/shadow rw,
  deny /etc/gshadow rw,
  deny /etc/passwd w,
  deny /etc/group w,
  deny /etc/hosts w,
  deny /etc/resolv.conf w,

  # Allow reading standard config
  /etc/** r,

  # Deny ptrace (process tracing)
  deny ptrace,

  # Deny capability changes
  deny setcap,

  # Allow signals to/from same profile
  signal peer=docker-carapace-sandbox,

  # Deny dangerous signal sending
  deny signal (send) set=(kill,term,int,hup,stop,cont),
}
"#
}

/// Generate a minimal AppArmor profile for browser isolation
pub fn generate_browser_apparmor_profile() -> &'static str {
    r#"# AppArmor profile for Carapace sandbox browser containers
# Additional restrictions for browser isolation

#include <tunables/global>

profile docker-carapace-sandbox-browser flags=(attach_disconnected,mediate_deleted) {
  #include <abstractions/base>
  #include <abstractions/bash>
  #include <abstractions/consoles>
  #include <abstractions/nameservice>

  # Deny dangerous capabilities
  deny capability sys_admin,
  deny capability sys_module,
  deny capability sys_rawio,
  deny capability sys_time,
  deny capability sys_ptrace,
  deny capability sys_pacct,
  deny capability sys_boot,
  deny capability sys_nice,
  deny capability sys_resource,
  deny capability mknod,
  deny capability setuid,
  deny capability setgid,
  deny capability net_admin,
  deny capability net_raw,
  deny capability ipc_lock,
  deny capability ipc_owner,
  deny capability lease,
  deny capability audit_control,
  deny capability audit_write,
  deny capability setfcap,
  deny capability mac_override,
  deny capability mac_admin,

  # Allow basic file access
  / r,
  /** r,

  # Allow workspace access
  /workspace/** rwk,
  /agent/** rwk,
  /tmp/** rwk,
  /var/tmp/** rwk,
  /run/** rwk,

  # Allow execution of common binaries
  /bin/** rix,
  /sbin/** rix,
  /usr/bin/** rix,
  /usr/sbin/** rix,
  /usr/local/bin/** rix,
  /usr/local/sbin/** rix,

  # Allow browser binaries (if in standard locations)
  /opt/google/chrome/** rix,
  /usr/bin/google-chrome rix,
  /usr/bin/chromium rix,
  /usr/bin/chromium-browser rix,

  # Allow X11 access for browser
  /tmp/.X11-unix/** rw,
  /var/lib/dbus/-machine-id r,

  # Deny access to sensitive kernel interfaces
  deny /proc/sys/** w,
  deny /proc/sysrq-trigger rw,
  deny /proc/kcore rw,
  deny /proc/kmem rw,
  deny /proc/kallsyms rw,
  deny /proc/timer_list rw,
  deny /proc/sched_debug rw,
  deny /proc/{*,**}/{cmdline,environ,maps,mem,root,fd,fdinfo,cwd,exe} r,
  deny /sys/** w,
  deny /sys/firmware/** rw,
  deny /sys/kernel/** rw,
  deny /sys/power/** rw,

  # Allow necessary /proc access
  /proc/ r,
  /proc/** r,
  /proc/[0-9]*/attr/current rw,
  /proc/[0-9]*/fd/ r,
  /proc/[0-9]*/task/[0-9]*/attr/current rw,

  # Allow necessary /sys access
  /sys/ r,
  /sys/devices/system/cpu/ r,
  /sys/devices/system/cpu/** r,

  # Allow display access
  /dev/dri/** rw,
  /dev/tty rw,
  /dev/video* rw,

  # Deny access to device files
  deny /dev/mem rw,
  deny /dev/kmem rw,
  deny /dev/port rw,
  /dev/null rw,
  /dev/zero rw,
  /dev/random r,
  /dev/urandom r,

  # Deny network raw access
  deny network raw,
  deny network packet,

  # Allow networking for browser
  network inet stream,
  network inet6 stream,
  network unix stream,
  network unix dgram,

  # Allow DNS resolution
  /etc/resolv.conf r,

  # Deny mounting
  deny mount,
  deny remount,
  deny umount,

  # Deny module loading
  deny /lib/modules/** w,
  deny /usr/lib/modules/** w,

  # Deny access to bootloader
  deny /boot/** w,
  deny /vmlinuz* rw,
  deny /initrd* rw,

  # Deny access to security-sensitive files
  deny /etc/shadow rw,
  deny /etc/gshadow rw,
  deny /etc/passwd w,
  deny /etc/group w,
  deny /etc/hosts w,
  deny /etc/resolv.conf w,

  # Allow reading standard config
  /etc/** r,

  # Deny ptrace
  deny ptrace,

  # Deny capability changes
  deny setcap,

  # Allow signals to/from same profile
  signal peer=docker-carapace-sandbox-browser,

  # Deny dangerous signal sending
  deny signal (send) set=(kill,term,int,hup,stop,cont),

  # Deny dbus access
  deny dbus,
}
"#
}

/// Get the path where an AppArmor profile should be saved
pub fn get_apparmor_profile_path(name: &str) -> PathBuf {
    PathBuf::from(APPARMOR_PROFILES_DIR).join(format!("{}.profile", name))
}

/// Save AppArmor profile to disk
pub fn save_apparmor_profile(name: &str, profile: &str) -> Result<PathBuf, String> {
    let profile_path = get_apparmor_profile_path(name);

    // Create parent directory if it doesn't exist
    if let Some(parent) = profile_path.parent() {
        create_dir_all(parent).map_err(|e| format!("Failed to create profile dir: {}", e))?;
    }

    write(&profile_path, profile).map_err(|e| format!("Failed to write profile: {}", e))?;

    Ok(profile_path)
}

/// Load an AppArmor profile into the kernel
pub fn load_apparmor_profile(path: &PathBuf) -> Result<(), String> {
    let output = std::process::Command::new("apparmor_parser")
        .args(&["-r", "-W", path.to_str().unwrap_or("")])
        .output()
        .map_err(|e| format!("Failed to run apparmor_parser: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Failed to load profile: {}", stderr));
    }

    Ok(())
}

/// Unload an AppArmor profile
pub fn unload_apparmor_profile(name: &str) -> Result<(), String> {
    let output = std::process::Command::new("apparmor_parser")
        .args(&["-R", format!("docker-carapace-sandbox").as_str()])
        .output()
        .map_err(|e| format!("Failed to run apparmor_parser: {}", e))?;

    if !output.status.success() {
        // Ignore errors when profile doesn't exist
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !stderr.contains("does not exist") {
            return Err(format!("Failed to unload profile: {}", stderr));
        }
    }

    Ok(())
}

/// Remove an AppArmor profile file
pub fn remove_apparmor_profile(name: &str) -> Result<(), String> {
    let profile_path = get_apparmor_profile_path(name);

    if profile_path.exists() {
        remove_file(&profile_path).map_err(|e| format!("Failed to remove profile: {}", e))?;
    }

    Ok(())
}

/// Install the sandbox AppArmor profile
pub fn install_sandbox_profile() -> Result<PathBuf, String> {
    let profile = generate_apparmor_profile();
    let path = save_apparmor_profile(APPARMOR_SANDBOX_PROFILE_NAME, &profile)?;

    // Try to load the profile
    if let Err(e) = load_apparmor_profile(&path) {
        tracing::warn!("Failed to load AppArmor profile (may need root): {}", e);
    }

    Ok(path)
}

/// Install the browser sandbox AppArmor profile
pub fn install_browser_profile() -> Result<PathBuf, String> {
    let profile = generate_browser_apparmor_profile();
    let path = save_apparmor_profile("docker-carapace-sandbox-browser", &profile)?;

    // Try to load the profile
    if let Err(e) = load_apparmor_profile(&path) {
        tracing::warn!("Failed to load browser AppArmor profile (may need root): {}", e);
    }

    Ok(path)
}
