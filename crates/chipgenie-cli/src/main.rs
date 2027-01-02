#![forbid(unsafe_code)]
//! `chipgenie` command-line interface.

use std::path::{Path, PathBuf};

use chipgenie_core::{
    convert_wdb_bytes, decode_db_report, decode_db_to_json, list_to_json, render_decode_db_text,
    render_list_text, render_report_text, report_to_json, Database, UsbDeviceSummary, VendorFamily,
    VendorProbeSelection,
};
use chipgenie_nusb::{
    discover_valid_database, list_devices, parse_usbfs_bus_addr, probe_device_info,
    summarize_device,
};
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
        /// Path to a chips.toml / chipgenie.toml database. Repeat to load and
        /// merge multiple files (later files take precedence). Defaults to
        /// discovered chips.toml + chipgenie.toml, or the embedded database
        /// when built with the `embedded-db` feature.
        #[arg(long, value_name = "PATH")]
        db: Vec<PathBuf>,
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
        /// Path to chips.toml or chipgenie.toml.
        path: PathBuf,
        /// Output as JSON.
        #[arg(long)]
        json: bool,
        /// Look up a flash ID (hex) in the flash table.
        #[arg(long = "flash-id", value_name = "HEX")]
        flash_id: Option<String>,
    },
    /// Convert a user-supplied ChipGenius Chips.wdb file to UTF-8 TOML.
    #[command(name = "convert-wdb")]
    ConvertWdb {
        /// Path to legacy Chips.wdb.
        input: PathBuf,
        /// Output TOML path (use "-" for stdout; defaults to the user config
        /// directory's chips.toml).
        #[arg(short, long, value_name = "PATH")]
        output: Option<PathBuf>,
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
            &db,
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
        Command::ConvertWdb { input, output } => cmd_convert_wdb(&input, output.as_deref()),
    }
}

fn cli_config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("CHIPGENIE_CONFIG_DIR").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(xdg).join("chipgenie"));
    }
    #[cfg(unix)]
    if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(home).join(".config").join("chipgenie"));
    }
    #[cfg(windows)]
    if let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(appdata).join("chipgenie"));
    }
    None
}

fn cmd_convert_wdb(input: &Path, output: Option<&Path>) -> Result<(), String> {
    let bytes = std::fs::read(input)
        .map_err(|err| format!("failed to read {}: {err}", input.display()))?;
    let converted = convert_wdb_bytes(&bytes).map_err(|err| err.to_string())?;

    let write_stdout = output.is_some_and(|p| p == Path::new("-"));
    if write_stdout {
        print!("{}", converted.toml);
        return Ok(());
    }

    let target = match output {
        Some(path) => path.to_path_buf(),
        None => cli_config_dir()
            .ok_or_else(|| {
                "could not determine default config directory; pass -o <PATH>".to_string()
            })?
            .join("chips.toml"),
    };
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("failed to create {}: {err}", parent.display()))?;
    }
    std::fs::write(&target, converted.toml.as_bytes())
        .map_err(|err| format!("failed to write {}: {err}", target.display()))?;
    eprintln!(
        "wrote {} (date {}, {} USB entries, {} flash entries, {} skipped)",
        target.display(),
        converted.stats.date,
        converted.stats.usb_count,
        converted.stats.flash_count,
        converted.stats.skipped.len()
    );
    for (line_no, reason) in converted.stats.skipped.iter().take(20) {
        eprintln!("warning: line {line_no}: {reason}");
    }
    Ok(())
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

/// Resolve and load databases. Returns `(merged_database, warnings)`.
fn load_database(explicit: &[PathBuf]) -> Result<(Option<Database>, Vec<String>), String> {
    if !explicit.is_empty() {
        let db = Database::from_files(explicit)
            .map_err(|err| format!("failed to load database: {err}"))?;
        return Ok((Some(db), Vec::new()));
    }

    let cfg_dir = cli_config_dir();
    let mut warnings = Vec::new();

    let chips_db = match discover_valid_database("chips.toml", cfg_dir.as_deref()) {
        Ok(Some((_path, db))) => Some(db),
        Ok(None) => {
            warnings.push(
                "converted ChipGenius database (chips.toml) not found; run `chipgenie convert-wdb <Chips.wdb>` to import it"
                    .to_string(),
            );
            None
        }
        Err((path, err)) => {
            warnings.push(format!(
                "converted ChipGenius database {} is invalid ({err}); run `chipgenie convert-wdb <Chips.wdb>` to regenerate it",
                path.display()
            ));
            None
        }
    };

    let chipgenie_db = match discover_valid_database("chipgenie.toml", cfg_dir.as_deref()) {
        Ok(Some((_path, db))) => Some(db),
        Ok(None) => {
            #[cfg(feature = "embedded-db")]
            {
                Some(Database::embedded())
            }
            #[cfg(not(feature = "embedded-db"))]
            {
                warnings.push("ChipGenie database (chipgenie.toml) was not found".to_string());
                None
            }
        }
        Err((path, err)) => {
            #[cfg(feature = "embedded-db")]
            {
                warnings.push(format!(
                    "ChipGenie database {} is invalid ({err}); using embedded chipgenie.toml",
                    path.display()
                ));
                Some(Database::embedded())
            }
            #[cfg(not(feature = "embedded-db"))]
            {
                warnings.push(format!(
                    "ChipGenie database {} is invalid: {err}",
                    path.display()
                ));
                None
            }
        }
    };

    let merged = match (chips_db, chipgenie_db) {
        (Some(base), Some(overlay)) => Some(base.merge(&overlay)),
        (Some(base), None) => Some(base),
        (None, Some(overlay)) => Some(overlay),
        (None, None) => None,
    };

    Ok((merged, warnings))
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
    db_paths: &[PathBuf],
    json: bool,
    no_vendor_probe: bool,
    probe_vendor: &str,
    linux_usbfs_node: Option<&Path>,
) -> Result<(), String> {
    let devices = list_devices()?;
    let target = select_device(&devices, device_selector, linux_usbfs_node)?;
    let probe_selection = parse_vendor_selection(no_vendor_probe, probe_vendor)?;
    let (db, warnings) = load_database(db_paths)?;
    for warning in warnings {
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
