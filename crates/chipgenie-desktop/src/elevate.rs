#![forbid(unsafe_code)]
//! On-demand privilege elevation for Linux USB device nodes.
//!
//! Instead of running the entire GUI (or AppImage FUSE mount) as root, the
//! desktop app invokes `pkexec /usr/bin/setfacl -m u:<uid>:rw <node>` when
//! opening a USB device node returns `PermissionDenied` (EACCES / error 13).
//! Because `setfacl` is a system binary, this works reliably even inside a
//! user-owned AppImage FUSE mount and on Wayland sessions.

#[cfg(target_os = "linux")]
use std::os::unix::fs::FileTypeExt;
use std::path::{Component, Path, PathBuf};
#[cfg(target_os = "linux")]
use std::process::Command;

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
        return Err(format!("USB device node path is not absolute: {}", path.display()));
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

/// Request temporary read/write ACL access on `node` for the current user via
/// `pkexec setfacl`.
#[cfg(target_os = "linux")]
pub fn grant_usb_device_access(node: &Path) -> Result<(), String> {
    validate_device_node_path(node)?;

    let meta = std::fs::symlink_metadata(node).map_err(|err| {
        format!(
            "failed to inspect USB device node {}: {err}",
            node.display()
        )
    })?;
    if !meta.file_type().is_char_device() {
        return Err(format!(
            "refusing to change ACL on non-character device: {}",
            node.display()
        ));
    }

    let status_text = std::fs::read_to_string("/proc/self/status")
        .map_err(|err| format!("failed to read /proc/self/status: {err}"))?;
    let uid = parse_real_uid(&status_text)
        .ok_or_else(|| "failed to determine current user ID from /proc/self/status".to_string())?;
    if uid == 0 {
        return Err(format!(
            "already running as root but permission was denied for {}",
            node.display()
        ));
    }

    let pkexec = find_system_tool(&["/usr/bin/pkexec", "/bin/pkexec"], "pkexec").ok_or_else(|| {
        format!(
            "permission denied for {} (error 13). Install polkit (pkexec) or add a udev rule, or run with sudo.",
            node.display()
        )
    })?;
    let setfacl =
        find_system_tool(&["/usr/bin/setfacl", "/bin/setfacl"], "setfacl").ok_or_else(|| {
            format!(
                "permission denied for {} (error 13). Install acl (setfacl) or add a udev rule, or run with sudo.",
                node.display()
            )
        })?;

    let acl_spec = format!("u:{uid}:rw");
    let output = Command::new(&pkexec)
        .arg(&setfacl)
        .arg("-m")
        .arg(&acl_spec)
        .arg(node)
        .output()
        .map_err(|err| format!("failed to run pkexec: {err}"))?;

    if output.status.success() {
        return Ok(());
    }

    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    match output.status.code() {
        Some(126) => Err(format!(
            "Authorization cancelled while granting access to {}.",
            node.display()
        )),
        Some(code) => {
            if stderr.is_empty() {
                Err(format!(
                    "Failed to grant access to {} (pkexec exited with status {code}).",
                    node.display()
                ))
            } else {
                Err(format!(
                    "Failed to grant access to {} (pkexec status {code}): {stderr}",
                    node.display()
                ))
            }
        }
        None => Err(format!(
            "pkexec terminated by signal while granting access to {}.",
            node.display()
        )),
    }
}

#[cfg(not(target_os = "linux"))]
pub fn grant_usb_device_access(_node: &Path) -> Result<(), String> {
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
}
