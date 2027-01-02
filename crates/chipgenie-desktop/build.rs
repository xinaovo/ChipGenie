#![forbid(unsafe_code)]
//! Capture build metadata (commit, target, profile, rustc version) at compile time.

use std::path::Path;
use std::process::Command;

fn run_capture(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn git_commit() -> String {
    let Some(hash) = run_capture("git", &["rev-parse", "--short", "HEAD"]) else {
        return "unknown".to_string();
    };
    let dirty = run_capture("git", &["status", "--porcelain", "--untracked-files=no"])
        .is_some_and(|out| !out.is_empty());
    if dirty {
        format!("{hash}-dirty")
    } else {
        hash
    }
}

fn main() {
    for rel in ["../../.git/HEAD", "../../.git/index"] {
        if Path::new(rel).exists() {
            println!("cargo:rerun-if-changed={rel}");
        }
    }

    let commit = git_commit();
    let target = std::env::var("TARGET").unwrap_or_else(|_| "unknown".to_string());
    let profile = std::env::var("PROFILE").unwrap_or_else(|_| "unknown".to_string());
    let rustc_bin = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let rustc = run_capture(&rustc_bin, &["--version"]).unwrap_or_else(|| "unknown".to_string());

    println!("cargo:rustc-env=CHIPGENIE_BUILD_COMMIT={commit}");
    println!("cargo:rustc-env=CHIPGENIE_BUILD_TARGET={target}");
    println!("cargo:rustc-env=CHIPGENIE_BUILD_PROFILE={profile}");
    println!("cargo:rustc-env=CHIPGENIE_RUSTC_VERSION={rustc}");
}
