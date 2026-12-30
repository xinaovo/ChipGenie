#![forbid(unsafe_code)]
//! One-time privilege elevation for Linux USB mass-storage device nodes.
//!
//! Instead of running the entire GUI (or AppImage FUSE mount) as root or
//! prompting on every flash drive click, the desktop app runs one `pkexec`
//! command when opening a USB device returns `PermissionDenied` (error 13):
//!
//! 1. Installs `/etc/udev/rules.d/70-chipgenie.rules` (`TAG+="uaccess"` for USB
//!    mass-storage devices) and reloads/triggers udev so future plug-ins and
//!    sessions work without prompting.
//! 2. Applies `setfacl -m u:<uid>:rw` to all currently connected mass-storage
//!    device nodes so every plugged-in drive works immediately with no race.
//!
//! Because only system binaries are executed via `pkexec`, this works reliably
//! even from inside a user-owned AppImage FUSE mount and on Wayland sessions.

#[cfg(target_os = "linux")]
use std::os::unix::fs::FileTypeExt;
use std::path::{Component, Path, PathBuf};
#[cfg(target_os = "linux")]
use std::process::Command;

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const UDEV_RULE_PATH: &str = "/etc/udev/rules.d/70-chipgenie.rules";
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const UDEV_RULE_CONTENT: &str = include_str!("../../../packaging/linux/70-chipgenie.rules");

#[cfg(target_os = "linux")]
const ELEVATE_SCRIPT: &str = r#"set -e
uid="$1"
write_rule="$2"
shift 2
if [ "$write_rule" = "1" ] && [ -d /etc/udev/rules.d ]; then
    cat > /etc/udev/rules.d/70-chipgenie.rules <<'EOF'
# ChipGenie: allow the active local session user access to USB mass-storage devices
ACTION=="remove", GOTO="chipgenie_end"
SUBSYSTEM!="usb", GOTO="chipgenie_end"
ENV{DEVTYPE}!="usb_device", GOTO="chipgenie_end"
ATTR{bDeviceClass}=="08", TAG+="uaccess", GOTO="chipgenie_end"
ENV{ID_USB_INTERFACES}=="", IMPORT{builtin}="usb_id"
ENV{ID_USB_INTERFACES}=="*:08????:*", TAG+="uaccess"
LABEL="chipgenie_end"
EOF
    chmod 644 /etc/udev/rules.d/70-chipgenie.rules
    if command -v udevadm >/dev/null 2>&1; then
        udevadm control --reload-rules || true
        udevadm trigger --subsystem-match=usb --property-match=DEVTYPE=usb_device --action=change || true
    fi
fi
if command -v setfacl >/dev/null 2>&1; then
    for node in "$@"; do
        if [ -c "$node" ]; then
            setfacl -m "u:${uid}:rw" "$node"
        fi
    done
fi
"#;

/// Parse the real UID from the contents of `/proc/self/status`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn parse_real_uid(proc_status: &str) -> Option<u32> {
    for line in proc_status.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            return rest.split_whitespace().next()?.parse::<u32>().ok();
        }
    }
    None
}

/// Validate that `path` is a safe absolute path under `/dev/` without parent
/// directory traversal.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn validate_device_node_path(path: &Path) -> Result<(), String> {
    if !path.is_absolute() {
        return Err(format!(
            "USB device node path is not absolute: {}",
            path.display()
        ));
    }
    if !path.starts_with("/dev") {
        return Err(format!(
            "refusing to change ACL on path outside /dev: {}",
            path.display()
        ));
    }
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(format!(
            "refusing to change ACL on path containing '..': {}",
            path.display()
        ));
    }
    Ok(())
}

/// Find the first existing executable path from `candidates`, or look up `name`
/// on `PATH`.
#[cfg(target_os = "linux")]
fn find_system_tool(candidates: &[&str], name: &str) -> Option<PathBuf> {
    for candidate in candidates {
        let p = Path::new(candidate);
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let p = dir.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Authenticate once via `pkexec` to install the ChipGenie udev `uaccess` rule
/// (for future plug-ins and sessions) and grant immediate `rw` ACL access to
/// all specified USB mass-storage device nodes.
#[cfg(target_os = "linux")]
pub fn grant_usb_access_once(nodes: &[PathBuf]) -> Result<(), String> {
    let mut validated = Vec::with_capacity(nodes.len());
    for node in nodes {
        validate_device_node_path(node)?;
        let meta = match std::fs::symlink_metadata(node) {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        if !meta.file_type().is_char_device() {
            continue;
        }
        if !validated.contains(node) {
            validated.push(node.clone());
        }
    }

    let status_text = std::fs::read_to_string("/proc/self/status")
        .map_err(|err| format!("failed to read /proc/self/status: {err}"))?;
    let uid = parse_real_uid(&status_text)
        .ok_or_else(|| "failed to determine current user ID from /proc/self/status".to_string())?;
    if uid == 0 {
        return Err(
            "already running as root but permission was denied for the USB device node."
                .to_string(),
        );
    }

    let pkexec = find_system_tool(&["/usr/bin/pkexec", "/bin/pkexec"], "pkexec").ok_or_else(|| {
        "Permission denied (error 13). Install polkit (pkexec), install 70-chipgenie.rules into /etc/udev/rules.d/, or run with sudo."
            .to_string()
    })?;
    let sh = find_system_tool(&["/bin/sh", "/usr/bin/sh"], "sh")
        .ok_or_else(|| "System shell /bin/sh not found.".to_string())?;

    let rule_up_to_date = std::fs::read_to_string(UDEV_RULE_PATH)
        .map(|existing| existing == UDEV_RULE_CONTENT)
        .unwrap_or(false);
    let write_rule = if rule_up_to_date { "0" } else { "1" };

    let mut cmd = Command::new(&pkexec);
    cmd.arg(&sh)
        .arg("-c")
        .arg(ELEVATE_SCRIPT)
        .arg("chipgenie-elevate")
        .arg(uid.to_string())
        .arg(write_rule);
    for node in &validated {
        cmd.arg(node);
    }

    let output = cmd
        .output()
        .map_err(|err| format!("failed to run pkexec: {err}"))?;

    if output.status.success() {
        return Ok(());
    }

    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    match output.status.code() {
        Some(126) => Err("Authorization cancelled.".to_string()),
        Some(code) => {
            if stderr.is_empty() {
                Err(format!(
                    "Failed to grant USB access (pkexec exited with status {code})."
                ))
            } else {
                Err(format!(
                    "Failed to grant USB access (pkexec status {code}): {stderr}"
                ))
            }
        }
        None => Err("pkexec terminated by signal while granting USB access.".to_string()),
    }
}

#[cfg(not(target_os = "linux"))]
pub fn grant_usb_access_once(_nodes: &[PathBuf]) -> Result<(), String> {
    Err("Automatic USB privilege elevation is only implemented on Linux.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_uid_from_proc_status() {
        let sample = "Name:\tchipgenie\nUid:\t1000\t1000\t1000\t1000\nGid:\t1000\t1000\t1000\t1000\n";
        assert_eq!(parse_real_uid(sample), Some(1000));
        assert_eq!(parse_real_uid("Name:\ttest\n"), None);
    }

    #[test]
    fn validates_device_node_paths() {
        assert!(validate_device_node_path(Path::new("/dev/bus/usb/001/017")).is_ok());
        assert!(validate_device_node_path(Path::new("/dev/vboxusb/001/017")).is_ok());
        assert!(validate_device_node_path(Path::new("dev/bus/usb/001/017")).is_err());
        assert!(validate_device_node_path(Path::new("/tmp/fake")).is_err());
        assert!(validate_device_node_path(Path::new("/dev/bus/../../etc/passwd")).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn embedded_script_matches_udev_rule_file() {
        assert!(ELEVATE_SCRIPT.contains(UDEV_RULE_CONTENT.trim()));
        assert!(UDEV_RULE_CONTENT.contains("IMPORT{builtin}=\"usb_id\""));
        assert!(UDEV_RULE_CONTENT.contains("*:08????:*"));
        assert!(UDEV_RULE_CONTENT.contains("TAG+=\"uaccess\""));
    }
}
