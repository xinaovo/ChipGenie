#![forbid(unsafe_code)]
//! `chipgenie` command-line interface and `nusb` transport adapter.

use std::fs::OpenOptions;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread;
use std::time::Duration;

use chipgenie_core::{
    decode_db_report, decode_db_to_json, list_to_json, probe_device_with_options,
    render_decode_db_text, render_list_text, render_report_text, report_to_json, ControlInRequest,
    ControlType as CoreControlType, Database, DeviceDetails, InterfaceSummary,
    Recipient as CoreRecipient, TransportError, UsbDeviceSummary, UsbSpeed, UsbTransport,
    VendorFamily, VendorProbeSelection,
};
use clap::{Parser, Subcommand};
use nusb::transfer::{
    Buffer, Bulk, ControlIn as NusbControlIn, ControlType as NusbControlType, In as NusbIn,
    Out as NusbOut, Recipient as NusbRecipient, TransferError as NusbTransferError,
};
use nusb::{Device, DeviceInfo, Endpoint, Interface, MaybeFuture, Speed};

const TRANSFER_TIMEOUT: Duration = Duration::from_secs(5);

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
    let devices: Vec<DeviceInfo> = nusb::list_devices()
        .wait()
        .map_err(|err| format!("failed to enumerate USB devices: {err}"))?
        .collect();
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

fn summarize_device(info: &DeviceInfo) -> UsbDeviceSummary {
    let interfaces = info
        .interfaces()
        .map(|interface| InterfaceSummary {
            interface_number: interface.interface_number(),
            class: interface.class(),
            subclass: interface.subclass(),
            protocol: interface.protocol(),
        })
        .collect();
    UsbDeviceSummary {
        bus: info.bus_id().to_string(),
        address: info.device_address(),
        vendor_id: format!("{:04X}", info.vendor_id()),
        product_id: format!("{:04X}", info.product_id()),
        manufacturer: info.manufacturer_string().map(str::to_string),
        product: info.product_string().map(str::to_string),
        serial_number: info.serial_number().map(str::to_string),
        speed: map_nusb_speed(info.speed()).map(|speed| speed.label().to_string()),
        device_class: info.class(),
        device_subclass: info.subclass(),
        device_protocol: info.protocol(),
        interfaces,
    }
}

fn map_nusb_speed(speed: Option<Speed>) -> Option<UsbSpeed> {
    speed.and_then(|speed| match speed {
        Speed::Low => Some(UsbSpeed::Low),
        Speed::Full => Some(UsbSpeed::Full),
        Speed::High => Some(UsbSpeed::High),
        Speed::Super => Some(UsbSpeed::SuperSpeed),
        Speed::SuperPlus => Some(UsbSpeed::SuperSpeedPlus),
        _ => None,
    })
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

fn parse_usbfs_bus_addr(path: &Path) -> Option<(u32, u8)> {
    let mut parts = path.components().rev();
    let addr: u8 = parts.next()?.as_os_str().to_str()?.parse().ok()?;
    let bus: u32 = parts.next()?.as_os_str().to_str()?.parse().ok()?;
    Some((bus, addr))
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

/// Details extracted from the opened nusb configuration descriptors.
struct SelectedConfig {
    max_power_raw: u8,
    interface_number: u8,
    interface_class: u8,
    interface_subclass: u8,
    interface_protocol: u8,
    bulk_out_endpoint: Option<u8>,
    bulk_in_endpoint: Option<u8>,
    bulk_in_max_packet: Option<usize>,
    bulk_out_max_packet: Option<usize>,
}

fn preferred_interface_number(info: &DeviceInfo) -> Option<u8> {
    let mut mass_storage = None;
    let mut class_eight = None;
    let mut first = None;
    for intf in info.interfaces() {
        if first.is_none() {
            first = Some(intf.interface_number());
        }
        if intf.class() == 0x08 && intf.subclass() == 0x06 && intf.protocol() == 0x50 {
            if mass_storage.is_none() {
                mass_storage = Some(intf.interface_number());
            }
        } else if intf.class() == 0x08 && class_eight.is_none() {
            class_eight = Some(intf.interface_number());
        }
    }
    mass_storage.or(class_eight).or(first)
}

fn inspect_config(
    device: &Device,
    preferred_interface: Option<u8>,
) -> Result<SelectedConfig, String> {
    let config = match device.active_configuration() {
        Ok(config) => config,
        Err(_) => device
            .configurations()
            .next()
            .ok_or_else(|| "device has no configuration descriptor".to_string())?,
    };

    let alt_settings: Vec<_> = config.interface_alt_settings().collect();
    if alt_settings.is_empty() {
        return Err("device configuration has no interface descriptors".to_string());
    }

    let mut chosen = None;
    if let Some(preferred) = preferred_interface {
        chosen = alt_settings
            .iter()
            .find(|intf| intf.interface_number() == preferred && intf.alternate_setting() == 0)
            .or_else(|| {
                alt_settings
                    .iter()
                    .find(|intf| intf.interface_number() == preferred)
            })
            .cloned();
    }
    if chosen.is_none() {
        chosen = alt_settings
            .iter()
            .find(|intf| intf.class() == 0x08 && intf.subclass() == 0x06 && intf.protocol() == 0x50)
            .cloned();
    }
    if chosen.is_none() {
        chosen = alt_settings
            .iter()
            .find(|intf| intf.class() == 0x08)
            .cloned();
    }
    let chosen = chosen
        .or_else(|| alt_settings.first().cloned())
        .ok_or_else(|| "failed to select an interface".to_string())?;

    let mut bulk_out_endpoint = None;
    let mut bulk_in_endpoint = None;
    let mut bulk_out_max_packet = None;
    let mut bulk_in_max_packet = None;
    for endpoint in chosen.endpoints() {
        if endpoint.transfer_type() != nusb::descriptors::TransferType::Bulk {
            continue;
        }
        let address = endpoint.address();
        let max_packet = endpoint.max_packet_size();
        if address & 0x80 == 0 {
            if bulk_out_endpoint.is_none() {
                bulk_out_endpoint = Some(address);
                bulk_out_max_packet = Some(max_packet);
            }
        } else if bulk_in_endpoint.is_none() {
            bulk_in_endpoint = Some(address);
            bulk_in_max_packet = Some(max_packet);
        }
    }

    Ok(SelectedConfig {
        max_power_raw: config.max_power(),
        interface_number: chosen.interface_number(),
        interface_class: chosen.class(),
        interface_subclass: chosen.subclass(),
        interface_protocol: chosen.protocol(),
        bulk_out_endpoint,
        bulk_in_endpoint,
        bulk_in_max_packet,
        bulk_out_max_packet,
    })
}

#[cfg(target_os = "linux")]
fn open_device(info: &DeviceInfo, usbfs_node: Option<&Path>) -> Result<Device, String> {
    if let Some(path) = usbfs_node {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(|err| format!("failed to open USB device node {}: {err}", path.display()))?;
        let fd: std::os::fd::OwnedFd = file.into();
        Device::from_fd(fd)
            .wait()
            .map_err(|err| format!("failed to open USB device from {}: {err}", path.display()))
    } else {
        info.open().wait().map_err(|err| {
            format!(
                "failed to open USB device {:04X}:{:04X}: {err}",
                info.vendor_id(),
                info.product_id()
            )
        })
    }
}

#[cfg(not(target_os = "linux"))]
fn open_device(info: &DeviceInfo, usbfs_node: Option<&Path>) -> Result<Device, String> {
    if usbfs_node.is_some() {
        return Err("--linux-usbfs-node is only supported on Linux".to_string());
    }
    info.open().wait().map_err(|err| {
        format!(
            "failed to open USB device {:04X}:{:04X}: {err}",
            info.vendor_id(),
            info.product_id()
        )
    })
}

/// RAII guard that detaches the Linux kernel driver before claiming an
/// interface and always reattaches it on every exit path.
struct DriverGuard {
    device: Device,
    interface: u8,
    detached: bool,
}

impl DriverGuard {
    fn new(device: &Device, interface: u8) -> Self {
        let detached = match device.detach_kernel_driver(interface) {
            Ok(()) => true,
            Err(_) => false,
        };
        Self {
            device: device.clone(),
            interface,
            detached,
        }
    }
}

impl Drop for DriverGuard {
    fn drop(&mut self) {
        if self.detached {
            if let Err(err) = self.device.attach_kernel_driver(self.interface) {
                eprintln!(
                    "warning: failed to reattach kernel driver for interface {}: {err}",
                    self.interface
                );
            }
            self.detached = false;
        }
    }
}

struct NusbTransport {
    interface: Interface,
    out_endpoint: Endpoint<Bulk, NusbOut>,
    in_endpoint: Endpoint<Bulk, NusbIn>,
    in_max_packet: usize,
}

impl NusbTransport {
    fn new(interface: Interface, out_address: u8, in_address: u8) -> Result<Self, String> {
        let out_endpoint = interface
            .endpoint::<Bulk, NusbOut>(out_address)
            .map_err(|err| {
                format!("failed to open bulk OUT endpoint 0x{out_address:02X}: {err}")
            })?;
        let in_endpoint = interface
            .endpoint::<Bulk, NusbIn>(in_address)
            .map_err(|err| format!("failed to open bulk IN endpoint 0x{in_address:02X}: {err}"))?;
        let in_max_packet = in_endpoint.max_packet_size();
        Ok(Self {
            interface,
            out_endpoint,
            in_endpoint,
            in_max_packet,
        })
    }
}

fn map_transfer_error(err: NusbTransferError) -> TransportError {
    match err {
        NusbTransferError::Disconnected => TransportError::Disconnected,
        NusbTransferError::Cancelled => {
            TransportError::Io("transfer cancelled or timed out".to_string())
        }
        other => TransportError::Io(other.to_string()),
    }
}

impl UsbTransport for NusbTransport {
    async fn control_in(&mut self, request: ControlInRequest) -> Result<Vec<u8>, TransportError> {
        let control_type = match request.control_type {
            CoreControlType::Standard => NusbControlType::Standard,
            CoreControlType::Class => NusbControlType::Class,
            CoreControlType::Vendor => NusbControlType::Vendor,
        };
        let recipient = match request.recipient {
            CoreRecipient::Device => NusbRecipient::Device,
            CoreRecipient::Interface => NusbRecipient::Interface,
            CoreRecipient::Endpoint => NusbRecipient::Endpoint,
            CoreRecipient::Other => NusbRecipient::Other,
        };
        let usb_request = NusbControlIn {
            control_type,
            recipient,
            request: request.request,
            value: request.value,
            index: request.index,
            length: request.length,
        };
        self.interface
            .control_in(usb_request, TRANSFER_TIMEOUT)
            .wait()
            .map_err(map_transfer_error)
    }

    async fn bulk_out(&mut self, endpoint: u8, data: &[u8]) -> Result<(), TransportError> {
        if endpoint != self.out_endpoint.endpoint_address() {
            return Err(TransportError::Protocol(format!(
                "bulk OUT requested on unexpected endpoint 0x{endpoint:02X}"
            )));
        }
        let buffer = Buffer::from(data.to_vec());
        let completion = self
            .out_endpoint
            .transfer_blocking(buffer, TRANSFER_TIMEOUT);
        let status = completion.status;
        status.map_err(map_transfer_error)
    }

    async fn bulk_in(&mut self, endpoint: u8, len: usize) -> Result<Vec<u8>, TransportError> {
        if endpoint != self.in_endpoint.endpoint_address() {
            return Err(TransportError::Protocol(format!(
                "bulk IN requested on unexpected endpoint 0x{endpoint:02X}"
            )));
        }
        let max_packet = self.in_max_packet.max(1);
        let requested = if len == 0 {
            max_packet
        } else {
            len.div_ceil(max_packet) * max_packet
        };
        let buffer = Buffer::new(requested);
        let completion = self.in_endpoint.transfer_blocking(buffer, TRANSFER_TIMEOUT);
        let status = completion.status;
        status.map_err(map_transfer_error)?;
        Ok(completion.buffer.into_vec())
    }
}

struct NullTransport;

impl UsbTransport for NullTransport {
    async fn control_in(&mut self, _request: ControlInRequest) -> Result<Vec<u8>, TransportError> {
        Err(TransportError::Unsupported(
            "no active interface transport".to_string(),
        ))
    }

    async fn bulk_out(&mut self, _endpoint: u8, _data: &[u8]) -> Result<(), TransportError> {
        Err(TransportError::Unsupported(
            "no active interface transport".to_string(),
        ))
    }

    async fn bulk_in(&mut self, _endpoint: u8, _len: usize) -> Result<Vec<u8>, TransportError> {
        Err(TransportError::Unsupported(
            "no active interface transport".to_string(),
        ))
    }
}

struct ThreadWaker(thread::Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

/// Minimal safe blocking executor. The nusb adapter methods perform their
/// blocking waits internally, so our futures complete immediately in practice;
/// the waker/park loop keeps this correct even if a future yields.
fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
    let mut context = Context::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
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
    let devices: Vec<DeviceInfo> = nusb::list_devices()
        .wait()
        .map_err(|err| format!("failed to enumerate USB devices: {err}"))?
        .collect();
    let target = select_device(&devices, device_selector, linux_usbfs_node)?;
    let probe_selection = parse_vendor_selection(no_vendor_probe, probe_vendor)?;
    let (db, warning) = load_database(db_path)?;
    if let Some(warning) = warning {
        eprintln!("warning: {warning}");
    }

    let preferred_interface = preferred_interface_number(&target);
    let device = open_device(&target, linux_usbfs_node)?;
    let config = inspect_config(&device, preferred_interface)?;

    let speed = map_nusb_speed(target.speed()).or_else(|| map_nusb_speed(device.speed()));
    let details = DeviceDetails {
        vendor_id: target.vendor_id(),
        product_id: target.product_id(),
        usb_version: target.usb_version(),
        device_version: target.device_version(),
        device_class: target.class(),
        device_subclass: target.subclass(),
        device_protocol: target.protocol(),
        speed,
        usb_manufacturer: target.manufacturer_string().map(str::to_string),
        usb_product: target.product_string().map(str::to_string),
        usb_serial: target.serial_number().map(str::to_string),
        interface_number: config.interface_number,
        interface_class: config.interface_class,
        interface_subclass: config.interface_subclass,
        interface_protocol: config.interface_protocol,
        max_power_raw: Some(config.max_power_raw),
        bulk_out_endpoint: config.bulk_out_endpoint,
        bulk_in_endpoint: config.bulk_in_endpoint,
        bulk_in_max_packet: config.bulk_in_max_packet,
        bulk_out_max_packet: config.bulk_out_max_packet,
    };

    let report = match (config.bulk_out_endpoint, config.bulk_in_endpoint) {
        (Some(out_address), Some(in_address)) => {
            let guard = DriverGuard::new(&device, config.interface_number);
            let interface = device
                .claim_interface(config.interface_number)
                .wait()
                .map_err(|err| {
                    format!(
                        "failed to claim interface {}: {err}",
                        config.interface_number
                    )
                })?;
            let mut transport = NusbTransport::new(interface, out_address, in_address)?;
            let report = block_on(probe_device_with_options(
                &mut transport,
                &details,
                db.as_ref(),
                probe_selection,
            ));
            drop(transport);
            drop(guard);
            report
        }
        _ => {
            let mut transport = NullTransport;
            block_on(probe_device_with_options(
                &mut transport,
                &details,
                db.as_ref(),
                probe_selection,
            ))
        }
    };

    if json {
        let text =
            report_to_json(&report).map_err(|err| format!("failed to serialize JSON: {err}"))?;
        println!("{text}");
    } else {
        print!("{}", render_report_text(&report));
    }
    Ok(())
}
