#![forbid(unsafe_code)]
//! Shared `nusb` transport, enumeration, and Linux driver-guard helpers for
//! `chipgenie-cli` and `chipgenie-desktop`.

use std::fmt;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread;
use std::time::Duration;

use chipgenie_core::{
    probe_device_with_options, ControlInRequest, ControlType as CoreControlType, Database,
    DeviceDetails, DeviceReport, InterfaceSummary, Recipient as CoreRecipient, TransportError,
    UsbDeviceSummary, UsbSpeed, UsbTransport, VendorProbeSelection,
};
use nusb::transfer::{
    Buffer, Bulk, ControlIn as NusbControlIn, ControlType as NusbControlType, In as NusbIn,
    Out as NusbOut, Recipient as NusbRecipient, TransferError as NusbTransferError,
};
use nusb::{Device, DeviceInfo, Endpoint, Interface, MaybeFuture, Speed};

pub const TRANSFER_TIMEOUT: Duration = Duration::from_secs(5);

/// Enumerate all USB devices currently visible to `nusb`.
pub fn list_devices() -> Result<Vec<DeviceInfo>, String> {
    Ok(nusb::list_devices()
        .wait()
        .map_err(|err| format!("failed to enumerate USB devices: {err}"))?
        .collect())
}

/// Convert a `nusb::DeviceInfo` into a transport-agnostic summary.
pub fn summarize_device(info: &DeviceInfo) -> UsbDeviceSummary {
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

/// Map `nusb::Speed` to `chipgenie_core::UsbSpeed`.
pub fn map_nusb_speed(speed: Option<Speed>) -> Option<UsbSpeed> {
    speed.and_then(|speed| match speed {
        Speed::Low => Some(UsbSpeed::Low),
        Speed::Full => Some(UsbSpeed::Full),
        Speed::High => Some(UsbSpeed::High),
        Speed::Super => Some(UsbSpeed::SuperSpeed),
        Speed::SuperPlus => Some(UsbSpeed::SuperSpeedPlus),
        _ => None,
    })
}

/// Parse `(bus, address)` from a Linux usbfs-style path like `/dev/bus/usb/001/006`.
pub fn parse_usbfs_bus_addr(path: &Path) -> Option<(u32, u8)> {
    let mut parts = path.components().rev();
    let addr: u8 = parts.next()?.as_os_str().to_str()?.parse().ok()?;
    let bus: u32 = parts.next()?.as_os_str().to_str()?.parse().ok()?;
    Some((bus, addr))
}

/// Return true if the device exposes a USB mass-storage interface or class.
pub fn is_mass_storage(info: &DeviceInfo) -> bool {
    info.class() == 0x08
        || info
            .interfaces()
            .any(|intf| intf.class() == 0x08 && intf.subclass() == 0x06 && intf.protocol() == 0x50)
        || info.interfaces().any(|intf| intf.class() == 0x08)
}

/// Return true if the device is a USB hub.
pub fn is_hub(info: &DeviceInfo) -> bool {
    info.class() == 0x09 || info.interfaces().any(|intf| intf.class() == 0x09)
}

/// Details extracted from the opened `nusb` configuration descriptors.
pub struct SelectedConfig {
    pub max_power_raw: u8,
    pub interface_number: u8,
    pub interface_class: u8,
    pub interface_subclass: u8,
    pub interface_protocol: u8,
    pub bulk_out_endpoint: Option<u8>,
    pub bulk_in_endpoint: Option<u8>,
    pub bulk_in_max_packet: Option<usize>,
    pub bulk_out_max_packet: Option<usize>,
}

/// Pick the preferred interface number (preferring BOT mass storage `08/06/50`).
pub fn preferred_interface_number(info: &DeviceInfo) -> Option<u8> {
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

/// Inspect the active (or first available) configuration descriptor.
pub fn inspect_config(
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

/// Typed error returned by [`probe_device_info_detailed`] so GUI frontends can
/// handle permission errors cleanly without parsing error strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeError {
    PermissionDenied {
        message: String,
        device_node: Option<PathBuf>,
    },
    Other(String),
}

impl fmt::Display for ProbeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProbeError::PermissionDenied { message, .. } | ProbeError::Other(message) => {
                f.write_str(message)
            }
        }
    }
}

impl std::error::Error for ProbeError {}

impl From<ProbeError> for String {
    fn from(err: ProbeError) -> Self {
        err.to_string()
    }
}

/// Compute the Linux usbfs device node path (`/dev/bus/usb/BBB/AAA`) for `info`.
#[cfg(target_os = "linux")]
pub fn linux_device_node(info: &DeviceInfo) -> PathBuf {
    PathBuf::from(format!(
        "/dev/bus/usb/{:03}/{:03}",
        info.busnum(),
        info.device_address()
    ))
}

/// Open a `nusb::Device` (optionally from a Linux usbfs character device node),
/// preserving permission-denied details.
#[cfg(target_os = "linux")]
pub fn open_device_detailed(
    info: &DeviceInfo,
    usbfs_node: Option<&Path>,
) -> Result<Device, ProbeError> {
    if let Some(path) = usbfs_node {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(|err| {
                let message = format!("failed to open USB device node {}: {err}", path.display());
                if err.kind() == std::io::ErrorKind::PermissionDenied
                    || err.raw_os_error() == Some(13)
                {
                    ProbeError::PermissionDenied {
                        message,
                        device_node: Some(path.to_path_buf()),
                    }
                } else {
                    ProbeError::Other(message)
                }
            })?;
        let fd: std::os::fd::OwnedFd = file.into();
        Device::from_fd(fd).wait().map_err(|err| {
            let message = format!("failed to open USB device from {}: {err}", path.display());
            if err.kind() == nusb::ErrorKind::PermissionDenied || err.os_error() == Some(13) {
                ProbeError::PermissionDenied {
                    message,
                    device_node: Some(path.to_path_buf()),
                }
            } else {
                ProbeError::Other(message)
            }
        })
    } else {
        info.open().wait().map_err(|err| {
            let message = format!(
                "failed to open USB device {:04X}:{:04X}: {err}",
                info.vendor_id(),
                info.product_id()
            );
            if err.kind() == nusb::ErrorKind::PermissionDenied || err.os_error() == Some(13) {
                ProbeError::PermissionDenied {
                    message,
                    device_node: Some(linux_device_node(info)),
                }
            } else {
                ProbeError::Other(message)
            }
        })
    }
}

/// Open a `nusb::Device`, preserving permission-denied details.
#[cfg(not(target_os = "linux"))]
pub fn open_device_detailed(
    info: &DeviceInfo,
    usbfs_node: Option<&Path>,
) -> Result<Device, ProbeError> {
    if usbfs_node.is_some() {
        return Err(ProbeError::Other(
            "--linux-usbfs-node is only supported on Linux".to_string(),
        ));
    }
    info.open().wait().map_err(|err| {
        let message = format!(
            "failed to open USB device {:04X}:{:04X}: {err}",
            info.vendor_id(),
            info.product_id()
        );
        if err.kind() == nusb::ErrorKind::PermissionDenied {
            ProbeError::PermissionDenied {
                message,
                device_node: None,
            }
        } else {
            ProbeError::Other(message)
        }
    })
}

/// Open a `nusb::Device` (optionally from a Linux usbfs character device node).
pub fn open_device(info: &DeviceInfo, usbfs_node: Option<&Path>) -> Result<Device, String> {
    open_device_detailed(info, usbfs_node).map_err(String::from)
}

/// RAII guard that detaches the Linux kernel driver before claiming an
/// interface and always reattaches it on every exit path.
pub struct DriverGuard {
    device: Device,
    interface: u8,
    detached: bool,
}

impl DriverGuard {
    pub fn new(device: &Device, interface: u8) -> Self {
        let detached = device.detach_kernel_driver(interface).is_ok();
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

/// `nusb`-backed implementation of `chipgenie_core::UsbTransport`.
pub struct NusbTransport {
    interface: Interface,
    out_endpoint: Endpoint<Bulk, NusbOut>,
    in_endpoint: Endpoint<Bulk, NusbIn>,
    in_max_packet: usize,
}

impl NusbTransport {
    pub fn new(interface: Interface, out_address: u8, in_address: u8) -> Result<Self, String> {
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
        NusbTransferError::Stall => TransportError::Stall,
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
        completion.status.map_err(map_transfer_error)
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
        completion.status.map_err(map_transfer_error)?;
        Ok(completion.buffer.into_vec())
    }

    async fn clear_halt(&mut self, endpoint: u8) -> Result<(), TransportError> {
        if endpoint == self.in_endpoint.endpoint_address() {
            self.in_endpoint
                .clear_halt()
                .wait()
                .map_err(|err| TransportError::Io(format!("clear_halt IN failed: {err}")))
        } else if endpoint == self.out_endpoint.endpoint_address() {
            self.out_endpoint
                .clear_halt()
                .wait()
                .map_err(|err| TransportError::Io(format!("clear_halt OUT failed: {err}")))
        } else {
            Err(TransportError::Protocol(format!(
                "clear_halt requested on unexpected endpoint 0x{endpoint:02X}"
            )))
        }
    }
}

/// Fallback transport used when a device has no usable bulk endpoints.
pub struct NullTransport;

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

/// Minimal safe blocking executor. The `nusb` adapter methods perform their
/// blocking waits internally, so futures complete immediately in practice;
/// the waker/park loop keeps this correct even if a future yields.
pub fn block_on<F: Future>(future: F) -> F::Output {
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

/// Open, inspect, probe, and release a `DeviceInfo`, returning a `DeviceReport`
/// or a typed [`ProbeError`].
pub fn probe_device_info_detailed(
    target: &DeviceInfo,
    db: Option<&Database>,
    probe_selection: VendorProbeSelection,
    usbfs_node: Option<&Path>,
) -> Result<DeviceReport, ProbeError> {
    let preferred_interface = preferred_interface_number(target);
    let device = open_device_detailed(target, usbfs_node)?;
    let config = inspect_config(&device, preferred_interface).map_err(ProbeError::Other)?;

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

    match (config.bulk_out_endpoint, config.bulk_in_endpoint) {
        (Some(out_address), Some(in_address)) => {
            let guard = DriverGuard::new(&device, config.interface_number);
            let interface = device
                .claim_interface(config.interface_number)
                .wait()
                .map_err(|err| {
                    let message = format!(
                        "failed to claim interface {}: {err}",
                        config.interface_number
                    );
                    if err.kind() == nusb::ErrorKind::PermissionDenied
                        || err.os_error() == Some(13)
                    {
                        #[cfg(target_os = "linux")]
                        let device_node = Some(
                            usbfs_node
                                .map(Path::to_path_buf)
                                .unwrap_or_else(|| linux_device_node(target)),
                        );
                        #[cfg(not(target_os = "linux"))]
                        let device_node = None;
                        ProbeError::PermissionDenied {
                            message,
                            device_node,
                        }
                    } else {
                        ProbeError::Other(message)
                    }
                })?;
            let mut transport =
                NusbTransport::new(interface, out_address, in_address).map_err(ProbeError::Other)?;
            let report = block_on(probe_device_with_options(
                &mut transport,
                &details,
                db,
                probe_selection,
            ));
            drop(transport);
            drop(guard);
            Ok(report)
        }
        _ => {
            let mut transport = NullTransport;
            Ok(block_on(probe_device_with_options(
                &mut transport,
                &details,
                db,
                probe_selection,
            )))
        }
    }
}

/// Open, inspect, probe, and release a `DeviceInfo`, returning a `DeviceReport`.
pub fn probe_device_info(
    target: &DeviceInfo,
    db: Option<&Database>,
    probe_selection: VendorProbeSelection,
    usbfs_node: Option<&Path>,
) -> Result<DeviceReport, String> {
    probe_device_info_detailed(target, db, probe_selection, usbfs_node).map_err(String::from)
}

/// Directory containing the running executable, or the `.AppImage` file when
/// launched from a Linux AppImage.
pub fn app_dir() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    if let Some(appimage) = std::env::var_os("APPIMAGE").filter(|v| !v.is_empty()) {
        let path = PathBuf::from(appimage);
        if let Some(parent) = path.parent() {
            return Some(parent.to_path_buf());
        }
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
}

/// Path where the converted ChipGenius database (`chips.toml`) lives:
/// alongside the executable (or `.AppImage` file).
pub fn chips_db_path() -> Option<PathBuf> {
    app_dir().map(|dir| dir.join("chips.toml"))
}

/// Candidate directories for a database file. All user-facing DB files live
/// alongside the executable (or `.AppImage`). For `chipgenie.toml`, also check
/// the inner executable directory when running from an AppImage so a bundled
/// `chipgenie.toml` is found if none sits next to the `.AppImage`.
fn candidate_db_dirs(filename: &str) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(dir) = app_dir() {
        dirs.push(dir);
    }
    if filename == "chipgenie.toml" {
        if let Some(exe_dir) = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf))
        {
            if !dirs.contains(&exe_dir) {
                dirs.push(exe_dir);
            }
        }
    }
    dirs
}

/// Find the first readable, valid TOML database with the given filename across
/// `dirs`. If the primary directory contains a matching file that fails to
/// parse, return that error immediately so a corrupt override is not silently
/// masked by a fallback copy.
fn discover_valid_database_in_dirs(
    filename: &str,
    dirs: &[PathBuf],
) -> Result<Option<(PathBuf, Database)>, (PathBuf, String)> {
    for dir in dirs {
        let path = dir.join(filename);
        if !path.is_file() {
            continue;
        }
        return match Database::from_file(&path) {
            Ok(db) => Ok(Some((path, db))),
            Err(err) => Err((path, err.to_string())),
        };
    }
    Ok(None)
}

/// Find the first readable, valid TOML database with the given filename next
/// to the executable (or `.AppImage`).
///
/// Returns `Ok(Some((path, db)))` when a valid file is found, `Ok(None)` when
/// no file exists, and `Err((path, msg))` when a file exists but fails to parse.
pub fn discover_valid_database(
    filename: &str,
) -> Result<Option<(PathBuf, Database)>, (PathBuf, String)> {
    let dirs = candidate_db_dirs(filename);
    discover_valid_database_in_dirs(filename, &dirs)
}

/// Discover default database files (`chips.toml` base and `chipgenie.toml`
/// overlay) next to the executable (or `.AppImage`).
pub fn discover_database_files() -> Vec<PathBuf> {
    let mut found = Vec::new();
    if let Ok(Some((base, _))) = discover_valid_database("chips.toml") {
        found.push(base);
    }
    if let Ok(Some((overlay, _))) = discover_valid_database("chipgenie.toml") {
        found.push(overlay);
    }
    found
}

/// Build a descriptor-only `DeviceReport` without claiming any USB interface or
/// detaching kernel drivers (safe for non-mass-storage devices or when
/// `--probe-vendor none` is desired).
pub fn inspect_device_descriptors(
    target: &DeviceInfo,
    db: Option<&Database>,
    usbfs_node: Option<&Path>,
) -> DeviceReport {
    let config = open_device(target, usbfs_node)
        .ok()
        .and_then(|device| {
            let preferred = preferred_interface_number(target);
            inspect_config(&device, preferred).ok().map(|c| (device, c))
        });

    let speed = map_nusb_speed(target.speed())
        .or_else(|| config.as_ref().and_then(|(d, _)| map_nusb_speed(d.speed())));

    let first_intf = target.interfaces().next();
    let details = match config {
        Some((_, cfg)) => DeviceDetails {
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
            interface_number: cfg.interface_number,
            interface_class: cfg.interface_class,
            interface_subclass: cfg.interface_subclass,
            interface_protocol: cfg.interface_protocol,
            max_power_raw: Some(cfg.max_power_raw),
            bulk_out_endpoint: cfg.bulk_out_endpoint,
            bulk_in_endpoint: cfg.bulk_in_endpoint,
            bulk_in_max_packet: cfg.bulk_in_max_packet,
            bulk_out_max_packet: cfg.bulk_out_max_packet,
        },
        None => DeviceDetails {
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
            interface_number: first_intf.map(|i| i.interface_number()).unwrap_or(0),
            interface_class: first_intf.map(|i| i.class()).unwrap_or(target.class()),
            interface_subclass: first_intf
                .map(|i| i.subclass())
                .unwrap_or(target.subclass()),
            interface_protocol: first_intf
                .map(|i| i.protocol())
                .unwrap_or(target.protocol()),
            max_power_raw: None,
            bulk_out_endpoint: None,
            bulk_in_endpoint: None,
            bulk_in_max_packet: None,
            bulk_out_max_packet: None,
        },
    };

    let mut transport = NullTransport;
    block_on(probe_device_with_options(
        &mut transport,
        &details,
        db,
        VendorProbeSelection::None,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL_DB: &str = r#"
format_version = 1
date = "2027-01-01"
source = "test"
"#;

    #[test]
    fn discover_reports_invalid_primary_instead_of_masking_with_fallback() {
        let base = std::env::temp_dir().join(format!("chipgenie-nusb-db-test-{}", std::process::id()));
        let primary = base.join("primary");
        let fallback = base.join("fallback");
        std::fs::create_dir_all(&primary).unwrap();
        std::fs::create_dir_all(&fallback).unwrap();

        let bad_path = primary.join("chipgenie.toml");
        std::fs::write(&bad_path, "not valid toml = [[[").unwrap();
        std::fs::write(fallback.join("chipgenie.toml"), MINIMAL_DB).unwrap();

        let res = discover_valid_database_in_dirs("chipgenie.toml", &[primary.clone(), fallback.clone()]);
        assert!(res.is_err());
        let (err_path, _) = res.unwrap_err();
        assert_eq!(err_path, bad_path);

        // Removing the invalid primary allows fallback discovery to succeed.
        std::fs::remove_file(&bad_path).unwrap();
        let ok = discover_valid_database_in_dirs("chipgenie.toml", &[primary, fallback]).unwrap();
        assert!(ok.is_some());

        let _ = std::fs::remove_dir_all(&base);
    }
}
