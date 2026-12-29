#![forbid(unsafe_code)]
//! `chipgenie` command-line interface.

use std::path::{Path, PathBuf};

use chipgenie_core::{
    decode_db_report, decode_db_to_json, list_to_json, render_decode_db_text, render_list_text,
    render_report_text, report_to_json, Database, UsbDeviceSummary, VendorFamily,
    VendorProbeSelection,
};
use chipgenie_nusb::{list_devices, parse_usbfs_bus_addr, probe_device_info, summarize_device};
use clap::{Parser, Subcommand};
use nusb::DeviceInfo;

#[derive(Debug, Parser)]
#[command(
    name = "chipgenie",
    version,
    about = "Identify USB flash drives and their controllers/flash chips"
)]
struct Cli {
    /// Open this Linux usbfs-compatible character device instead of
    /// /dev/bus/usb (hidden testing helper).
    #[cfg(unix)]
    #[arg(
        long = "linux-usbfs-node",
        global = true,
        hide = true,
        value_name = "PATH"
    )]
    linux_usbfs_node: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// List connected USB devices.
    List {
        /// Output as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Inspect a USB mass-storage device.
    Info {
        /// Select a device by hex vendor:product ID (case-insensitive).
        #[arg(long, value_name = "VID:PID")]
        device: Option<String>,
        /// Path to chips.toml database (defaults to ./chips.toml,
        /// next to the executable, data/chips.toml, or the embedded database
        /// when built with the `embedded-db` feature).
        #[arg(long, value_name = "PATH")]
        db: Option<PathBuf>,
        /// Output one JSON object.
        #[arg(long)]
        json: bool,
        /// Skip vendor-specific probe commands (database/descriptor info only).
        #[arg(long = "no-vendor-probe")]
        no_vendor_probe: bool,
        /// Vendor probe to run: auto, alcor, phison, chipsbank, smi, ite,
        /// innostor, skymedi, sss, micov, silicon-go, icreate, firstchip,
        /// is918, netac, asolid, hy6919, or none.
        #[arg(long = "probe-vendor", value_name = "VENDOR", default_value = "auto")]
        probe_vendor: String,
    },
    /// Validate and parse a ChipGenie TOML database.
    #[command(name = "decode-db")]
    DecodeDb {
        /// Path to chips.toml.
        path: PathBuf,
        /// Output as JSON.
        #[arg(long)]
        json: bool,
        /// Look up a flash ID (hex) in the flash table.
        #[arg(long = "flash-id", value_name = "HEX")]
        flash_id: Option<String>,
    },
}

fn main() {
    if let Err(err) = run() {
        eprintln!("chipgenie: error: {err}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let cli = Cli::parse();
    #[cfg(unix)]
    let linux_usbfs_node = cli.linux_usbfs_node.clone();
    #[cfg(not(unix))]
    let linux_usbfs_node: Option<PathBuf> = None;

    match cli.command {
        Command::List { json } => cmd_list(json),
        Command::Info {
            device,
            db,
            json,
            no_vendor_probe,
            probe_vendor,
        } => cmd_info(
            device.as_deref(),
            db.as_deref(),
            json,
            no_vendor_probe,
            &probe_vendor,
            linux_usbfs_node.as_deref(),
        ),
        Command::DecodeDb {
            path,
            json,
            flash_id,
        } => cmd_decode_db(&path, json, flash_id.as_deref()),
    }
}

fn cmd_list(json: bool) -> Result<(), String> {
    let devices = list_devices()?;
    let summaries: Vec<UsbDeviceSummary> = devices.iter().map(summarize_device).collect();
    if json {
        let text =
            list_to_json(&summaries).map_err(|err| format!("failed to serialize JSON: {err}"))?;
        println!("{text}");
    } else {
        print!("{}", render_list_text(&summaries));
    }
    Ok(())
}

fn parse_vid_pid(spec: &str) -> Result<(u16, u16), String> {
    let (vid_str, pid_str) = spec
        .split_once(':')
        .ok_or_else(|| format!("invalid --device value {spec:?}: expected vid:pid"))?;
    let parse_part = |label: &str, value: &str| -> Result<u16, String> {
        let trimmed = value.trim();
        let hex = trimmed
            .strip_prefix("0x")
            .or_else(|| trimmed.strip_prefix("0X"))
            .unwrap_or(trimmed);
        if hex.is_empty() || hex.len() > 4 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!(
                "invalid {label} in --device value {spec:?}: expected hex ID"
            ));
        }
        u16::from_str_radix(hex, 16)
            .map_err(|_| format!("invalid {label} in --device value {spec:?}"))
    };
    Ok((parse_part("VID", vid_str)?, parse_part("PID", pid_str)?))
}

fn select_device(
    devices: &[DeviceInfo],
    selector: Option<&str>,
    usbfs_node: Option<&Path>,
) -> Result<DeviceInfo, String> {
    if let Some(node) = usbfs_node {
        if let Some((bus, addr)) = parse_usbfs_bus_addr(node) {
            if let Some(found) = devices.iter().find(|info| {
                let info_bus = info.bus_id().parse::<u32>().ok();
                info_bus == Some(bus) && info.device_address() == addr
            }) {
                if let Some(spec) = selector {
                    let (vid, pid) = parse_vid_pid(spec)?;
                    if found.vendor_id() != vid || found.product_id() != pid {
                        return Err(format!(
                            "USB device node {} is {:04X}:{:04X}, does not match --device {vid:04X}:{pid:04X}",
                            node.display(),
                            found.vendor_id(),
                            found.product_id()
                        ));
                    }
                }
                return Ok(found.clone());
            }
        }
    }
    if let Some(spec) = selector {
        let (vid, pid) = parse_vid_pid(spec)?;
        return devices
            .iter()
            .find(|info| info.vendor_id() == vid && info.product_id() == pid)
            .cloned()
            .ok_or_else(|| format!("no USB device with ID {vid:04X}:{pid:04X} found"));
    }
    devices
        .iter()
        .find(|info| {
            info.interfaces().any(|intf| {
                intf.class() == 0x08 && intf.subclass() == 0x06 && intf.protocol() == 0x50
            })
        })
        .or_else(|| devices.iter().find(|info| info.class() == 0x08))
        .cloned()
        .ok_or_else(|| "no USB mass storage device found".to_string())
}

/// Resolve and load the TOML database. Returns `(database, warning)`.
fn load_database(explicit: Option<&Path>) -> Result<(Option<Database>, Option<String>), String> {
    if let Some(path) = explicit {
        let db = Database::from_file(path)
            .map_err(|err| format!("failed to load database {}: {err}", path.display()))?;
        return Ok((Some(db), None));
    }

    let mut candidates: Vec<PathBuf> = vec![
        PathBuf::from("chips.toml"),
        PathBuf::from("data/chips.toml"),
    ];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("chips.toml"));
            candidates.push(dir.join("data/chips.toml"));
            // Workspace layout: ChipGenie/target/debug/chipgenie -> ChipGenie/data/chips.toml
            candidates.push(dir.join("../../data/chips.toml"));
        }
    }

    let mut last_error: Option<String> = None;
    for candidate in candidates {
        if !candidate.is_file() {
            continue;
        }
        match Database::from_file(&candidate) {
            Ok(db) => return Ok((Some(db), None)),
            Err(err) => {
                last_error = Some(format!(
                    "failed to load database {}: {err}",
                    candidate.display()
                ));
            }
        }
    }

    #[cfg(feature = "embedded-db")]
    {
        let db = Database::embedded();
        let warning = last_error.map(|err| format!("{err}; using embedded database"));
        Ok((Some(db), warning))
    }
    #[cfg(not(feature = "embedded-db"))]
    {
        let msg = match last_error {
            Some(err) => {
                format!("{err}; this build has no embedded database, provide a valid --db <path>")
            }
            None => "this build has no embedded database; pass --db <path> or place chips.toml in ./data/chips.toml or next to the executable".to_string(),
        };
        Err(msg)
    }
}

fn normalize_flash_id(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let hex = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    if hex.len() < 8 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!(
            "invalid flash ID {raw:?}: expected at least 8 hex digits"
        ));
    }
    Ok(hex.to_ascii_uppercase())
}

fn cmd_decode_db(path: &Path, json: bool, flash_id: Option<&str>) -> Result<(), String> {
    let db = Database::from_file(path)
        .map_err(|err| format!("failed to load database {}: {err}", path.display()))?;
    let normalized = match flash_id {
        Some(raw) => Some(normalize_flash_id(raw)?),
        None => None,
    };
    let report = decode_db_report(&db, normalized.as_deref());
    if json {
        let text =
            decode_db_to_json(&report).map_err(|err| format!("failed to serialize JSON: {err}"))?;
        println!("{text}");
    } else {
        print!("{}", render_decode_db_text(&report));
    }
    Ok(())
}

fn parse_vendor_selection(
    no_vendor_probe: bool,
    probe_vendor: &str,
) -> Result<VendorProbeSelection, String> {
    if no_vendor_probe {
        return Ok(VendorProbeSelection::None);
    }
    let normalized: String = probe_vendor
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    if normalized.is_empty() || normalized == "auto" {
        return Ok(VendorProbeSelection::Auto);
    }
    if normalized == "none" || normalized == "off" {
        return Ok(VendorProbeSelection::None);
    }
    VendorFamily::from_id(&normalized)
        .map(VendorProbeSelection::Family)
        .ok_or_else(|| format!("unknown --probe-vendor value {probe_vendor:?}"))
}

fn cmd_info(
    device_selector: Option<&str>,
    db_path: Option<&Path>,
    json: bool,
    no_vendor_probe: bool,
    probe_vendor: &str,
    linux_usbfs_node: Option<&Path>,
) -> Result<(), String> {
    let devices = list_devices()?;
    let target = select_device(&devices, device_selector, linux_usbfs_node)?;
    let probe_selection = parse_vendor_selection(no_vendor_probe, probe_vendor)?;
    let (db, warning) = load_database(db_path)?;
    if let Some(warning) = warning {
        eprintln!("warning: {warning}");
    }

    let report = probe_device_info(&target, db.as_ref(), probe_selection, linux_usbfs_node)?;

    if json {
        let text =
            report_to_json(&report).map_err(|err| format!("failed to serialize JSON: {err}"))?;
        println!("{text}");
    } else {
        print!("{}", render_report_text(&report));
    }
    Ok(())
}
