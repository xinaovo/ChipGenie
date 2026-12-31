#![forbid(unsafe_code)]
//! Result types and human/JSON rendering.

use serde::Serialize;

use crate::database::{Database, FlashEntry};

/// Primary flash details plus provenance for rendering.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FlashInfo {
    /// Full 6-byte flash ID in uppercase hex.
    pub flash_id: String,
    /// First 8 hex characters used for database lookup.
    pub prefix: String,
    /// Flash vendor derived from the first ID byte.
    pub vendor: String,
    /// Part number selected from the database, if any.
    pub part_number: Option<String>,
    /// Number of valid blocks / chip enables.
    pub ce_count: u32,
    /// `nCE/Single Channel` or `nCE/Dual Channel`.
    pub ce_label: String,
    /// Flash kind from the database (`SLC`, `MLC`, `TLC`, `QLC`).
    pub kind: Option<String>,
    /// Page size from the database, e.g. `16K`.
    pub page_size: Option<String>,
    /// NAND-derived capacity display string, e.g. `8GB` or `16GB`; `None` when unknown.
    /// Never populated from SCSI READ CAPACITY.
    pub capacity: Option<String>,
    /// Whether a database row matched the flash prefix.
    pub database_matched: bool,
    /// Complete ChipGenius-style flash line.
    pub line: String,
}

/// Structured result of the `info` command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeviceReport {
    /// Description line, e.g. `USB Mass Storage Device(Generic Flash Disk)`.
    pub description: String,
    /// Device type derived from interface class.
    pub device_type: String,
    /// USB version formatted as `major.minor` (field named `protocol_version`
    /// in JSON, printed as `Protocal Version` in human output).
    pub protocol_version: String,
    /// Connection speed label.
    pub speed: String,
    /// Configuration maximum current in mA (bMaxPower * 2, or * 8 for SuperSpeed).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_current_ma: Option<u32>,
    /// USB vendor ID as 4 uppercase hex digits.
    pub vendor_id: String,
    /// USB product ID as 4 uppercase hex digits.
    pub product_id: String,
    /// USB serial string (empty when unavailable).
    pub serial_number: String,
    /// USB `iManufacturer` string ("Device Vendor" in the reference report).
    pub device_vendor: String,
    /// USB `iProduct` string ("Device Name" in the reference report).
    pub device_name: String,
    /// `bcdDevice` as 4 uppercase hex digits.
    pub device_revision: String,
    /// SCSI INQUIRY vendor string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manufacturer: Option<String>,
    /// SCSI INQUIRY product string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub product_model: Option<String>,
    /// SCSI INQUIRY revision string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub product_revision: Option<String>,
    /// Detected controller vendor.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub controller_vendor: Option<String>,
    /// Detected controller part name without suffix.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub controller_part: Option<String>,
    /// Formatted `"{part} [{chip_code}] - F/W {firmware}"` string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub controller_part_number: Option<String>,
    /// 4-hex-digit chip code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chip_code: Option<String>,
    /// 4-hex-digit firmware version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub firmware: Option<String>,
    /// All valid flash entries, in Alcor block order.
    pub flashes: Vec<FlashInfo>,
    /// Convenience copy of the first flash ID.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flash_id: Option<String>,
    /// Convenience copy of the first flash vendor.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flash_vendor: Option<String>,
    /// Convenience copy of the first selected flash part number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flash_part_number: Option<String>,
    /// Convenience copy of the first CE label.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flash_ce_label: Option<String>,
    /// Convenience copy of the first flash kind.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flash_kind: Option<String>,
    /// Convenience copy of the first flash page size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flash_page_size: Option<String>,
    /// Convenience copy of the first NAND-derived flash capacity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flash_capacity: Option<String>,
    /// Convenience copy of the first formatted flash line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flash_line: Option<String>,
    /// SCSI READ CAPACITY(10) total bytes (diagnostic only; never used as NAND capacity).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reported_capacity_bytes: Option<u64>,
    /// SCSI READ CAPACITY(10) formatted as GiB (e.g. `3.75 GiB`), diagnostic only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reported_capacity: Option<String>,
    /// Whether a USB VID/PID row matched the database.
    pub database_matched: bool,
    /// Selected/attempted vendor probe family id (e.g. `alcor`, `phison`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vendor_family: Option<String>,
    /// Error recorded when the vendor-specific probe failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vendor_probe_error: Option<String>,
    /// Error recorded when SCSI INQUIRY or READ CAPACITY failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scsi_error: Option<String>,
}

/// One interface entry in the `list` output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InterfaceSummary {
    /// Interface number.
    pub interface_number: u8,
    /// Interface class.
    pub class: u8,
    /// Interface subclass.
    pub subclass: u8,
    /// Interface protocol.
    pub protocol: u8,
}

/// One device entry in the `list` output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UsbDeviceSummary {
    /// Bus identifier.
    pub bus: String,
    /// Device address on the bus.
    pub address: u8,
    /// Vendor ID as 4 uppercase hex digits.
    pub vendor_id: String,
    /// Product ID as 4 uppercase hex digits.
    pub product_id: String,
    /// Manufacturer string, if available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manufacturer: Option<String>,
    /// Product string, if available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub product: Option<String>,
    /// Serial number string, if available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub serial_number: Option<String>,
    /// Connection speed label, if known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed: Option<String>,
    /// Device-level class.
    pub device_class: u8,
    /// Device-level subclass.
    pub device_subclass: u8,
    /// Device-level protocol.
    pub device_protocol: u8,
    /// Interfaces in the active configuration.
    pub interfaces: Vec<InterfaceSummary>,
}

/// Flash part entry in `decode-db --json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FlashPartReport {
    /// CE count.
    pub ce_count: u32,
    /// Part number.
    pub part_number: String,
}

/// Flash table match in `decode-db --json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FlashMatchReport {
    /// 8-hex-digit prefix key.
    pub prefix: String,
    /// Flash kind.
    pub kind: String,
    /// Page size.
    pub page_size: String,
    /// Original decoded database line.
    pub raw_line: String,
    /// Parsed part entries.
    pub parts: Vec<FlashPartReport>,
}

impl From<&FlashEntry> for FlashMatchReport {
    fn from(entry: &FlashEntry) -> Self {
        Self {
            prefix: entry.prefix.to_string(),
            kind: entry.kind.to_string(),
            page_size: entry.page_size.to_string(),
            raw_line: entry.raw_line.to_string(),
            parts: entry
                .parts
                .iter()
                .map(|part| FlashPartReport {
                    ce_count: part.ce_count,
                    part_number: part.part_number.to_string(),
                })
                .collect(),
        }
    }
}

/// Structured result of `decode-db`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DecodeDbReport {
    /// Header date `YYYY-MM-DD`.
    pub header_date: String,
    /// Number of USB device rows.
    pub usb_entry_count: usize,
    /// Number of flash rows.
    pub flash_entry_count: usize,
    /// Requested flash ID, normalized to uppercase, when provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flash_id: Option<String>,
    /// Matching flash row when `--flash-id` was given and found.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flash_match: Option<FlashMatchReport>,
}

/// Build a `decode-db` report from a parsed database.
pub fn decode_db_report(db: &Database, flash_id: Option<&str>) -> DecodeDbReport {
    let normalized = flash_id.map(|id| id.trim().to_ascii_uppercase());
    let flash_match = normalized
        .as_deref()
        .and_then(|id| db.lookup_flash(id))
        .map(FlashMatchReport::from);
    DecodeDbReport {
        header_date: db.header_date.to_string(),
        usb_entry_count: db.usb_entries.len(),
        flash_entry_count: db.flash_entries.len(),
        flash_id: normalized,
        flash_match,
    }
}

/// Return true when a report corresponds to a FirstChip USB 3.0 controller
/// (`FC3379` / `ZC3281`) that may become unresponsive after vendor probing and
/// require unplugging and replugging to resume normal use.
pub fn needs_firstchip_u3_replug_note(report: &DeviceReport) -> bool {
    let is_firstchip = report.vendor_family.as_deref() == Some("firstchip")
        || report
            .controller_vendor
            .as_deref()
            .is_some_and(|v| v.eq_ignore_ascii_case("FirstChip"));
    let part = report
        .controller_part_number
        .as_deref()
        .or(report.controller_part.as_deref())
        .unwrap_or("");
    let is_u3_part = part.contains("FC3379") || part.contains("ZC3281") || part.contains("FC3281");
    let is_u3_link = report.speed.starts_with("SuperSpeed");
    let is_default_vid_pid = report.vendor_id.eq_ignore_ascii_case("346D")
        && report.product_id.eq_ignore_ascii_case("5678");
    is_u3_part || (is_firstchip && (is_u3_link || is_default_vid_pid))
}

/// Render the reference-style human report for `info`.
pub fn render_report_text(report: &DeviceReport) -> String {
    let mut blocks: Vec<String> = Vec::new();

    blocks.push(format!(
        "Description: {}\nDevice Type:        {}",
        report.description, report.device_type
    ));

    let max_current = match report.max_current_ma {
        Some(ma) => format!("{ma}mA"),
        None => "Unknown".to_string(),
    };
    let protocol_display = if report.protocol_version.starts_with("USB ") {
        report.protocol_version.clone()
    } else {
        format!("USB {}", report.protocol_version)
    };
    blocks.push(format!(
        "Protocal Version: {}\nCurrent Speed: {}\nMax Current: {}",
        protocol_display, report.speed, max_current
    ));

    blocks.push(format!(
        "USB Device ID: VID = {} PID = {}\nSerial Number: {}",
        report.vendor_id, report.product_id, report.serial_number
    ));

    blocks.push(format!(
        "Device Vendor: {}\nDevice Name: {}\nDevice Revision: {}",
        report.device_vendor, report.device_name, report.device_revision
    ));

    if report.manufacturer.is_some()
        || report.product_model.is_some()
        || report.product_revision.is_some()
    {
        blocks.push(format!(
            "Manufacturer: {}\nProduct Model: {}\nProduct Revision: {}",
            report.manufacturer.as_deref().unwrap_or("Unknown"),
            report.product_model.as_deref().unwrap_or("Unknown"),
            report.product_revision.as_deref().unwrap_or("Unknown"),
        ));
    }

    if report.controller_vendor.is_some()
        || report.controller_part_number.is_some()
        || !report.flashes.is_empty()
    {
        let mut controller_lines = Vec::new();
        if let Some(vendor) = &report.controller_vendor {
            controller_lines.push(format!("Controller Vendor: {vendor}"));
        }
        if let Some(part) = &report.controller_part_number {
            controller_lines.push(format!("Controller Part-Number: {part}"));
        }
        for flash in &report.flashes {
            controller_lines.push(format!("Flash ID code:      {}", flash.line));
        }
        blocks.push(controller_lines.join("\n"));
    }

    if let Some(err) = &report.vendor_probe_error {
        blocks.push(format!("Vendor probe error: {err}"));
    }
    if let Some(err) = &report.scsi_error {
        blocks.push(format!("SCSI error: {err}"));
    }
    if needs_firstchip_u3_replug_note(report) {
        blocks.push(
            "Note: FirstChip USB 3.0 (FC3379/ZC3281) controllers may enter an unresponsive mode after vendor probing; unplug and replug the drive to use it normally."
                .to_string(),
        );
    }

    let mut out = blocks.join("\n\n");
    out.push('\n');
    out
}

/// Serialize a `DeviceReport` as pretty JSON.
pub fn report_to_json(report: &DeviceReport) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(report)
}

/// Render USB device summaries for `list`.
pub fn render_list_text(devices: &[UsbDeviceSummary]) -> String {
    let mut out = String::new();
    for (index, device) in devices.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        let speed = device.speed.as_deref().unwrap_or("Unknown Speed");
        out.push_str(&format!(
            "Bus {} Address {:03}  VID:PID {}:{}  {}\n",
            device.bus, device.address, device.vendor_id, device.product_id, speed
        ));
        if let Some(manufacturer) = &device.manufacturer {
            out.push_str(&format!("  Manufacturer: {manufacturer}\n"));
        }
        if let Some(product) = &device.product {
            out.push_str(&format!("  Product: {product}\n"));
        }
        if let Some(serial) = &device.serial_number {
            out.push_str(&format!("  Serial: {serial}\n"));
        }
        for interface in &device.interfaces {
            let class_note = if interface.class == 0x08 {
                " (Mass Storage)"
            } else {
                ""
            };
            out.push_str(&format!(
                "  Interface {}: class=0x{:02X}{} subclass=0x{:02X} protocol=0x{:02X}\n",
                interface.interface_number,
                interface.class,
                class_note,
                interface.subclass,
                interface.protocol
            ));
        }
    }
    out
}

/// Serialize USB device summaries as pretty JSON.
pub fn list_to_json(devices: &[UsbDeviceSummary]) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(devices)
}

/// Render the human `decode-db` report.
pub fn render_decode_db_text(report: &DecodeDbReport) -> String {
    let mut lines = vec![
        format!("Header date: {}", report.header_date),
        format!("USB entries: {}", report.usb_entry_count),
        format!("Flash entries: {}", report.flash_entry_count),
    ];
    if let Some(flash_id) = &report.flash_id {
        lines.push(format!("Flash ID: {flash_id}"));
        match &report.flash_match {
            Some(entry) => lines.push(format!("Flash entry: {}", entry.raw_line)),
            None => lines.push("Flash entry: not found".to_string()),
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Serialize a `DecodeDbReport` as pretty JSON.
pub fn decode_db_to_json(report: &DecodeDbReport) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::parse_toml_database;

    fn sample_report() -> DeviceReport {
        DeviceReport {
            description: "USB Mass Storage Device(Generic Flash Disk)".into(),
            device_type: "Mass Storage Device".into(),
            protocol_version: "2.00".into(),
            speed: "High Speed".into(),
            max_current_ma: Some(200),
            vendor_id: "058F".into(),
            product_id: "6387".into(),
            serial_number: "F7904119".into(),
            device_vendor: "Generic".into(),
            device_name: "Mass Storage".into(),
            device_revision: "0101".into(),
            manufacturer: Some("Generic".into()),
            product_model: Some("Flash Disk".into()),
            product_revision: Some("8.07".into()),
            controller_vendor: Some("Alcor Micro".into()),
            controller_part: Some("AU6989SN-GTA".into()),
            controller_part_number: Some("AU6989SN-GTA [EF01] - F/W FA00".into()),
            chip_code: Some("EF01".into()),
            firmware: Some("FA00".into()),
            flashes: vec![FlashInfo {
                flash_id: "98DE94937650".into(),
                prefix: "98DE9493".into(),
                vendor: "KIOXIA".into(),
                part_number: Some("TC58TEG6DDLTA00".into()),
                ce_count: 1,
                ce_label: "1CE/Single Channel".into(),
                kind: Some("MLC".into()),
                page_size: Some("16K".into()),
                capacity: Some("8GB".into()),
                database_matched: true,
                line: "98DE94937650 - KIOXIA TC58TEG6DDLTA00 - 1CE/Single Channel [MLC-16K] -> Total Capacity = 8GB".into(),
            }],
            flash_id: Some("98DE94937650".into()),
            flash_vendor: Some("KIOXIA".into()),
            flash_part_number: Some("TC58TEG6DDLTA00".into()),
            flash_ce_label: Some("1CE/Single Channel".into()),
            flash_kind: Some("MLC".into()),
            flash_page_size: Some("16K".into()),
            flash_capacity: Some("8GB".into()),
            flash_line: Some("98DE94937650 - KIOXIA TC58TEG6DDLTA00 - 1CE/Single Channel [MLC-16K] -> Total Capacity = 8GB".into()),
            reported_capacity_bytes: Some(4_027_580_416),
            reported_capacity: Some("3.75 GiB".into()),
            database_matched: true,
            vendor_family: Some("alcor".into()),
            vendor_probe_error: None,
            scsi_error: None,
        }
    }

    #[test]
    fn reference_text_layout_and_json_fields() {
        let report = sample_report();
        let text = render_report_text(&report);
        let expected = concat!(
            "Description: USB Mass Storage Device(Generic Flash Disk)\n",
            "Device Type:        Mass Storage Device\n",
            "\n",
            "Protocal Version: USB 2.00\n",
            "Current Speed: High Speed\n",
            "Max Current: 200mA\n",
            "\n",
            "USB Device ID: VID = 058F PID = 6387\n",
            "Serial Number: F7904119\n",
            "\n",
            "Device Vendor: Generic\n",
            "Device Name: Mass Storage\n",
            "Device Revision: 0101\n",
            "\n",
            "Manufacturer: Generic\n",
            "Product Model: Flash Disk\n",
            "Product Revision: 8.07\n",
            "\n",
            "Controller Vendor: Alcor Micro\n",
            "Controller Part-Number: AU6989SN-GTA [EF01] - F/W FA00\n",
            "Flash ID code:      98DE94937650 - KIOXIA TC58TEG6DDLTA00 - 1CE/Single Channel [MLC-16K] -> Total Capacity = 8GB\n",
        );
        assert_eq!(text, expected);

        let json = report_to_json(&report).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["protocol_version"], "2.00");
        assert_eq!(value["speed"], "High Speed");
        assert_eq!(value["max_current_ma"], 200);
        assert_eq!(value["vendor_id"], "058F");
        assert_eq!(value["product_id"], "6387");
        assert_eq!(value["serial_number"], "F7904119");
        assert_eq!(value["manufacturer"], "Generic");
        assert_eq!(value["product_model"], "Flash Disk");
        assert_eq!(value["product_revision"], "8.07");
        assert_eq!(value["controller_vendor"], "Alcor Micro");
        assert_eq!(
            value["controller_part_number"],
            "AU6989SN-GTA [EF01] - F/W FA00"
        );
        assert_eq!(value["flash_id"], "98DE94937650");
        assert_eq!(value["flash_part_number"], "TC58TEG6DDLTA00");
        assert_eq!(value["flash_ce_label"], "1CE/Single Channel");
        assert_eq!(value["flash_kind"], "MLC");
        assert_eq!(value["flash_page_size"], "16K");
        assert_eq!(value["flash_capacity"], "8GB");
        assert_eq!(value["reported_capacity_bytes"], 4_027_580_416u64);
        assert_eq!(value["reported_capacity"], "3.75 GiB");
        assert!(value.get("tools_url").is_none());
        assert!(value.get("database_url").is_none());
        assert_eq!(value["flashes"][0]["flash_id"], "98DE94937650");
        assert_eq!(value["flashes"][0]["vendor"], "KIOXIA");
        assert_eq!(value["flashes"][0]["part_number"], "TC58TEG6DDLTA00");
    }

    #[test]
    fn firstchip_u3_report_includes_replug_note() {
        let mut report = sample_report();
        report.vendor_id = "346D".to_string();
        report.product_id = "5678".to_string();
        report.controller_vendor = Some("FirstChip".to_string());
        report.controller_part = Some("FC3379/ZC3281AB".to_string());
        report.controller_part_number = Some("FC3379/ZC3281AB".to_string());
        assert!(needs_firstchip_u3_replug_note(&report));
        let text = render_report_text(&report);
        assert!(text.contains("unplug and replug"));
    }

    #[test]
    fn decode_db_json_shape() {
        let text = r#"
format_version = 1
date = "2019-12-29"
[[usb]]
vid = "058F"
pid = "*"
chip_vendor = "Alcor"
chip_model = "AU6989"
brand_vendor = "Generic"
description = "Flash Disk"
tool_version = "1.0"
[[flash]]
flash_id = "98DE9493"
kind = "MLC"
page_size = "16K"
parts = [{ ce = 1, part = "TC58TEG6DDLTA00" }, { ce = 2, part = "TH58TEG7DDLBA4C" }]
"#;
        let db = parse_toml_database(text).unwrap();
        let report = decode_db_report(&db, Some("98de94937650"));
        let text = render_decode_db_text(&report);
        assert!(text.contains("Header date: 2019-12-29"));
        assert!(text.contains("USB entries: 1"));
        assert!(text.contains("Flash entries: 1"));
        assert!(
            text.contains("Flash entry: 98DE9493MLC-16K [1CE]TC58TEG6DDLTA00#[2CE]TH58TEG7DDLBA4C")
        );

        let value: serde_json::Value =
            serde_json::from_str(&decode_db_to_json(&report).unwrap()).unwrap();
        assert_eq!(value["header_date"], "2019-12-29");
        assert_eq!(value["usb_entry_count"], 1);
        assert_eq!(value["flash_entry_count"], 1);
        assert_eq!(value["flash_id"], "98DE94937650");
        assert_eq!(value["flash_match"]["prefix"], "98DE9493");
        assert_eq!(value["flash_match"]["kind"], "MLC");
        assert_eq!(value["flash_match"]["page_size"], "16K");
        assert_eq!(value["flash_match"]["parts"][0]["ce_count"], 1);
        assert_eq!(
            value["flash_match"]["parts"][1]["part_number"],
            "TH58TEG7DDLBA4C"
        );
    }

    #[test]
    fn list_json_and_text_render() {
        let devices = vec![UsbDeviceSummary {
            bus: "1".into(),
            address: 8,
            vendor_id: "058F".into(),
            product_id: "6387".into(),
            manufacturer: Some("Generic".into()),
            product: Some("Mass Storage".into()),
            serial_number: Some("F7904119".into()),
            speed: Some("High Speed".into()),
            device_class: 0,
            device_subclass: 0,
            device_protocol: 0,
            interfaces: vec![InterfaceSummary {
                interface_number: 0,
                class: 8,
                subclass: 6,
                protocol: 0x50,
            }],
        }];
        let text = render_list_text(&devices);
        assert!(text.contains("Bus 1 Address 008"));
        assert!(text.contains("058F:6387"));
        assert!(text.contains("High Speed"));
        assert!(text.contains("Interface 0"));
        assert!(text.contains("class=0x08 (Mass Storage)"));
        let value: serde_json::Value =
            serde_json::from_str(&list_to_json(&devices).unwrap()).unwrap();
        assert!(value.is_array());
        assert_eq!(value[0]["vendor_id"], "058F");
        assert_eq!(value[0]["product_id"], "6387");
        assert_eq!(value[0]["interfaces"][0]["class"], 8);
    }
}
