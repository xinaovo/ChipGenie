#![forbid(unsafe_code)]
//! Launch-time privilege elevation on Linux using `pkexec`.
//!
//! When started as a non-root user on Linux, `chipgenie-desktop` re-launches
//! itself via `pkexec` with display/session environment variables preserved so
//! all USB device nodes can be opened without relying on udev rules or
//! `setfacl`.

use std::path::Path;
#[cfg(target_os = "linux")]
use std::path::PathBuf;
#[cfg(target_os = "linux")]
use std::process::Command;

/// Environment variables forwarded through `pkexec` so the GUI can connect to
/// the caller's Wayland/X11 session.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const FORWARDED_ENV_VARS: &[&str] = &[
    "DISPLAY",
    "XAUTHORITY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
    "XDG_SESSION_TYPE",
    "LANG",
    "LC_ALL",
    "LC_MESSAGES",
    "CHIPGENIE_CONFIG_DIR",
    "APPIMAGE",
];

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

/// Build the `VAR=VALUE` list to pass to `env` inside `pkexec`, including
/// `$HOME/.Xauthority` fallback when `XAUTHORITY` is unset.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn collect_env_assignments<F>(mut get_var: F, is_appimage: bool) -> Vec<String>
where
    F: FnMut(&str) -> Option<String>,
{
    let mut vars = vec![
        "CHIPGENIE_ELEVATE_ATTEMPTED=1".to_string(),
        "NO_AT_BRIDGE=1".to_string(),
    ];
    let mut has_xauthority = false;
    let mut has_config_dir = false;
    for name in FORWARDED_ENV_VARS {
        if let Some(val) = get_var(name) {
            if !val.is_empty() {
                if *name == "XAUTHORITY" {
                    has_xauthority = true;
                } else if *name == "CHIPGENIE_CONFIG_DIR" {
                    has_config_dir = true;
                }
                vars.push(format!("{name}={val}"));
            }
        }
    }
    if !has_config_dir {
        if let Some(xdg) = get_var("XDG_CONFIG_HOME").filter(|s| !s.is_empty()) {
            vars.push(format!("CHIPGENIE_CONFIG_DIR={xdg}/chipgenie"));
        } else if let Some(home) = get_var("HOME").filter(|s| !s.is_empty()) {
            vars.push(format!("CHIPGENIE_CONFIG_DIR={home}/.config/chipgenie"));
        }
    }
    if !has_xauthority {
        if let Some(home) = get_var("HOME") {
            let xauth = Path::new(&home).join(".Xauthority");
            if xauth.is_file() {
                vars.push(format!("XAUTHORITY={}", xauth.display()));
            }
        }
    }
    if is_appimage {
        vars.push("APPIMAGE_EXTRACT_AND_RUN=1".to_string());
    }
    vars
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

/// Re-launch the current desktop binary (or AppImage) as root via `pkexec` if
/// running as a non-root user on Linux.
///
/// Returns `Ok(Some(exit_code))` if `pkexec` was executed (the caller should
/// exit with that code), or `Ok(None)` if elevation was skipped because we are
/// already root, disabled, or `pkexec` is unavailable.
#[cfg(target_os = "linux")]
pub fn reexec_as_root_if_needed(no_elevate_flag: bool) -> Result<Option<i32>, String> {
    if no_elevate_flag
        || std::env::var("CHIPGENIE_NO_ELEVATE").as_deref() == Ok("1")
        || std::env::var("CHIPGENIE_ELEVATE_ATTEMPTED").as_deref() == Ok("1")
    {
        return Ok(None);
    }

    let status_text = std::fs::read_to_string("/proc/self/status")
        .map_err(|err| format!("failed to read /proc/self/status: {err}"))?;
    let uid = parse_real_uid(&status_text)
        .ok_or_else(|| "failed to determine current user ID from /proc/self/status".to_string())?;
    if uid == 0 {
        return Ok(None);
    }

    let Some(pkexec) = find_system_tool(&["/usr/bin/pkexec", "/bin/pkexec"], "pkexec") else {
        eprintln!("chipgenie-desktop: pkexec not found; continuing without root elevation");
        return Ok(None);
    };
    let Some(env_bin) = find_system_tool(&["/usr/bin/env", "/bin/env"], "env") else {
        return Err("System binary 'env' not found.".to_string());
    };

    let appimage_path = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| p.is_file());
    let is_appimage = appimage_path.is_some();
    let target = match appimage_path {
        Some(p) => p,
        None => std::env::current_exe()
            .map_err(|err| format!("failed to locate current executable: {err}"))?,
    };

    let env_vars = collect_env_assignments(|name| std::env::var(name).ok(), is_appimage);
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();

    let mut cmd = Command::new(pkexec);
    cmd.arg(env_bin);
    for var in env_vars {
        cmd.arg(var);
    }
    cmd.arg(target);
    cmd.args(args);

    let status = cmd
        .status()
        .map_err(|err| format!("failed to launch pkexec: {err}"))?;
    Ok(Some(status.code().unwrap_or(1)))
}

#[cfg(not(target_os = "linux"))]
pub fn reexec_as_root_if_needed(_no_elevate_flag: bool) -> Result<Option<i32>, String> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn parses_real_uid_from_proc_status() {
        let sample = "Name:\tchipgenie\nUid:\t1000\t1000\t1000\t1000\nGid:\t1000\t1000\t1000\t1000\n";
        assert_eq!(parse_real_uid(sample), Some(1000));
        assert_eq!(parse_real_uid("Name:\ttest\n"), None);
    }

    #[test]
    fn forwards_display_vars_and_appimage_flag() {
        let mut map = HashMap::new();
        map.insert("DISPLAY", ":0");
        map.insert("WAYLAND_DISPLAY", "wayland-0");
        map.insert("XDG_RUNTIME_DIR", "/run/user/1000");
        map.insert("SECRET_TOKEN", "should-not-forward");

        let vars = collect_env_assignments(|k| map.get(k).map(|v| (*v).to_string()), true);
        let has = |expected: &str| vars.iter().any(|v| v == expected);
        assert!(has("CHIPGENIE_ELEVATE_ATTEMPTED=1"));
        assert!(has("DISPLAY=:0"));
        assert!(has("WAYLAND_DISPLAY=wayland-0"));
        assert!(has("XDG_RUNTIME_DIR=/run/user/1000"));
        assert!(has("APPIMAGE_EXTRACT_AND_RUN=1"));
        assert!(!vars.iter().any(|v| v.starts_with("SECRET_TOKEN=")));
    }
}
