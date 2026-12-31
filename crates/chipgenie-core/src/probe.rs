#![forbid(unsafe_code)]
//! High-level transport-agnostic device probing: SCSI INQUIRY/READ CAPACITY,
//! Alcor vendor commands, database lookup and report assembly.

use std::fmt;

use crate::alcor::{alcor_flash_vendor, probe_alcor};
use crate::bot::{
    scsi_extended_inquiry, scsi_inquiry, scsi_read_capacity, Bot, CapacityInfo, InquiryInfo,
};
use crate::chipsbank::probe_chipsbank;
use crate::database::Database;
use crate::firstchip::probe_firstchip_with_speed;
use crate::icreate::probe_icreate;
use crate::innostor::probe_innostor;
use crate::is918::{probe_is918_asolid, probe_is918_bw, probe_is918m_ga};
use crate::ite::probe_ite;
use crate::micov::probe_micov;
use crate::netac::probe_netac;
use crate::phison::probe_phison;
use crate::report::{DeviceReport, FlashInfo};
use crate::silicongo::probe_silicongo;
use crate::skymedi::probe_skymedi;
use crate::smi::probe_smi;
use crate::sss::probe_sss;
use crate::transport::UsbTransport;
use crate::vendor::{Is918Variant, VendorFamily, VendorProbeResult};

/// USB connection speed labels used by the reference report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UsbSpeed {
    /// Low speed (1.5 Mbit).
    Low,
    /// Full speed (12 Mbit).
    Full,
    /// High speed (480 Mbit).
    High,
    /// SuperSpeed (5 Gbit).
    SuperSpeed,
    /// SuperSpeedPlus (10 Gbit).
    SuperSpeedPlus,
}

impl UsbSpeed {
    /// Human-readable speed label.
    pub fn label(self) -> &'static str {
        match self {
            UsbSpeed::Low => "Low Speed",
            UsbSpeed::Full => "Full Speed",
            UsbSpeed::High => "High Speed",
            UsbSpeed::SuperSpeed => "SuperSpeed",
            UsbSpeed::SuperSpeedPlus => "SuperSpeedPlus",
        }
    }
}

impl fmt::Display for UsbSpeed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Transport-independent description of the selected USB device/interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceDetails {
    /// USB vendor ID.
    pub vendor_id: u16,
    /// USB product ID.
    pub product_id: u16,
    /// `bcdUSB`.
    pub usb_version: u16,
    /// `bcdDevice`.
    pub device_version: u16,
    /// Device-level class.
    pub device_class: u8,
    /// Device-level subclass.
    pub device_subclass: u8,
    /// Device-level protocol.
    pub device_protocol: u8,
    /// Connection speed, if known.
    pub speed: Option<UsbSpeed>,
    /// USB manufacturer string (`iManufacturer`).
    pub usb_manufacturer: Option<String>,
    /// USB product string (`iProduct`).
    pub usb_product: Option<String>,
    /// USB serial number string (`iSerialNumber`).
    pub usb_serial: Option<String>,
    /// Selected interface number.
    pub interface_number: u8,
    /// Selected interface class.
    pub interface_class: u8,
    /// Selected interface subclass.
    pub interface_subclass: u8,
    /// Selected interface protocol.
    pub interface_protocol: u8,
    /// Raw `bMaxPower` byte (units of 2 mA normally, 8 mA for SuperSpeed).
    pub max_power_raw: Option<u8>,
    /// Bulk OUT endpoint address, if present.
    pub bulk_out_endpoint: Option<u8>,
    /// Bulk IN endpoint address, if present.
    pub bulk_in_endpoint: Option<u8>,
    /// Bulk IN endpoint maximum packet size, if present.
    pub bulk_in_max_packet: Option<usize>,
    /// Bulk OUT endpoint maximum packet size, if present.
    pub bulk_out_max_packet: Option<usize>,
}

/// Per-chip (per-CE) NAND capacity in MiB, keyed by 8-hex flash ID prefix.
///
/// Mirrors ChipGenius's NAND device-code table (`0x423ca7`), which keys mainly
/// on byte 1 (`Mid$(flash_id, 3, 2)`) with a few sub-checks on byte 0 and
/// bytes 2..4. The total capacity is always derived from NAND data
/// (`per_chip * CE * channel`); it must never fall back to SCSI READ CAPACITY
/// because that is controlled by the drive firmware and is unreliable when
/// detecting fake-capacity drives.
pub fn nand_capacity_mb(prefix: &str) -> Option<u64> {
    let upper = prefix.trim().to_ascii_uppercase();
    if upper.len() < 4 || !upper.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let b0 = &upper[0..2];
    let b1 = &upper[2..4];
    let b23 = upper.get(4..8).unwrap_or("");
    let mb = match b1 {
        "33" | "43" | "53" | "73" => 0x10,
        "08" | "35" | "45" | "55" | "75" => 0x20,
        "07" | "36" | "46" | "56" | "66" | "76" | "81" | "91" | "9E" | "A0" | "C0" | "D0"
        | "F0" | "F2" => 0x40,
        "01" | "27" | "39" | "49" | "59" | "72" | "74" | "79" | "A1" | "B1" | "C1" | "D1"
        | "F1" => 0x80,
        "20" | "26" | "31" | "41" | "51" | "71" | "BA" | "CA" | "DA" | "DB" => 0x100,
        "AC" | "BC" | "CC" => 0x200,
        "38" | "B3" | "C3" => 0x400,
        "A5" | "B5" | "C5" | "D5" | "E5" => 0x800,
        "44" | "A7" | "B7" | "E7" => 0x1000,
        "2D" | "4D" | "64" | "AE" | "D9" | "EE" | "5A" => 0x2000,
        "6D" | "84" | "A8" => 0x4000,
        "A4" | "C8" => 0x8000,
        "3E" | "4E" | "C4" => 0x10000,
        "D4" => 0x20000,
        "E4" => 0x40000,
        "98" => {
            if b0 == "98" {
                0x80
            } else {
                0x2AC0
            }
        }
        "3C" => {
            if b23 == "A992" {
                0x4000
            } else {
                0x8000
            }
        }
        "48" => {
            if b0 == "45" {
                0x1000
            } else {
                0x800
            }
        }
        "4A" => {
            if b0 == "AA" {
                0x2000
            } else {
                0x4000
            }
        }
        "68" => {
            if b0 == "45" {
                0x2000
            } else {
                0x1000
            }
        }
        "78" => {
            if b23 == "054F" {
                0x2AC0
            } else if b23 == "044F" {
                0x1560
            } else {
                0x80
            }
        }
        "88" => {
            if b23 == "243B" {
                0x1800
            } else {
                0x2000
            }
        }
        "A3" => {
            if b23 == "99CE" {
                0x4000
            } else {
                0x400
            }
        }
        "AA" => {
            if b23 == "AAAA" {
                return None;
            }
            0x100
        }
        "D3" => {
            if b23 == "84E5" {
                0x800
            } else {
                0x400
            }
        }
        "DC" => {
            if b23 == "8625" {
                0x800
            } else {
                0x200
            }
        }
        "CE" | "DE" => {
            if b0 == "AA" {
                0x1000
            } else if b23 == "9CB2" {
                0x800
            } else {
                0x2000
            }
        }
        "C7" | "D7" => {
            if b23 == "9582" {
                0x4000
            } else if b0 == "AA" {
                0x800
            } else {
                0x1000
            }
        }
        "3A" | "4C" => {
            if b0 == "45" && b23 == "9732" {
                0x8000
            } else {
                0x4000
            }
        }
        "28" => {
            if b0 == "45" {
                return None;
            }
            0x40
        }
        "29" => {
            if b0 == "45" {
                return None;
            }
            0x20
        }
        _ => return None,
    };
    Some(mb)
}

fn nand_capacity_display(prefix: &str, ce_count: u32, channel_factor: u32) -> Option<String> {
    let per_chip_mb = nand_capacity_mb(prefix)?;
    let ce = ce_count.max(1) as u64;
    let channels = channel_factor.max(1) as u64;
    let total_mb = per_chip_mb.checked_mul(ce)?.checked_mul(channels)?;
    if total_mb % 1024 == 0 {
        Some(format!("{}GB", total_mb / 1024))
    } else {
        Some(format!("{total_mb}MB"))
    }
}

/// Format a byte count as GiB with two decimal places.
pub fn format_gib(bytes: u64) -> String {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    format!("{:.2} GiB", bytes as f64 / GIB)
}

fn ce_label(ce_count: u32, channel_factor: u32) -> String {
    if channel_factor >= 2 {
        format!("{ce_count}CE/Dual Channel")
    } else {
        format!("{ce_count}CE/Single Channel")
    }
}

fn hex_bytes(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

fn build_flash_info(
    flash_id: &[u8],
    ce_count: u32,
    channel_factor: u32,
    db: Option<&Database>,
) -> FlashInfo {
    let id_hex = hex_bytes(flash_id);
    let prefix = id_hex.get(..8).unwrap_or(&id_hex).to_string();
    let vendor = flash_id
        .first()
        .map(|byte| alcor_flash_vendor(*byte))
        .unwrap_or("Unknown")
        .to_string();
    let label = ce_label(ce_count, channel_factor);
    let capacity = nand_capacity_display(&prefix, ce_count, channel_factor);
    let capacity_display = capacity.as_deref().unwrap_or("Unknown");

    let entry = db.and_then(|database| database.lookup_flash(&id_hex));
    if let Some(entry) = entry {
        let part = entry.select_part(ce_count);
        let part_number = part.map(|part| part.part_number.to_string());
        let part_display = part_number.as_deref().unwrap_or("Unknown");
        let line = format!(
            "{id_hex} - {vendor} {part_display} - {label} [{}-{}] -> Total Capacity = {capacity_display}",
            entry.kind, entry.page_size
        );
        FlashInfo {
            flash_id: id_hex,
            prefix,
            vendor,
            part_number,
            ce_count,
            ce_label: label,
            kind: Some(entry.kind.to_string()),
            page_size: Some(entry.page_size.to_string()),
            capacity,
            database_matched: true,
            line,
        }
    } else {
        let line = format!("{id_hex} - {vendor} - {label} -> Total Capacity = {capacity_display}");
        FlashInfo {
            flash_id: id_hex,
            prefix,
            vendor,
            part_number: None,
            ce_count,
            ce_label: label,
            kind: None,
            page_size: None,
            capacity,
            database_matched: false,
            line,
        }
    }
}

/// Vendor-probe selection policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VendorProbeSelection {
    /// Choose the vendor probe from the database row (VID/PID -> chip vendor).
    #[default]
    Auto,
    /// Do not run any vendor-specific SCSI probe.
    None,
    /// Force a specific vendor probe.
    Family(VendorFamily),
}

/// Probe a device and assemble the full report.
///
/// INQUIRY/READ CAPACITY failures and vendor-probe failures are recorded in the
/// report instead of aborting the whole operation. When `vendor_probe` is false,
/// vendor-specific SCSI commands are skipped.
pub async fn probe_device<T: UsbTransport>(
    transport: &mut T,
    details: &DeviceDetails,
    db: Option<&Database>,
    vendor_probe: bool,
) -> DeviceReport {
    let selection = if vendor_probe {
        VendorProbeSelection::Auto
    } else {
        VendorProbeSelection::None
    };
    probe_device_with_options(transport, details, db, selection).await
}

async fn run_vendor_probe<T: UsbTransport>(
    family: VendorFamily,
    is918_variant: Option<Is918Variant>,
    is_superspeed: bool,
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
) -> Result<VendorProbeResult, String> {
    match family {
        VendorFamily::Alcor => probe_alcor(bot, transport, ep_out, ep_in)
            .await
            .map(|probe| {
                let part = probe.chip_part.clone();
                VendorProbeResult {
                    family: VendorFamily::Alcor,
                    controller_vendor: VendorFamily::Alcor.controller_vendor().to_string(),
                    controller_part: Some(part.clone()),
                    controller_part_number: Some(format!(
                        "{} [{:04X}] - F/W {:04X}",
                        part, probe.chip_code, probe.firmware
                    )),
                    chip_code: Some(format!("{:04X}", probe.chip_code)),
                    firmware: Some(format!("{:04X}", probe.firmware)),
                    ce_count: probe.flash_ids.len() as u32,
                    channel_factor: 1,
                    flash_ids: probe.flash_ids.into_iter().map(|id| id.to_vec()).collect(),
                }
            })
            .map_err(|err| err.to_string()),
        VendorFamily::Phison => probe_phison(bot, transport, ep_out, ep_in)
            .await
            .map(|probe| {
                let part = probe.info.controller_part.clone();
                VendorProbeResult {
                    family: VendorFamily::Phison,
                    controller_vendor: VendorFamily::Phison.controller_vendor().to_string(),
                    controller_part: Some(part.clone()),
                    controller_part_number: Some(part),
                    chip_code: Some(format!(
                        "{:04X}",
                        probe.info.model_high as u16 * 256 + probe.info.suffix as u16
                    )),
                    firmware: None,
                    ce_count: if probe.flash_ids.is_empty() { 0 } else { 1 },
                    channel_factor: 1,
                    flash_ids: probe.flash_ids.into_iter().map(|id| id.to_vec()).collect(),
                }
            })
            .map_err(|err| err.to_string()),
        VendorFamily::Chipsbank => probe_chipsbank(bot, transport, ep_out, ep_in)
            .await
            .map(|probe| {
                let part = format!("CBM{}", probe.info.model);
                VendorProbeResult {
                    family: VendorFamily::Chipsbank,
                    controller_vendor: VendorFamily::Chipsbank.controller_vendor().to_string(),
                    controller_part: Some(part.clone()),
                    controller_part_number: Some(part),
                    chip_code: None,
                    firmware: None,
                    ce_count: probe.ce_count,
                    channel_factor: probe.channel_factor,
                    flash_ids: probe.flash_ids,
                }
            })
            .map_err(|err| err.to_string()),
        VendorFamily::Smi => probe_smi(bot, transport, ep_out, ep_in)
            .await
            .map(|probe| {
                let part = probe.info.model.clone();
                let firmware = if probe.info.version.is_empty() {
                    None
                } else {
                    Some(probe.info.version.clone())
                };
                let part_number = match &firmware {
                    Some(version) => format!("{part} - {version}"),
                    None => part.clone(),
                };
                VendorProbeResult {
                    family: VendorFamily::Smi,
                    controller_vendor: VendorFamily::Smi.controller_vendor().to_string(),
                    controller_part: Some(part),
                    controller_part_number: Some(part_number),
                    chip_code: None,
                    firmware,
                    ce_count: probe.ce_count,
                    channel_factor: probe.channel_factor,
                    flash_ids: probe.flash_ids,
                }
            })
            .map_err(|err| err.to_string()),
        VendorFamily::Ite => probe_ite(bot, transport, ep_out, ep_in)
            .await
            .map(|probe| {
                let part = probe.info.controller_part.clone();
                VendorProbeResult {
                    family: VendorFamily::Ite,
                    controller_vendor: VendorFamily::Ite.controller_vendor().to_string(),
                    controller_part: Some(part.clone()),
                    controller_part_number: Some(part),
                    chip_code: None,
                    firmware: None,
                    ce_count: probe.ce_count,
                    channel_factor: probe.channel_factor,
                    flash_ids: probe.flash_ids,
                }
            })
            .map_err(|err| err.to_string()),
        VendorFamily::Micov => probe_micov(bot, transport, ep_out, ep_in)
            .await
            .map(|probe| {
                let part = probe.info.controller_part.clone();
                VendorProbeResult {
                    family: VendorFamily::Micov,
                    controller_vendor: VendorFamily::Micov.controller_vendor().to_string(),
                    controller_part: part.clone(),
                    controller_part_number: part,
                    chip_code: Some(format!("{:02X}", probe.info.controller_code)),
                    firmware: Some(probe.info.version.clone()),
                    ce_count: probe.ce_count,
                    channel_factor: probe.channel_factor,
                    flash_ids: probe.flash_ids,
                }
            })
            .map_err(|err| err.to_string()),
        VendorFamily::Innostor => probe_innostor(bot, transport, ep_out, ep_in)
            .await
            .map(|probe| {
                let part = probe.info.controller_part.clone();
                VendorProbeResult {
                    family: VendorFamily::Innostor,
                    controller_vendor: VendorFamily::Innostor.controller_vendor().to_string(),
                    controller_part: Some(part.clone()),
                    controller_part_number: Some(part),
                    chip_code: Some(format!("{:02X}", probe.info.first_byte)),
                    firmware: probe.firmware,
                    ce_count: probe.ce_count,
                    channel_factor: probe.channel_factor,
                    flash_ids: probe.flash_ids,
                }
            })
            .map_err(|err| err.to_string()),
        VendorFamily::Sss => probe_sss(bot, transport, ep_out, ep_in)
            .await
            .map(|probe| {
                let part = probe.info.controller_part.clone();
                VendorProbeResult {
                    family: VendorFamily::Sss,
                    controller_vendor: VendorFamily::Sss.controller_vendor().to_string(),
                    controller_part: Some(part.clone()),
                    controller_part_number: Some(part),
                    chip_code: Some(format!("{:02X}", probe.info.code)),
                    firmware: None,
                    ce_count: probe.ce_count,
                    channel_factor: probe.channel_factor,
                    flash_ids: probe.flash_ids,
                }
            })
            .map_err(|err| err.to_string()),
        VendorFamily::Skymedi => probe_skymedi(bot, transport, ep_out, ep_in)
            .await
            .map(|probe| {
                let part = probe.info.controller_part.clone();
                VendorProbeResult {
                    family: VendorFamily::Skymedi,
                    controller_vendor: VendorFamily::Skymedi.controller_vendor().to_string(),
                    controller_part: Some(part.clone()),
                    controller_part_number: Some(part),
                    chip_code: Some(format!("{:04X}", probe.info.code)),
                    firmware: None,
                    ce_count: probe.ce_count,
                    channel_factor: probe.channel_factor,
                    flash_ids: probe.flash_ids,
                }
            })
            .map_err(|err| err.to_string()),
        VendorFamily::FirstChip => {
            probe_firstchip_with_speed(bot, transport, ep_out, ep_in, is_superspeed)
                .await
                .map(|probe| {
                    let part = probe.info.controller_part.clone();
                    VendorProbeResult {
                        family: VendorFamily::FirstChip,
                        controller_vendor: VendorFamily::FirstChip.controller_vendor().to_string(),
                        controller_part: Some(part.clone()),
                        controller_part_number: Some(part),
                        chip_code: None,
                        firmware: None,
                        ce_count: probe.ce_count,
                        channel_factor: probe.channel_factor,
                        flash_ids: probe.flash_ids,
                    }
                })
                .map_err(|err| err.to_string())
        }
        VendorFamily::Is918 => {
            let res = match is918_variant {
                Some(Is918Variant::Ga) => probe_is918m_ga(bot, transport, ep_out, ep_in).await,
                Some(Is918Variant::Bw) => probe_is918_bw(bot, transport, ep_out, ep_in).await,
                Some(Is918Variant::Asolid) => {
                    probe_is918_asolid(bot, transport, ep_out, ep_in, false).await
                }
                Some(Is918Variant::Is919) => {
                    probe_is918_asolid(bot, transport, ep_out, ep_in, true).await
                }
                None => match probe_is918_bw(bot, transport, ep_out, ep_in).await {
                    Ok(probe) => Ok(probe),
                    Err(_) => match probe_is918m_ga(bot, transport, ep_out, ep_in).await {
                        Ok(probe) => Ok(probe),
                        Err(_) => probe_is918_asolid(bot, transport, ep_out, ep_in, false).await,
                    },
                },
            };
            res.map(|probe| {
                let part = probe.controller_part.clone();
                let part_number = match &probe.firmware {
                    Some(fw) => format!("{part} - {fw}"),
                    None => part.clone(),
                };
                VendorProbeResult {
                    family: VendorFamily::Is918,
                    controller_vendor: probe.controller_vendor.to_string(),
                    controller_part: Some(part),
                    controller_part_number: Some(part_number),
                    chip_code: None,
                    firmware: probe.firmware,
                    ce_count: probe.ce_count,
                    channel_factor: probe.channel_factor,
                    flash_ids: probe.flash_ids,
                }
            })
            .map_err(|err| err.to_string())
        }
        VendorFamily::ICreate => probe_icreate(bot, transport, ep_out, ep_in)
            .await
            .map(|probe| {
                let part = probe.controller_part.clone();
                VendorProbeResult {
                    family: VendorFamily::ICreate,
                    controller_vendor: VendorFamily::ICreate.controller_vendor().to_string(),
                    controller_part: Some(part.clone()),
                    controller_part_number: Some(part),
                    chip_code: None,
                    firmware: None,
                    ce_count: probe.ce_count,
                    channel_factor: probe.channel_factor,
                    flash_ids: probe.flash_ids,
                }
            })
            .map_err(|err| err.to_string()),
        VendorFamily::SiliconGo => probe_silicongo(bot, transport, ep_out, ep_in)
            .await
            .map(|probe| {
                let part = probe.controller_part.clone();
                VendorProbeResult {
                    family: VendorFamily::SiliconGo,
                    controller_vendor: VendorFamily::SiliconGo.controller_vendor().to_string(),
                    controller_part: Some(part.clone()),
                    controller_part_number: Some(part),
                    chip_code: None,
                    firmware: None,
                    ce_count: probe.ce_count,
                    channel_factor: probe.channel_factor,
                    flash_ids: probe.flash_ids,
                }
            })
            .map_err(|err| err.to_string()),
        VendorFamily::Netac => probe_netac(bot, transport, ep_out, ep_in)
            .await
            .map(|probe| {
                let part = probe.controller_part.clone();
                let part_number = match &probe.version {
                    Some(ver) => format!("{part} - {ver}"),
                    None => part.clone(),
                };
                VendorProbeResult {
                    family: VendorFamily::Netac,
                    controller_vendor: VendorFamily::Netac.controller_vendor().to_string(),
                    controller_part: Some(part),
                    controller_part_number: Some(part_number),
                    chip_code: None,
                    firmware: probe.version,
                    ce_count: probe.ce_count,
                    channel_factor: probe.channel_factor,
                    flash_ids: probe.flash_ids,
                }
            })
            .map_err(|err| err.to_string()),
        other => Err(format!(
            "vendor probe for {} is not implemented in this build",
            other.id()
        )),
    }
}

/// Build ChipGenius's ordered fallback cascade (`0x4a34cd`..`0x4a878b`).
fn chipgenius_fallback_candidates(
    details: &DeviceDetails,
    inquiry: Option<&InquiryInfo>,
) -> Vec<VendorFamily> {
    let vid = format!("{:04X}", details.vendor_id);
    let pid = format!("{:04X}", details.product_id);
    let bcd = format!("{:04X}", details.device_version);
    let rev = inquiry.map(|i| i.revision.as_str()).unwrap_or("");
    let inq_vendor = inquiry.map(|i| i.vendor.as_str()).unwrap_or("");
    let inq_product = inquiry.map(|i| i.product.as_str()).unwrap_or("");
    let rev4 = rev.get(..4).unwrap_or(rev);

    let mut candidates = Vec::new();
    if rev == "3.00" || (rev.starts_with("2.") && rev.as_bytes().get(3) == Some(&b'0')) {
        candidates.push(VendorFamily::Micov);
    }
    if rev4 == "5.00" || rev4 == "4.00" {
        candidates.push(VendorFamily::Chipsbank);
    }
    if rev.starts_with("7.7")
        || rev.starts_with("8.")
        || matches!(
            bcd.as_str(),
            "0102" | "0103" | "0104" | "0105" | "0106" | "0107" | "010B"
        )
    {
        candidates.push(VendorFamily::Alcor);
    }
    if rev4 == "1.21" || rev4 == "1.27" || matches!(vid.as_str(), "BA57" | "23A9") || pid == "EF18" {
        candidates.push(VendorFamily::SiliconGo);
    }
    if matches!(bcd.as_str(), "0000" | "0200" | "13C6" | "1ADA")
        || vid == "1516"
        || matches!(rev4, "8.20" | "1.01" | "1.02")
        || inq_vendor.eq_ignore_ascii_case("SKYMEDI")
    {
        candidates.push(VendorFamily::Skymedi);
    }
    if matches!(
        bcd.as_str(),
        "1800" | "0B00" | "000B" | "0A00" | "000A" | "020A" | "0001" | "0100" | "1075"
    ) || vid == "1F75"
    {
        candidates.push(VendorFamily::Innostor);
    }
    if inq_vendor == "Netac" && inq_product.starts_with("OnlyDisk") {
        candidates.push(VendorFamily::Netac);
    }
    // ChipGenius always attempts FirstChip at the end of its fallback cascade.
    candidates.push(VendorFamily::FirstChip);
    candidates
}

/// Probe a device using an explicit vendor-probe selection policy.
pub async fn probe_device_with_options<T: UsbTransport>(
    transport: &mut T,
    details: &DeviceDetails,
    db: Option<&Database>,
    selection: VendorProbeSelection,
) -> DeviceReport {
    let mut bot = Bot::new();
    let mut inquiry: Option<InquiryInfo> = None;
    let mut capacity: Option<CapacityInfo> = None;
    let mut scsi_errors: Vec<String> = Vec::new();
    let mut vendor_result: Option<VendorProbeResult> = None;
    let mut vendor_probe_error: Option<String> = None;

    let vendor_id = format!("{:04X}", details.vendor_id);
    let product_id = format!("{:04X}", details.product_id);
    let usb_match = db.and_then(|database| database.match_usb(&vendor_id, &product_id));
    let db_family = usb_match
        .map(|entry| VendorFamily::detect_from_database(&entry.chip_vendor, &entry.chip_model))
        .unwrap_or(VendorFamily::Unknown);

    let endpoints = details.bulk_out_endpoint.zip(details.bulk_in_endpoint);

    if let Some((ep_out, ep_in)) = endpoints {
        match scsi_inquiry(&mut bot, transport, ep_out, ep_in).await {
            Ok(info) => inquiry = Some(info),
            Err(err) => scsi_errors.push(format!("INQUIRY: {err}")),
        }
        match scsi_read_capacity(&mut bot, transport, ep_out, ep_in).await {
            Ok(info) => capacity = Some(info),
            Err(err) => scsi_errors.push(format!("READ CAPACITY: {err}")),
        }
        if selection != VendorProbeSelection::None && details.interface_class == 0x08 {
            let is_superspeed = matches!(
                details.speed,
                Some(UsbSpeed::SuperSpeed | UsbSpeed::SuperSpeedPlus)
            );
            match selection {
                VendorProbeSelection::Family(family) => {
                    match run_vendor_probe(
                        family,
                        None,
                        is_superspeed,
                        &mut bot,
                        transport,
                        ep_out,
                        ep_in,
                    )
                    .await
                    {
                        Ok(result) => vendor_result = Some(result),
                        Err(err) => vendor_probe_error = Some(err),
                    }
                }
                VendorProbeSelection::Auto => {
                    let mut tried: Vec<VendorFamily> = Vec::new();
                    let mut primary_error: Option<String> = None;

                    // 1. ChipGenius runs extended INQUIRY (0x4b74cb) first.
                    if let Ok(response) =
                        scsi_extended_inquiry(&mut bot, transport, ep_out, ep_in).await
                    {
                        let ext_family = VendorFamily::detect_from_extended_inquiry(&response);
                        if ext_family != VendorFamily::Unknown {
                            let is918_variant = if ext_family == VendorFamily::Is918 {
                                VendorFamily::extended_inquiry_is918_variant(&response)
                            } else {
                                None
                            };
                            tried.push(ext_family);
                            match run_vendor_probe(
                                ext_family,
                                is918_variant,
                                is_superspeed,
                                &mut bot,
                                transport,
                                ep_out,
                                ep_in,
                            )
                            .await
                            {
                                Ok(result) => vendor_result = Some(result),
                                Err(err) => primary_error = Some(err),
                            }
                        }
                    }

                    // 2. If extended INQUIRY did not succeed, try the database vendor hint.
                    if vendor_result.is_none()
                        && db_family != VendorFamily::Unknown
                        && !tried.contains(&db_family)
                    {
                        tried.push(db_family);
                        match run_vendor_probe(
                            db_family,
                            None,
                            is_superspeed,
                            &mut bot,
                            transport,
                            ep_out,
                            ep_in,
                        )
                        .await
                        {
                            Ok(result) => vendor_result = Some(result),
                            Err(err) => {
                                if primary_error.is_none() {
                                    primary_error = Some(err);
                                }
                            }
                        }
                    }

                    // 3. Otherwise walk ChipGenius's fallback cascade (0x4a34cd..0x4a878b).
                    if vendor_result.is_none() {
                        for candidate in
                            chipgenius_fallback_candidates(details, inquiry.as_ref())
                        {
                            if tried.contains(&candidate) {
                                continue;
                            }
                            tried.push(candidate);
                            match run_vendor_probe(
                                candidate,
                                None,
                                is_superspeed,
                                &mut bot,
                                transport,
                                ep_out,
                                ep_in,
                            )
                            .await
                            {
                                Ok(result) => {
                                    vendor_result = Some(result);
                                    break;
                                }
                                Err(err) => {
                                    if primary_error.is_none() {
                                        primary_error = Some(err);
                                    }
                                }
                            }
                        }
                    }

                    if vendor_result.is_none() {
                        vendor_probe_error = primary_error;
                    }
                }
                VendorProbeSelection::None => {}
            }
        }
    }

    let protocol_version = format!(
        "{:x}.{:02x}",
        details.usb_version >> 8,
        details.usb_version & 0xFF
    );
    let speed = details
        .speed
        .map(|speed| speed.label().to_string())
        .unwrap_or_else(|| "Unknown".to_string());

    let device_type = if details.interface_class == 0x08
        || (details.interface_class == 0 && details.device_class == 0x08)
    {
        "Mass Storage Device".to_string()
    } else {
        let class = if details.interface_class != 0 {
            details.interface_class
        } else {
            details.device_class
        };
        format!("Class {class:02X} Device")
    };

    let description_id = inquiry
        .as_ref()
        .map(|info| format!("{} {}", info.vendor, info.product))
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
        .or_else(|| {
            details
                .usb_product
                .as_ref()
                .map(|text| text.trim().to_string())
                .filter(|text| !text.is_empty())
        });
    let description = match description_id {
        Some(id) => format!("USB Mass Storage Device({id})"),
        None => "USB Mass Storage Device".to_string(),
    };

    let reported_capacity = capacity.map(|cap| format_gib(cap.capacity_bytes));

    let mut flashes = Vec::new();
    let mut controller_vendor = None;
    let mut controller_part = None;
    let mut controller_part_number = None;
    let mut chip_code_hex = None;
    let mut firmware_hex = None;

    if let Some(result) = &vendor_result {
        controller_vendor = Some(result.controller_vendor.clone());
        controller_part = result.controller_part.clone();
        controller_part_number = result.controller_part_number.clone();
        chip_code_hex = result.chip_code.clone();
        firmware_hex = result.firmware.clone();
        let ce_count = if result.ce_count > 0 {
            result.ce_count
        } else {
            result.flash_ids.len() as u32
        };
        for flash_id in &result.flash_ids {
            flashes.push(build_flash_info(
                flash_id,
                ce_count,
                result.channel_factor,
                db,
            ));
        }
    } else if selection != VendorProbeSelection::None {
        // Even when no vendor-specific probe exists/runs, the database row can
        // still identify the controller vendor/model from VID/PID.
        if let Some(entry) = usb_match {
            if !entry.chip_vendor.trim().is_empty() {
                controller_vendor = Some(entry.chip_vendor.to_string());
            }
            if !entry.chip_model.trim().is_empty() {
                controller_part = Some(entry.chip_model.to_string());
                controller_part_number = Some(entry.chip_model.to_string());
            }
        }
    }

    let database_matched = usb_match.is_some();
    let probe_family = vendor_result.as_ref().map(|result| result.family).or_else(|| {
        if selection == VendorProbeSelection::None {
            None
        } else if let VendorProbeSelection::Family(family) = selection {
            Some(family)
        } else if db_family != VendorFamily::Unknown {
            Some(db_family)
        } else {
            None
        }
    });

    let manufacturer = inquiry.as_ref().map(|info| info.vendor.clone());
    let product_model = inquiry.as_ref().map(|info| info.product.clone());
    let product_revision = inquiry.as_ref().map(|info| info.revision.clone());

    let primary = flashes.first();
    let flash_id = primary.map(|flash| flash.flash_id.clone());
    let flash_vendor = primary.map(|flash| flash.vendor.clone());
    let flash_part_number = primary.and_then(|flash| flash.part_number.clone());
    let flash_ce_label = primary.map(|flash| flash.ce_label.clone());
    let flash_kind = primary.and_then(|flash| flash.kind.clone());
    let flash_page_size = primary.and_then(|flash| flash.page_size.clone());
    let flash_capacity = primary.and_then(|flash| flash.capacity.clone());
    let flash_line = primary.map(|flash| flash.line.clone());

    let scsi_error = if scsi_errors.is_empty() {
        None
    } else {
        Some(scsi_errors.join("; "))
    };

    let power_unit_ma = if matches!(
        details.speed,
        Some(UsbSpeed::SuperSpeed | UsbSpeed::SuperSpeedPlus)
    ) {
        8
    } else {
        2
    };

    DeviceReport {
        description,
        device_type,
        protocol_version,
        speed,
        max_current_ma: details.max_power_raw.map(|raw| raw as u32 * power_unit_ma),
        vendor_id,
        product_id,
        serial_number: details.usb_serial.clone().unwrap_or_default(),
        device_vendor: details.usb_manufacturer.clone().unwrap_or_default(),
        device_name: details.usb_product.clone().unwrap_or_default(),
        device_revision: format!("{:04X}", details.device_version),
        manufacturer,
        product_model,
        product_revision,
        controller_vendor,
        controller_part,
        controller_part_number,
        chip_code: chip_code_hex,
        firmware: firmware_hex,
        flashes,
        flash_id,
        flash_vendor,
        flash_part_number,
        flash_ce_label,
        flash_kind,
        flash_page_size,
        flash_capacity,
        flash_line,
        reported_capacity_bytes: capacity.map(|cap| cap.capacity_bytes),
        reported_capacity,
        database_matched,
        vendor_family: probe_family.map(|family| family.id().to_string()),
        vendor_probe_error,
        scsi_error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bot::{parse_capacity, CBW_LEN, CSW_LEN, CSW_SIGNATURE};
    use crate::database::Database;
    use crate::report::{render_report_text, report_to_json};
    use crate::transport::{ControlInRequest, TransportError};
    use std::collections::VecDeque;

    fn pad_512(prefix: &[u8]) -> Vec<u8> {
        let mut out = vec![0u8; 512];
        out[..prefix.len()].copy_from_slice(prefix);
        out
    }

    fn inquiry_response() -> Vec<u8> {
        vec![
            0x00, 0x80, 0x04, 0x02, 0x1f, 0x00, 0x00, 0x00, 0x47, 0x65, 0x6e, 0x65, 0x72, 0x69,
            0x63, 0x20, 0x46, 0x6c, 0x61, 0x73, 0x68, 0x20, 0x44, 0x69, 0x73, 0x6b, 0x20, 0x20,
            0x20, 0x20, 0x20, 0x20, 0x38, 0x2e, 0x30, 0x37,
        ]
    }

    fn capacity_response() -> Vec<u8> {
        vec![0x00, 0x78, 0x07, 0xff, 0x00, 0x00, 0x02, 0x00]
    }

    fn id_response() -> Vec<u8> {
        pad_512(&[
            0x00, 0x78, 0x08, 0x00, 0xef, 0x01, 0xa1, 0x00, 0x00, 0x00, 0x00, 0xa2, 0x00, 0x00,
            0x00, 0x00, 0xa3, 0x00, 0x01, 0xa4, 0x00, 0x00, 0x00, 0x00, 0x00, 0xa5, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x01, 0xa6, 0x00, 0x00, 0xa7, 0x00, 0x00, 0xa8, 0x01, 0xa9, 0x00,
            0x00, 0xaa, 0x01, 0xcc, 0x00, 0xab, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00,
            0x50, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ])
    }

    fn firmware_response() -> Vec<u8> {
        pad_512(&[
            0x00, 0x00, 0x98, 0x01, 0x04, 0x02, 0xfa, 0x00, 0x4a, 0xef, 0x01, 0xcc, 0x01, 0x40,
            0x00, 0x00, 0x4a, 0x00, 0x00, 0x40, 0x22, 0x00, 0x0c, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x4f, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x48, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x4e, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ])
    }

    fn flash_response() -> Vec<u8> {
        let mut data = vec![0u8; 512];
        let block0 = [
            0x98, 0xde, 0x94, 0x93, 0x76, 0x50, 0xfd, 0xe4, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x90, 0x90,
        ];
        data[..16].copy_from_slice(&block0);
        for block in 1..8 {
            data[block * 16..block * 16 + 6].copy_from_slice(&[0xFF; 6]);
        }
        data
    }

    fn two_block_flash_response() -> Vec<u8> {
        let mut data = flash_response();
        // Second valid block sharing prefix 98DE9493.
        data[16..22].copy_from_slice(&[0x98, 0xDE, 0x94, 0x93, 0x76, 0x51]);
        data
    }

    fn sample_db() -> Database {
        let text = r#"
format_version = 1
date = "2019-12-29"
[[usb]]
vid = "058F"
pid = "*"
chip_vendor = "Alcor(安国)"
chip_model = "AU6989"
brand_vendor = "Generic"
description = "Flash Disk"
tool_version = "2.0"
[[flash]]
flash_id = "98DE9493"
kind = "MLC"
page_size = "16K"
parts = [{ ce = 1, part = "TC58TEG6DDLTA00" }, { ce = 2, part = "TH58TEG7DDLBA4C" }]
"#;
        crate::database::parse_toml_database(text).unwrap()
    }

    fn sample_details() -> DeviceDetails {
        DeviceDetails {
            vendor_id: 0x058F,
            product_id: 0x6387,
            usb_version: 0x0200,
            device_version: 0x0101,
            device_class: 0,
            device_subclass: 0,
            device_protocol: 0,
            speed: Some(UsbSpeed::High),
            usb_manufacturer: Some("Generic".into()),
            usb_product: Some("Mass Storage".into()),
            usb_serial: Some("F7904119".into()),
            interface_number: 0,
            interface_class: 0x08,
            interface_subclass: 0x06,
            interface_protocol: 0x50,
            max_power_raw: Some(100),
            bulk_out_endpoint: Some(0x01),
            bulk_in_endpoint: Some(0x82),
            bulk_in_max_packet: Some(512),
            bulk_out_max_packet: Some(512),
        }
    }

    #[derive(Clone)]
    struct MockTransport {
        pending_in: VecDeque<Vec<u8>>,
        commands: Vec<Vec<u8>>,
        flash: Vec<u8>,
        fail_vendor: bool,
        smi_sm3267: bool,
        smi_sm3265: bool,
    }

    impl MockTransport {
        fn new() -> Self {
            Self {
                pending_in: VecDeque::new(),
                commands: Vec::new(),
                flash: flash_response(),
                fail_vendor: false,
                smi_sm3267: false,
                smi_sm3265: false,
            }
        }

        fn smi_extended_inquiry() -> Vec<u8> {
            let mut data = vec![0u8; crate::bot::EXTENDED_INQUIRY_LEN];
            data[5..8].copy_from_slice(b"smi");
            data[0x35..0x38].copy_from_slice(b"smi");
            data
        }

        fn smi_sm3267_call1() -> Vec<u8> {
            let mut data = vec![0u8; 512];
            data[0x4D..0x4D + 8].copy_from_slice(b"SM3267AE");
            data
        }

        fn smi_sm3267_call3() -> Vec<u8> {
            let mut data = vec![0u8; 512];
            data[0x190..0x190 + 14].copy_from_slice(b"ISP 170110-0AE");
            data[0x1AE..0x1AE + 8].copy_from_slice(b"SM3267AE");
            data
        }

        fn smi_sm3267_call4() -> Vec<u8> {
            let mut data = vec![0u8; 512];
            for slot in 0..4 {
                let base = 0x30 + 0x20 * slot;
                data[base..base + 6].copy_from_slice(&[0x98, 0xD7, 0xA0, 0x32, 0x76, 0xD6]);
            }
            data[0x110..0x116].copy_from_slice(&[0x48, 0x1D, 0xFF, 0xFF, 0xFF, 0xFF]);
            data
        }

        fn smi_sm3265_call1() -> Vec<u8> {
            let mut data = vec![0u8; 512];
            data[0x4D..0x4D + 8].copy_from_slice(b"SM3265AB");
            data
        }

        fn smi_sm3265_call3() -> Vec<u8> {
            let mut data = vec![0u8; 512];
            data[0x190..0x190 + 14].copy_from_slice(b"ISP 210224-C01");
            data[0x1AE..0x1AE + 8].copy_from_slice(b"SM3265AB");
            data
        }

        fn smi_sm3265_call4() -> Vec<u8> {
            let mut data = vec![0u8; 512];
            data[0x30..0x36].copy_from_slice(&[0x2C, 0xA4, 0x08, 0x32, 0xA1, 0x04]);
            data
        }

        fn smi_inquiry() -> Vec<u8> {
            let mut data = vec![0u8; 36];
            data[8..16].copy_from_slice(b"SMI     ");
            data[16..32].copy_from_slice(b"USB DISK        ");
            data[32..36].copy_from_slice(b"1100");
            data
        }

        fn smi_sm3265_inquiry() -> Vec<u8> {
            let mut data = vec![0u8; 36];
            data[8..16].copy_from_slice(b"Verbatim");
            data[16..32].copy_from_slice(b"STORE N GO      ");
            data[32..36].copy_from_slice(b"1100");
            data
        }

        fn response_for(&self, cdb: &[u8]) -> (Vec<u8>, u8) {
            // ITE uses a standard INQUIRY with allocation 0xB4; distinguish it
            // from the initial 36-byte SCSI INQUIRY.
            if cdb.first() == Some(&0x12) && cdb.get(4) == Some(&0xB4) {
                let mut data = vec![0u8; 0xB4];
                data[0x24..0x34].copy_from_slice(b"Utff 167 311 1.0");
                return (data, 0);
            }
            if cdb.first() == Some(&0x12)
                && cdb.get(4) == Some(&crate::bot::EXTENDED_INQUIRY_ALLOCATION)
            {
                if self.smi_sm3267 || self.smi_sm3265 {
                    return (Self::smi_extended_inquiry(), 0);
                }
                return (Vec::new(), 1);
            }
            if cdb.first() == Some(&0xFC) {
                if cdb.get(12..16) == Some(b"INQU") {
                    let mut data = vec![0u8; 0x80];
                    data[0] = 0x02;
                    data[5] = 2; // record at 6 + 4*2 = 14; slot 1 holds NAND tag
                    data[6..10].copy_from_slice(b"INQU");
                    data[10..14].copy_from_slice(b"NAND");
                    let record = &mut data[14..30];
                    record[..8].copy_from_slice(b"Innostor");
                    record[8] = 6;
                    record[9..15].copy_from_slice(b"IS902E");
                    return (data, 0);
                }
                if cdb.get(12..16) == Some(b"NFTL") {
                    return (vec![1, 0x2A, 3, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 0);
                }
                if cdb.get(12..16) == Some(b"NAND") {
                    let mut data = vec![0u8; 0x200];
                    data[0] = 1; // stride
                    data[1] = 1; // CE count
                    data[4..10].copy_from_slice(&[0x2C, 0x64, 0x44, 0xB3, 0xAA, 0x55]);
                    return (data, 0);
                }
            }
            match (cdb.first().copied(), cdb.get(1).copied()) {
                (Some(0x00), _) => (Vec::new(), 0),
                (Some(0x12), _) if self.smi_sm3267 => (Self::smi_inquiry(), 0),
                (Some(0x12), _) if self.smi_sm3265 => (Self::smi_sm3265_inquiry(), 0),
                (Some(0x12), _) => (inquiry_response(), 0),
                (Some(0x25), _) => (capacity_response(), 0),
                (Some(0x9A), _) => {
                    if self.fail_vendor {
                        (Vec::new(), 1)
                    } else {
                        (id_response(), 0)
                    }
                }
                (Some(0xFA), Some(0x0E)) => (firmware_response(), 0),
                (Some(0xFA), Some(0x00)) => (self.flash.clone(), 0),
                (Some(0x06), Some(0x1D)) => (Vec::new(), 0),
                (Some(0x06), Some(0x05)) => {
                    let mut data = vec![0u8; crate::phison::PHISON_INFO_LEN];
                    data[0x17E] = 0x23;
                    data[0x17F] = 0x03;
                    (data, 0)
                }
                (Some(0x06), Some(0x56)) => {
                    let mut data = vec![0u8; crate::phison::PHISON_FLASH_LEN];
                    data[..6].copy_from_slice(&[0x2C, 0x64, 0x44, 0xB3, 0xAA, 0x55]);
                    (data, 0)
                }
                (Some(0xD3), _) => {
                    let mut data = vec![0u8; 512];
                    data[0] = 0x00;
                    data[2] = 0x00;
                    data[1] = 0x78;
                    data[3] = 0x78;
                    data[4] = b'2';
                    data[5] = 1;
                    data[6] = b'4';
                    data[7] = b'0';
                    (data, 0)
                }
                (Some(0xD6), Some(idx)) => {
                    let mut data = vec![0u8; 16];
                    if idx == 0 {
                        data[0] = 0x2C;
                        data[2] = 0x64;
                        data[4] = 0x44;
                        data[6] = 0xB3;
                        data[1] = 0xAA;
                    }
                    (data, 0)
                }
                (Some(0xFF), Some(0x02)) => (vec![0xB1; 16], 0),
                (Some(0xFF), Some(0x07)) | (Some(0xFF), Some(0x03)) => {
                    let mut data = vec![0u8; 512];
                    data[1..5].copy_from_slice(&[0x2C, 0x64, 0x44, 0xB3]);
                    data[5..7].copy_from_slice(&[0xAA, 0x55]);
                    (data, 0)
                }
                (Some(0xE3), _) => {
                    let mut data = vec![0u8; 128];
                    let a = b"CHIP     2090";
                    data[..a.len()].copy_from_slice(a);
                    let date = b"2012  09  10";
                    data[16..16 + date.len()].copy_from_slice(date);
                    (data, 0)
                }
                (Some(0xE6), _) => {
                    let mut data = vec![0u8; 128];
                    data[..4].copy_from_slice(&[0x2C, 0x64, 0x44, 0xB3]);
                    (data, 0)
                }
                (Some(0xF0), Some(0x04)) if self.smi_sm3267 => (Self::smi_sm3267_call1(), 0),
                (Some(0xF0), Some(0x04)) if self.smi_sm3265 => (Self::smi_sm3265_call1(), 0),
                (Some(0xF0), Some(0x04)) => {
                    let mut data = vec![0u8; 512];
                    let model = b"SM3257AA";
                    data[0x1AE..0x1AE + model.len()].copy_from_slice(model);
                    let ver = b"1.00";
                    data[0x190..0x190 + ver.len()].copy_from_slice(ver);
                    (data, 0)
                }
                (Some(0xF0), Some(0x2A)) if self.smi_sm3267 => (Self::smi_sm3267_call3(), 0),
                (Some(0xF0), Some(0x2A)) if self.smi_sm3265 => (Self::smi_sm3265_call3(), 0),
                (Some(0xF0), Some(0x06)) if self.smi_sm3267 => (Self::smi_sm3267_call4(), 0),
                (Some(0xF0), Some(0x06)) if self.smi_sm3265 => (Self::smi_sm3265_call4(), 0),
                (Some(0xF0), Some(0x20)) => {
                    let mut data = vec![0u8; 512];
                    data[0x20] = 0x2C;
                    data[0x30] = 0x64;
                    data[0x40] = 0x44;
                    data[0x50] = 0xB3;
                    data[0x60] = 0xAA;
                    data[0x70] = 0x55;
                    (data, 0)
                }
                (Some(0xF2), _) => {
                    let mut data = vec![0u8; 34];
                    data[6] = 1;
                    (data, 0)
                }
                (Some(0xFD), Some(0x10)) => (vec![0x2C, 0x64, 0x44, 0xB3, 0xAA, 0x55], 0),
                _ => (Vec::new(), 1),
            }
        }

        fn csw(tag: u32, status: u8) -> Vec<u8> {
            let mut csw = Vec::with_capacity(CSW_LEN);
            csw.extend_from_slice(&CSW_SIGNATURE.to_le_bytes());
            csw.extend_from_slice(&tag.to_le_bytes());
            csw.extend_from_slice(&0u32.to_le_bytes());
            csw.push(status);
            csw
        }
    }

    impl UsbTransport for MockTransport {
        async fn control_in(
            &mut self,
            _request: ControlInRequest,
        ) -> Result<Vec<u8>, TransportError> {
            Err(TransportError::Unsupported("control".into()))
        }

        async fn bulk_out(&mut self, _endpoint: u8, data: &[u8]) -> Result<(), TransportError> {
            if data.len() == CBW_LEN && data[0..4] == [0x55, 0x53, 0x42, 0x43] {
                let tag = u32::from_le_bytes(data[4..8].try_into().unwrap());
                let flags = data[12];
                let cdb_len = data[14] as usize;
                let cdb = data[15..15 + cdb_len].to_vec();
                self.commands.push(cdb.clone());
                let (response, status) = self.response_for(&cdb);
                if flags & 0x80 != 0 {
                    self.pending_in.push_back(response);
                }
                self.pending_in.push_back(Self::csw(tag, status));
            }
            Ok(())
        }

        async fn bulk_in(&mut self, _endpoint: u8, _len: usize) -> Result<Vec<u8>, TransportError> {
            self.pending_in
                .pop_front()
                .ok_or_else(|| TransportError::Io("no scripted input".into()))
        }
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        let mut future = std::pin::pin!(future);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        match future.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(value) => value,
            std::task::Poll::Pending => panic!("test future unexpectedly pending"),
        }
    }

    #[test]
    fn full_captured_probe_matches_reference_report() {
        let db = sample_db();
        let mut mock = MockTransport::new();
        let report = block_on(probe_device(&mut mock, &sample_details(), Some(&db), true));

        assert_eq!(
            report.description,
            "USB Mass Storage Device(Generic Flash Disk)"
        );
        assert_eq!(report.device_type, "Mass Storage Device");
        assert_eq!(report.protocol_version, "2.00");
        assert_eq!(report.speed, "High Speed");
        assert_eq!(report.max_current_ma, Some(200));
        assert_eq!(report.vendor_id, "058F");
        assert_eq!(report.product_id, "6387");
        assert_eq!(report.serial_number, "F7904119");
        assert_eq!(report.device_vendor, "Generic");
        assert_eq!(report.device_name, "Mass Storage");
        assert_eq!(report.device_revision, "0101");
        assert_eq!(report.manufacturer.as_deref(), Some("Generic"));
        assert_eq!(report.product_model.as_deref(), Some("Flash Disk"));
        assert_eq!(report.product_revision.as_deref(), Some("8.07"));
        assert_eq!(report.controller_vendor.as_deref(), Some("Alcor Micro"));
        assert_eq!(report.controller_part.as_deref(), Some("AU6989SN-GTA"));
        assert_eq!(
            report.controller_part_number.as_deref(),
            Some("AU6989SN-GTA [EF01] - F/W FA00")
        );
        assert_eq!(report.chip_code.as_deref(), Some("EF01"));
        assert_eq!(report.firmware.as_deref(), Some("FA00"));
        assert_eq!(report.flash_id.as_deref(), Some("98DE94937650"));
        assert_eq!(report.flash_vendor.as_deref(), Some("KIOXIA"));
        assert_eq!(report.flash_part_number.as_deref(), Some("TC58TEG6DDLTA00"));
        assert_eq!(report.flash_ce_label.as_deref(), Some("1CE/Single Channel"));
        assert_eq!(report.flash_kind.as_deref(), Some("MLC"));
        assert_eq!(report.flash_page_size.as_deref(), Some("16K"));
        assert_eq!(report.flash_capacity.as_deref(), Some("8GB"));
        assert_eq!(
            report.flash_line.as_deref(),
            Some("98DE94937650 - KIOXIA TC58TEG6DDLTA00 - 1CE/Single Channel [MLC-16K] -> Total Capacity = 8GB")
        );
        assert_eq!(report.reported_capacity_bytes, Some(4_027_580_416));
        assert_eq!(report.reported_capacity.as_deref(), Some("3.75 GiB"));
        assert!(report.database_matched);
        assert!(report.vendor_probe_error.is_none());
        assert!(report.scsi_error.is_none());
        assert_eq!(report.flashes.len(), 1);
        assert_eq!(
            report.flashes[0].line,
            "98DE94937650 - KIOXIA TC58TEG6DDLTA00 - 1CE/Single Channel [MLC-16K] -> Total Capacity = 8GB"
        );

        let text = render_report_text(&report);
        assert!(text.contains("Description: USB Mass Storage Device(Generic Flash Disk)\n"));
        assert!(text.contains("Protocal Version: USB 2.00\n"));
        assert!(text.contains("Controller Part-Number: AU6989SN-GTA [EF01] - F/W FA00\n"));
        assert!(!text.contains("Tools on web:"));

        let value: serde_json::Value =
            serde_json::from_str(&report_to_json(&report).unwrap()).unwrap();
        assert_eq!(value["protocol_version"], "2.00");
        assert_eq!(value["flash_id"], "98DE94937650");
        assert_eq!(value["flash_part_number"], "TC58TEG6DDLTA00");
        assert_eq!(value["flash_ce_label"], "1CE/Single Channel");
        assert_eq!(value["reported_capacity"], "3.75 GiB");
        assert!(value.get("tools_url").is_none());

        // Verify extended INQUIRY ran first, followed by the Alcor commands.
        let commands = &mock.commands;
        assert_eq!(
            commands.len(),
            6,
            "INQUIRY, CAPACITY, extended INQUIRY, and 3 Alcor commands"
        );
        assert_eq!(commands[0], vec![0x12, 0, 0, 0, 36, 0]);
        assert_eq!(commands[1], vec![0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(commands[2], crate::bot::extended_inquiry_cdb().to_vec());
        assert_eq!(commands[3], vec![0x9A]);
        assert_eq!(commands[4], vec![0xFA, 0x0E, 0, 0, 0, 0, 0, 0]);
        assert_eq!(commands[5], vec![0xFA, 0x00, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn no_vendor_probe_skips_vendor_probes() {
        let db = sample_db();
        let mut mock = MockTransport::new();
        let report = block_on(probe_device(&mut mock, &sample_details(), Some(&db), false));
        assert_eq!(report.manufacturer.as_deref(), Some("Generic"));
        assert!(report.controller_vendor.is_none());
        assert!(report.flashes.is_empty());
        assert!(report.vendor_probe_error.is_none());
        assert_eq!(mock.commands.len(), 2);
    }

    #[test]
    fn vendor_probe_failure_is_recorded_without_aborting() {
        let db = sample_db();
        let mut mock = MockTransport::new();
        mock.fail_vendor = true;
        let report = block_on(probe_device(&mut mock, &sample_details(), Some(&db), true));
        assert_eq!(report.manufacturer.as_deref(), Some("Generic"));
        assert_eq!(report.product_model.as_deref(), Some("Flash Disk"));
        // The vendor probe itself failed, so fall back to the database row for
        // controller vendor/model while recording the error.
        assert_eq!(report.controller_vendor.as_deref(), Some("Alcor(安国)"));
        assert_eq!(report.controller_part.as_deref(), Some("AU6989"));
        assert!(report.flashes.is_empty());
        assert!(report
            .vendor_probe_error
            .as_deref()
            .unwrap_or("")
            .contains("status 1"));
        assert!(report.scsi_error.is_none());
    }

    #[test]
    fn multi_block_selects_matching_ce_part() {
        let db = sample_db();
        let mut mock = MockTransport::new();
        mock.flash = two_block_flash_response();
        let report = block_on(probe_device(&mut mock, &sample_details(), Some(&db), true));
        assert_eq!(report.flashes.len(), 2);
        assert_eq!(report.flashes[0].ce_count, 2);
        assert_eq!(report.flashes[0].ce_label, "2CE/Single Channel");
        assert_eq!(
            report.flashes[0].part_number.as_deref(),
            Some("TH58TEG7DDLBA4C")
        );
        assert_eq!(
            report.flashes[0].line,
            "98DE94937650 - KIOXIA TH58TEG7DDLBA4C - 2CE/Single Channel [MLC-16K] -> Total Capacity = 16GB"
        );
        assert_eq!(report.flashes[1].flash_id, "98DE94937651");
    }

    #[test]
    fn missing_database_never_uses_reported_capacity_for_flash_capacity() {
        let mut mock = MockTransport::new();
        let mut flash = flash_response();
        // A Micron-prefixed ID with an unknown density byte (0xFF).
        flash[..6].copy_from_slice(&[0x2C, 0xFF, 0x00, 0x00, 0xAA, 0x55]);
        mock.flash = flash;
        let report = block_on(probe_device(&mut mock, &sample_details(), None, true));
        assert!(!report.database_matched);
        assert_eq!(report.flash_id.as_deref(), Some("2CFF0000AA55"));
        assert_eq!(report.flash_vendor.as_deref(), Some("Micron"));
        assert!(report.flash_part_number.is_none());
        // Reported capacity stays diagnostic-only; it must never fill NAND capacity.
        assert_eq!(report.reported_capacity.as_deref(), Some("3.75 GiB"));
        assert!(report.flash_capacity.is_none());
        assert_eq!(
            report.flash_line.as_deref(),
            Some("2CFF0000AA55 - Micron - 1CE/Single Channel -> Total Capacity = Unknown")
        );
    }

    #[test]
    fn known_capacity_hint_applies_without_database() {
        let mut mock = MockTransport::new();
        let report = block_on(probe_device(&mut mock, &sample_details(), None, true));
        assert_eq!(report.flash_id.as_deref(), Some("98DE94937650"));
        assert_eq!(report.flash_capacity.as_deref(), Some("8GB"));
        assert_eq!(report.flash_vendor.as_deref(), Some("KIOXIA"));
        assert!(report.flash_part_number.is_none());
    }

    #[test]
    fn capacity_hint_and_gib_format() {
        assert_eq!(nand_capacity_mb("98DE9493"), Some(8 * 1024));
        assert_eq!(nand_capacity_mb("98D7A032"), Some(4 * 1024));
        assert_eq!(nand_capacity_mb("2CA40832"), Some(32 * 1024));
        assert_eq!(nand_capacity_mb("2C6444B3"), Some(8 * 1024));
        assert_eq!(nand_capacity_mb("ADDE94EB"), Some(8 * 1024));
        assert_eq!(nand_capacity_mb("2CFF0000"), None);
        assert_eq!(
            nand_capacity_display("98D7A032", 4, 1).as_deref(),
            Some("16GB")
        );
        assert_eq!(
            nand_capacity_display("98DE9493", 2, 1).as_deref(),
            Some("16GB")
        );
        assert_eq!(
            nand_capacity_display("2CA40832", 1, 1).as_deref(),
            Some("32GB")
        );
        assert_eq!(nand_capacity_display("2CFF0000", 1, 1), None);
        assert_eq!(format_gib(4_027_580_416), "3.75 GiB");
        assert_eq!(UsbSpeed::High.label(), "High Speed");
        assert_eq!(UsbSpeed::SuperSpeed.label(), "SuperSpeed");
        assert_eq!(UsbSpeed::SuperSpeedPlus.label(), "SuperSpeedPlus");
        // Keep parse_capacity imported/usable in this module's test scope.
        assert_eq!(
            parse_capacity(&capacity_response()).unwrap().block_length,
            512
        );
    }

    #[test]
    fn phison_auto_probe_uses_database_family_and_extracts_flash_id() {
        let db_text = r#"
format_version = 1
date = "2019-12-29"
[[usb]]
vid = "13FE"
pid = "*"
chip_vendor = "Phison(群联)"
chip_model = "PS2251"
brand_vendor = ""
description = ""
tool_version = ""
[[flash]]
flash_id = "2C6444B3"
kind = "MLC"
page_size = "16K"
parts = [{ ce = 1, part = "29F64G08CBAAA" }]
"#;
        let db = crate::database::parse_toml_database(db_text).unwrap();
        let mut details = sample_details();
        details.vendor_id = 0x13FE;
        details.product_id = 0x4200;
        let mut mock = MockTransport::new();
        let report = block_on(probe_device(&mut mock, &details, Some(&db), true));
        assert_eq!(report.vendor_family.as_deref(), Some("phison"));
        assert_eq!(report.controller_vendor.as_deref(), Some("Phison"));
        assert_eq!(
            report.controller_part_number.as_deref(),
            Some("PS2251-03(PS2303)")
        );
        assert_eq!(report.flash_id.as_deref(), Some("2C6444B3AA55"));
        assert_eq!(report.flash_part_number.as_deref(), Some("29F64G08CBAAA"));
        assert!(report.vendor_probe_error.is_none());
        // INQUIRY, READ CAPACITY, extended INQUIRY, then three Phison vendor commands.
        assert_eq!(mock.commands.len(), 6);
        assert_eq!(mock.commands[2], crate::bot::extended_inquiry_cdb().to_vec());
        assert_eq!(mock.commands[3], crate::phison::PHISON_CMD_INIT);
        assert_eq!(mock.commands[4], crate::phison::PHISON_CMD_INFO);
        assert_eq!(mock.commands[5], crate::phison::PHISON_CMD_FLASH);
    }

    fn db_for_vendor(vendor: &str, vid: u16, pid: u16, flash_id: &str) -> Database {
        let text = format!(
            "format_version = 1\ndate = \"2019-12-29\"\n[[usb]]\nvid = \"{:04X}\"\npid = \"{:04X}\"\nchip_vendor = \"{vendor}\"\nchip_model = \"test\"\nbrand_vendor = \"\"\ndescription = \"\"\ntool_version = \"\"\n[[flash]]\nflash_id = \"{}\"\nkind = \"MLC\"\npage_size = \"16K\"\nparts = [{{ ce = 1, part = \"TESTPART\" }}]\n",
            vid, pid, flash_id
        );
        crate::database::parse_toml_database(&text).unwrap()
    }

    #[test]
    fn micov_auto_dispatch() {
        let db = db_for_vendor("Micov(迈科微)", 0x1234, 0x5678, "2C6444B3");
        let mut details = sample_details();
        details.vendor_id = 0x1234;
        details.product_id = 0x5678;
        let mut mock = MockTransport::new();
        let report = block_on(probe_device(&mut mock, &details, Some(&db), true));
        assert_eq!(report.vendor_family.as_deref(), Some("micov"));
        assert_eq!(report.controller_vendor.as_deref(), Some("Micov"));
        assert_eq!(
            report.controller_part_number.as_deref(),
            Some("MW8209(MXT6208E)")
        );
        assert_eq!(report.flash_id.as_deref(), Some("2C6444B3"));
        assert_eq!(report.flash_part_number.as_deref(), Some("TESTPART"));
        assert!(report.vendor_probe_error.is_none());
        assert_eq!(mock.commands.len(), 3 + 1 + 4);
    }

    #[test]
    fn sss_auto_dispatch() {
        let db = db_for_vendor("SSS", 0x1234, 0x5679, "2C6444B3");
        let mut details = sample_details();
        details.vendor_id = 0x1234;
        details.product_id = 0x5679;
        let mut mock = MockTransport::new();
        let report = block_on(probe_device(&mut mock, &details, Some(&db), true));
        assert_eq!(report.vendor_family.as_deref(), Some("sss"));
        assert_eq!(report.controller_vendor.as_deref(), Some("SSS"));
        assert_eq!(report.controller_part_number.as_deref(), Some("SSS6690-B1"));
        assert_eq!(report.flash_id.as_deref(), Some("2C6444B3AA55"));
        assert_eq!(report.flash_part_number.as_deref(), Some("TESTPART"));
        assert!(report.vendor_probe_error.is_none());
    }

    #[test]
    fn innostor_auto_dispatch() {
        let db = db_for_vendor("Innostor", 0x1234, 0x567A, "2C6444B3");
        let mut details = sample_details();
        details.vendor_id = 0x1234;
        details.product_id = 0x567A;
        let mut mock = MockTransport::new();
        let report = block_on(probe_device(&mut mock, &details, Some(&db), true));
        assert_eq!(report.vendor_family.as_deref(), Some("innostor"));
        assert_eq!(report.controller_vendor.as_deref(), Some("Innostor"));
        assert_eq!(report.controller_part_number.as_deref(), Some("IS902E-02"));
        assert_eq!(report.firmware.as_deref(), Some("F/W 1.2A.03.04"));
        assert_eq!(report.flash_id.as_deref(), Some("2C6444B3AA55"));
        assert!(report.vendor_probe_error.is_none());
    }

    #[cfg(feature = "embedded-db")]
    #[test]
    fn sm3267ae_auto_detects_from_extended_inquiry_and_matches_reference_report() {
        let db = Database::embedded();
        let mut details = sample_details();
        details.vendor_id = 0x090C;
        details.product_id = 0x1000;
        details.usb_version = 0x0300;
        details.device_version = 0x1100;
        details.speed = Some(UsbSpeed::SuperSpeed);
        details.usb_manufacturer = Some("SMI Corporation".into());
        details.usb_product = Some("USB DISK".into());
        details.usb_serial = None;
        details.max_power_raw = Some(38);
        let mut mock = MockTransport::new();
        mock.smi_sm3267 = true;
        let report = block_on(probe_device(&mut mock, &details, Some(&db), true));

        assert_eq!(report.description, "USB Mass Storage Device(SMI USB DISK)");
        assert_eq!(report.device_type, "Mass Storage Device");
        assert_eq!(report.protocol_version, "3.00");
        assert_eq!(report.max_current_ma, Some(304));
        assert_eq!(report.vendor_id, "090C");
        assert_eq!(report.product_id, "1000");
        assert_eq!(report.device_vendor, "SMI Corporation");
        assert_eq!(report.device_name, "USB DISK");
        assert_eq!(report.device_revision, "1100");
        assert_eq!(report.manufacturer.as_deref(), Some("SMI"));
        assert_eq!(report.product_model.as_deref(), Some("USB DISK"));
        assert_eq!(report.product_revision.as_deref(), Some("1100"));
        assert_eq!(report.vendor_family.as_deref(), Some("smi"));
        assert_eq!(report.controller_vendor.as_deref(), Some("SMI"));
        assert_eq!(report.controller_part.as_deref(), Some("SM3267AE"));
        assert_eq!(
            report.controller_part_number.as_deref(),
            Some("SM3267AE - ISP 170110-0AE")
        );
        assert_eq!(report.firmware.as_deref(), Some("ISP 170110-0AE"));
        assert_eq!(report.flash_id.as_deref(), Some("98D7A03276D6"));
        assert_eq!(report.flash_vendor.as_deref(), Some("KIOXIA"));
        assert_eq!(report.flash_part_number.as_deref(), Some("TH58TEG7H2HBASC"));
        assert_eq!(report.flash_ce_label.as_deref(), Some("4CE/Single Channel"));
        assert_eq!(report.flash_kind.as_deref(), Some("SLC"));
        assert_eq!(report.flash_page_size.as_deref(), Some("8K"));
        assert_eq!(report.flash_capacity.as_deref(), Some("16GB"));
        assert_eq!(report.flashes.len(), 1);
        assert_eq!(
            report.flash_line.as_deref(),
            Some("98D7A03276D6 - KIOXIA TH58TEG7H2HBASC - 4CE/Single Channel [SLC-8K] -> Total Capacity = 16GB")
        );
        assert!(!report.database_matched);
        assert!(report.vendor_probe_error.is_none());
        assert_eq!(
            mock.commands,
            vec![
                vec![0x12, 0, 0, 0, 36, 0],
                vec![0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0],
                crate::bot::extended_inquiry_cdb().to_vec(),
                crate::smi::SMI_CMD_1.to_vec(),
                crate::smi::SMI_CMD_3.to_vec(),
                crate::smi::SMI_CMD_4.to_vec()
            ]
        );

        let text = render_report_text(&report);
        assert!(text.contains("Controller Part-Number: SM3267AE - ISP 170110-0AE\n"));
        assert!(text.contains(
            "Flash ID code:      98D7A03276D6 - KIOXIA TH58TEG7H2HBASC - 4CE/Single Channel [SLC-8K] -> Total Capacity = 16GB\n"
        ));
        assert!(!text.contains("Tools on web:"));
    }

    #[cfg(feature = "embedded-db")]
    #[test]
    fn sm3265ab_auto_detects_smi_from_extended_inquiry_and_reports_nand_capacity() {
        let db = Database::embedded();
        let mut details = sample_details();
        details.vendor_id = 0x18A5;
        details.product_id = 0x0243;
        details.usb_version = 0x0310;
        details.device_version = 0x1100;
        details.speed = Some(UsbSpeed::SuperSpeed);
        details.usb_manufacturer = Some("Verbatim".into());
        details.usb_product = Some("STORE N GO".into());
        details.usb_serial = Some("04175355000771".into());
        details.max_power_raw = Some(63);
        let mut mock = MockTransport::new();
        mock.smi_sm3265 = true;
        let report = block_on(probe_device(&mut mock, &details, Some(&db), true));

        assert_eq!(
            report.description,
            "USB Mass Storage Device(Verbatim STORE N GO)"
        );
        assert_eq!(report.protocol_version, "3.10");
        assert_eq!(report.max_current_ma, Some(504));
        assert_eq!(report.device_vendor, "Verbatim");
        assert_eq!(report.device_name, "STORE N GO");
        assert_eq!(report.manufacturer.as_deref(), Some("Verbatim"));
        assert_eq!(report.product_model.as_deref(), Some("STORE N GO"));
        assert_eq!(report.vendor_family.as_deref(), Some("smi"));
        assert_eq!(report.controller_vendor.as_deref(), Some("SMI"));
        assert_eq!(report.controller_part.as_deref(), Some("SM3265AB"));
        assert_eq!(
            report.controller_part_number.as_deref(),
            Some("SM3265AB - ISP 210224-C01")
        );
        assert_eq!(report.firmware.as_deref(), Some("ISP 210224-C01"));
        assert_eq!(report.flash_id.as_deref(), Some("2CA40832A104"));
        assert_eq!(report.flash_vendor.as_deref(), Some("Micron"));
        assert_eq!(
            report.flash_part_number.as_deref(),
            Some("MT29F256G08EBHAF")
        );
        assert_eq!(report.flash_ce_label.as_deref(), Some("1CE/Single Channel"));
        assert_eq!(report.flash_kind.as_deref(), Some("TLC"));
        assert_eq!(report.flash_page_size.as_deref(), Some("16K"));
        assert_eq!(report.flash_capacity.as_deref(), Some("32GB"));
        assert_eq!(report.flashes.len(), 1);
        assert_eq!(
            report.flash_line.as_deref(),
            Some("2CA40832A104 - Micron MT29F256G08EBHAF - 1CE/Single Channel [TLC-16K] -> Total Capacity = 32GB")
        );
        // Reported capacity remains separate diagnostics and is not used for the
        // NAND-derived Total Capacity line.
        assert_eq!(report.reported_capacity.as_deref(), Some("3.75 GiB"));
        assert!(!report.database_matched);
        assert!(report.vendor_probe_error.is_none());
        assert_eq!(
            mock.commands,
            vec![
                vec![0x12, 0, 0, 0, 36, 0],
                vec![0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0],
                crate::bot::extended_inquiry_cdb().to_vec(),
                crate::smi::SMI_CMD_1.to_vec(),
                crate::smi::SMI_CMD_3.to_vec(),
                crate::smi::SMI_CMD_4.to_vec()
            ]
        );

        let text = render_report_text(&report);
        assert!(text.contains("Controller Part-Number: SM3265AB - ISP 210224-C01\n"));
        assert!(text.contains(
            "Flash ID code:      2CA40832A104 - Micron MT29F256G08EBHAF - 1CE/Single Channel [TLC-16K] -> Total Capacity = 32GB\n"
        ));
    }

    #[test]
    fn smi_and_ite_and_chipsbank_auto_dispatch() {
        let cases: [(&str, u16, &str, &str, &str); 3] = [
            ("SMI(慧荣)", 0x090C, "smi", "SM3257AA", "2C6444B3AA55"),
            ("iTE(联阳)", 0x048D, "ite", "UT167", "2C6444B3AA55"),
            (
                "Chipsbank(芯邦)",
                0x1E3D,
                "chipsbank",
                "CBM2090",
                "2C6444B3",
            ),
        ];
        for (vendor, vid, family, part_prefix, flash_id) in cases {
            let db = db_for_vendor(vendor, vid, 0x1000, "2C6444B3");
            let mut details = sample_details();
            details.vendor_id = vid;
            details.product_id = 0x1000;
            let mut mock = MockTransport::new();
            let report = block_on(probe_device(&mut mock, &details, Some(&db), true));
            assert_eq!(report.vendor_family.as_deref(), Some(family), "{vendor}");
            assert!(
                report
                    .controller_part_number
                    .as_deref()
                    .unwrap_or("")
                    .starts_with(part_prefix),
                "{vendor}: {:?}",
                report.controller_part_number
            );
            assert_eq!(report.flash_id.as_deref(), Some(flash_id), "{vendor}");
            assert!(
                report.vendor_probe_error.is_none(),
                "{vendor}: {:?}",
                report.vendor_probe_error
            );
        }
    }

    #[test]
    fn extended_inquiry_takes_precedence_over_stale_database_row() {
        // Pretend the database wrongly lists 090C:1000 as Alcor; extended INQUIRY
        // says "smi" and must win, matching ChipGenius's dispatcher order.
        let db = db_for_vendor("Alcor(安国)", 0x090C, 0x1000, "98D7A032");
        let mut details = sample_details();
        details.vendor_id = 0x090C;
        details.product_id = 0x1000;
        let mut mock = MockTransport::new();
        mock.smi_sm3267 = true;
        let report = block_on(probe_device(&mut mock, &details, Some(&db), true));
        assert_eq!(report.vendor_family.as_deref(), Some("smi"));
        assert_eq!(report.controller_vendor.as_deref(), Some("SMI"));
        assert_eq!(
            report.controller_part_number.as_deref(),
            Some("SM3267AE - ISP 170110-0AE")
        );
    }

    #[test]
    fn failed_unknown_probe_leaves_controller_empty() {
        let mut details = sample_details();
        details.vendor_id = 0xDEAD;
        details.product_id = 0xBEEF;
        details.device_version = 0x9999;
        let mut mock = MockTransport::new();
        mock.fail_vendor = true;
        let report = block_on(probe_device(&mut mock, &details, None, true));
        assert!(report.controller_vendor.is_none());
        assert!(report.vendor_family.is_none());
        assert!(report.vendor_probe_error.is_some());
    }

    #[test]
    fn fallback_cascade_matches_chipgenius_order() {
        let mut details = sample_details();
        details.vendor_id = 0x1F75;
        details.product_id = 0x0916;
        details.device_version = 0x0100;
        let inq = InquiryInfo {
            vendor: "Innostor".into(),
            product: "Ext. HDD".into(),
            revision: "1.00".into(),
        };
        assert_eq!(
            chipgenius_fallback_candidates(&details, Some(&inq)),
            vec![VendorFamily::Innostor, VendorFamily::FirstChip]
        );

        let mut alcor_details = sample_details();
        alcor_details.vendor_id = 0x058F;
        alcor_details.product_id = 0x6387;
        alcor_details.device_version = 0x0101;
        let alcor_inq = InquiryInfo {
            vendor: "Generic".into(),
            product: "Flash Disk".into(),
            revision: "8.07".into(),
        };
        assert_eq!(
            chipgenius_fallback_candidates(&alcor_details, Some(&alcor_inq)),
            vec![VendorFamily::Alcor, VendorFamily::FirstChip]
        );

        let mut netac_details = sample_details();
        netac_details.vendor_id = 0x0DD8;
        netac_details.product_id = 0x1000;
        netac_details.device_version = 0x0100;
        let netac_inq = InquiryInfo {
            vendor: "Netac".into(),
            product: "OnlyDisk".into(),
            revision: "1.00".into(),
        };
        assert_eq!(
            chipgenius_fallback_candidates(&netac_details, Some(&netac_inq)),
            vec![
                VendorFamily::Innostor,
                VendorFamily::Netac,
                VendorFamily::FirstChip
            ]
        );
    }
}
