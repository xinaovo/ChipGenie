#![forbid(unsafe_code)]
//! Shared high-contrast GPUI view for ChipGenie desktop and web.
//!
//! Desktop mode displays a left USB device tree pane and a right device info
//! pane. Web mode omits the USB device tree pane and provides a single button
//! to select a USB device through WebUSB.

use chipgenie_core::DeviceReport;
use gpui::{
    div, prelude::*, px, rgb, Context, Div, FontWeight, SharedString, Stateful, Window,
};

// High-contrast dark palette. No grey text is used on dark surfaces.
const COLOR_BG: u32 = 0x080B12;
const COLOR_PANEL: u32 = 0x0F1523;
const COLOR_ROW: u32 = 0x151E30;
const COLOR_ROW_HOVER: u32 = 0x1D2A44;
const COLOR_SELECTED: u32 = 0x0369A1;
const COLOR_BORDER: u32 = 0x334155;
const COLOR_BTN: u32 = 0x0284C7;
const COLOR_BTN_HOVER: u32 = 0x0369A1;
const COLOR_TEXT: u32 = 0xFFFFFF;
const COLOR_LABEL: u32 = 0x7DD3FC;
const COLOR_ACCENT_MSC: u32 = 0x4ADE80;
const COLOR_WARNING: u32 = 0xFDE047;
const COLOR_ERROR: u32 = 0xFCA5A5;

/// One row in the USB device tree pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbTreeNode {
    /// Stable identifier passed back to `on_select`.
    pub id: String,
    /// Indentation depth (0 = root/bus, 1+ = child port).
    pub depth: usize,
    /// Primary display line (e.g. `18A5:0243 Store'n'Go`).
    pub label: String,
    /// Whether this node is selectable (false for bus headers).
    pub selectable: bool,
    /// Whether this node exposes USB mass storage.
    pub is_mass_storage: bool,
}

/// Probe state shown in the right info pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeStatus {
    Idle,
    Probing(String),
    Ready(Box<DeviceReport>),
    Error(String),
}

/// A single key/value row rendered in the device info pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoRow {
    pub label: String,
    pub value: String,
    pub tone: InfoTone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InfoTone {
    Normal,
    Highlight,
    Warning,
    Error,
}

/// Convert a [`DeviceReport`] into ordered, concise key/value rows.
pub fn build_report_rows(report: &DeviceReport) -> Vec<InfoRow> {
    let mut rows = Vec::new();
    let push = |rows: &mut Vec<InfoRow>, label: &str, value: String, tone: InfoTone| {
        if !value.trim().is_empty() {
            rows.push(InfoRow {
                label: label.to_string(),
                value,
                tone,
            });
        }
    };

    push(&mut rows, "Description", report.description.clone(), InfoTone::Normal);
    push(&mut rows, "Device Type", report.device_type.clone(), InfoTone::Normal);
    push(
        &mut rows,
        "USB Version",
        format!("USB {}", report.protocol_version),
        InfoTone::Normal,
    );
    push(&mut rows, "Speed", report.speed.clone(), InfoTone::Normal);
    if let Some(ma) = report.max_current_ma {
        push(&mut rows, "Max Current", format!("{ma} mA"), InfoTone::Normal);
    }
    push(
        &mut rows,
        "USB Device ID",
        format!("VID = {} PID = {}", report.vendor_id, report.product_id),
        InfoTone::Highlight,
    );
    push(&mut rows, "Serial Number", report.serial_number.clone(), InfoTone::Normal);
    push(&mut rows, "Device Vendor", report.device_vendor.clone(), InfoTone::Normal);
    push(&mut rows, "Device Name", report.device_name.clone(), InfoTone::Normal);
    push(&mut rows, "Device Revision", report.device_revision.clone(), InfoTone::Normal);

    if let Some(ref v) = report.manufacturer {
        push(&mut rows, "Manufacturer", v.clone(), InfoTone::Normal);
    }
    if let Some(ref v) = report.product_model {
        push(&mut rows, "Product Model", v.clone(), InfoTone::Normal);
    }
    if let Some(ref v) = report.product_revision {
        push(&mut rows, "Product Revision", v.clone(), InfoTone::Normal);
    }

    if let Some(ref v) = report.controller_vendor {
        push(&mut rows, "Controller Vendor", v.clone(), InfoTone::Highlight);
    }
    if let Some(ref v) = report.controller_part_number {
        push(&mut rows, "Controller Part-Number", v.clone(), InfoTone::Highlight);
    } else if let Some(ref v) = report.controller_part {
        push(&mut rows, "Controller Part-Number", v.clone(), InfoTone::Highlight);
    }
    if let Some(ref v) = report.firmware {
        push(&mut rows, "Firmware", v.clone(), InfoTone::Normal);
    }

    if !report.flashes.is_empty() {
        for (idx, flash) in report.flashes.iter().enumerate() {
            let label = if report.flashes.len() == 1 {
                "Flash ID Code".to_string()
            } else {
                format!("Flash {} ID Code", idx + 1)
            };
            push(&mut rows, &label, flash.line.clone(), InfoTone::Highlight);
            if let Some(ref cap) = flash.capacity {
                let cap_label = if report.flashes.len() == 1 {
                    "Flash Capacity".to_string()
                } else {
                    format!("Flash {} Capacity", idx + 1)
                };
                push(&mut rows, &cap_label, cap.clone(), InfoTone::Highlight);
            }
        }
    } else if let Some(ref line) = report.flash_line {
        push(&mut rows, "Flash ID Code", line.clone(), InfoTone::Highlight);
    }

    if let Some(ref reported) = report.reported_capacity {
        push(
            &mut rows,
            "Reported Capacity (SCSI)",
            reported.clone(),
            InfoTone::Warning,
        );
    }
    if let Some(ref err) = report.vendor_probe_error {
        push(&mut rows, "Vendor Probe Error", err.clone(), InfoTone::Error);
    }
    if let Some(ref err) = report.scsi_error {
        push(&mut rows, "SCSI Error", err.clone(), InfoTone::Error);
    }

    rows
}

pub type SelectCallback =
    Box<dyn Fn(String, &mut ChipGenieView, &mut Window, &mut Context<ChipGenieView>)>;
pub type ActionCallback =
    Box<dyn Fn(&mut ChipGenieView, &mut Window, &mut Context<ChipGenieView>)>;

/// Shared ChipGenie GPUI view used by both desktop and web frontends.
pub struct ChipGenieView {
    show_device_tree: bool,
    nodes: Vec<UsbTreeNode>,
    selected_id: Option<String>,
    status: ProbeStatus,
    notice: Option<String>,
    on_select: Option<SelectCallback>,
    on_refresh: Option<ActionCallback>,
    on_pick_device: Option<ActionCallback>,
}

impl ChipGenieView {
    /// Create a new view. Set `show_device_tree` to `true` on desktop and
    /// `false` on web.
    pub fn new(show_device_tree: bool) -> Self {
        Self {
            show_device_tree,
            nodes: Vec::new(),
            selected_id: None,
            status: ProbeStatus::Idle,
            notice: None,
            on_select: None,
            on_refresh: None,
            on_pick_device: None,
        }
    }

    pub fn set_on_select(&mut self, callback: SelectCallback) {
        self.on_select = Some(callback);
    }

    pub fn set_on_refresh(&mut self, callback: ActionCallback) {
        self.on_refresh = Some(callback);
    }

    pub fn set_on_pick_device(&mut self, callback: ActionCallback) {
        self.on_pick_device = Some(callback);
    }

    pub fn set_nodes(&mut self, nodes: Vec<UsbTreeNode>, cx: &mut Context<Self>) {
        self.nodes = nodes;
        cx.notify();
    }

    pub fn set_selected(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.selected_id = id;
        cx.notify();
    }

    pub fn set_status(&mut self, status: ProbeStatus, cx: &mut Context<Self>) {
        self.status = status;
        cx.notify();
    }

    pub fn set_notice(&mut self, notice: Option<String>, cx: &mut Context<Self>) {
        self.notice = notice;
        cx.notify();
    }

    fn render_button(
        &self,
        id: &'static str,
        label: &'static str,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .px(px(12.0))
            .py(px(6.0))
            .rounded(px(4.0))
            .bg(rgb(COLOR_BTN))
            .hover(|style| style.bg(rgb(COLOR_BTN_HOVER)))
            .cursor_pointer()
            .text_size(px(13.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(COLOR_TEXT))
            .child(label)
            .on_click(cx.listener(move |this, _event, window, cx| {
                on_click(this, window, cx);
            }))
    }

    fn render_tree_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .px(px(12.0))
            .py(px(10.0))
            .border_b_1()
            .border_color(rgb(COLOR_BORDER))
            .child(
                div()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(COLOR_TEXT))
                    .child("USB Devices"),
            )
            .child(self.render_button(
                "refresh-btn",
                "Refresh",
                |this, window, cx| {
                    if let Some(cb) = this.on_refresh.take() {
                        cb(this, window, cx);
                        this.on_refresh = Some(cb);
                    }
                },
                cx,
            ));

        let mut list = div()
            .id("usb-tree-scroll")
            .flex_1()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .p(px(6.0))
            .gap(px(2.0));

        if self.nodes.is_empty() {
            list = list.child(
                div()
                    .px(px(8.0))
                    .py(px(8.0))
                    .text_size(px(13.0))
                    .text_color(rgb(COLOR_TEXT))
                    .child("No USB devices found"),
            );
        } else {
            for (idx, node) in self.nodes.iter().enumerate() {
                let is_selected = self.selected_id.as_deref() == Some(node.id.as_str());
                let indent = px((node.depth as f32) * 14.0 + 8.0);
                let text_color = if is_selected {
                    COLOR_TEXT
                } else if node.is_mass_storage {
                    COLOR_ACCENT_MSC
                } else if !node.selectable {
                    COLOR_LABEL
                } else {
                    COLOR_TEXT
                };

                let mut row = div()
                    .id(SharedString::from(format!("node-{idx}")))
                    .w_full()
                    .pl(indent)
                    .pr(px(8.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .text_size(px(13.0))
                    .text_color(rgb(text_color))
                    .font_weight(if !node.selectable || is_selected {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .child(SharedString::from(node.label.clone()));

                if is_selected {
                    row = row.bg(rgb(COLOR_SELECTED));
                } else if node.selectable {
                    let node_id = node.id.clone();
                    row = row
                        .bg(rgb(COLOR_PANEL))
                        .hover(|style| style.bg(rgb(COLOR_ROW_HOVER)))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _event, window, cx| {
                            this.selected_id = Some(node_id.clone());
                            if let Some(cb) = this.on_select.take() {
                                cb(node_id.clone(), this, window, cx);
                                this.on_select = Some(cb);
                            }
                            cx.notify();
                        }));
                }

                list = list.child(row);
            }
        }

        div()
            .w(px(340.0))
            .min_w(px(260.0))
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(COLOR_PANEL))
            .border_r_1()
            .border_color(rgb(COLOR_BORDER))
            .child(header)
            .child(list)
    }

    fn render_info_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut header = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .px(px(16.0))
            .py(px(10.0))
            .border_b_1()
            .border_color(rgb(COLOR_BORDER))
            .child(
                div()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(COLOR_TEXT))
                    .child(if self.show_device_tree {
                        "Device Info"
                    } else {
                        "ChipGenie"
                    }),
            );

        if !self.show_device_tree {
            header = header.child(self.render_button(
                "pick-device-btn",
                "Select USB Device",
                |this, window, cx| {
                    if let Some(cb) = this.on_pick_device.take() {
                        cb(this, window, cx);
                        this.on_pick_device = Some(cb);
                    }
                },
                cx,
            ));
        }

        let mut body = div()
            .id("device-info-scroll")
            .flex_1()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .p(px(16.0))
            .gap(px(6.0));

        if let Some(ref notice) = self.notice {
            body = body.child(
                div()
                    .w_full()
                    .px(px(12.0))
                    .py(px(8.0))
                    .mb(px(6.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(rgb(COLOR_WARNING))
                    .bg(rgb(COLOR_ROW))
                    .text_size(px(13.0))
                    .text_color(rgb(COLOR_WARNING))
                    .child(SharedString::from(notice.clone())),
            );
        }

        match &self.status {
            ProbeStatus::Idle => {
                let prompt = if self.show_device_tree {
                    "Select a USB device from the list."
                } else {
                    "Select a USB device to inspect."
                };
                body = body.child(
                    div()
                        .text_size(px(14.0))
                        .text_color(rgb(COLOR_TEXT))
                        .child(prompt),
                );
            }
            ProbeStatus::Probing(label) => {
                body = body.child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(COLOR_LABEL))
                        .child(SharedString::from(format!("Probing {label}..."))),
                );
            }
            ProbeStatus::Error(err) => {
                body = body.child(
                    div()
                        .w_full()
                        .px(px(12.0))
                        .py(px(10.0))
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(rgb(COLOR_ERROR))
                        .bg(rgb(COLOR_ROW))
                        .text_size(px(13.0))
                        .text_color(rgb(COLOR_ERROR))
                        .child(SharedString::from(err.clone())),
                );
            }
            ProbeStatus::Ready(report) => {
                let rows = build_report_rows(report);
                for row in rows {
                    let value_color = match row.tone {
                        InfoTone::Normal => COLOR_TEXT,
                        InfoTone::Highlight => COLOR_ACCENT_MSC,
                        InfoTone::Warning => COLOR_WARNING,
                        InfoTone::Error => COLOR_ERROR,
                    };
                    body = body.child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_start()
                            .px(px(12.0))
                            .py(px(7.0))
                            .rounded(px(4.0))
                            .bg(rgb(COLOR_ROW))
                            .border_1()
                            .border_color(rgb(COLOR_BORDER))
                            .gap(px(12.0))
                            .child(
                                div()
                                    .w(px(210.0))
                                    .flex_shrink_0()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(COLOR_LABEL))
                                    .child(SharedString::from(row.label)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(13.0))
                                    .text_color(rgb(value_color))
                                    .child(SharedString::from(row.value)),
                            ),
                    );
                }
            }
        }

        div()
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(COLOR_BG))
            .child(header)
            .child(body)
    }
}

impl Render for ChipGenieView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut root = div()
            .size_full()
            .flex()
            .flex_row()
            .bg(rgb(COLOR_BG))
            .text_color(rgb(COLOR_TEXT));

        if self.show_device_tree {
            root = root.child(self.render_tree_pane(cx));
        }

        root.child(self.render_info_pane(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chipgenie_core::FlashInfo;

    #[test]
    fn build_report_rows_includes_controller_nand_and_errors() {
        let report = DeviceReport {
            description: "USB Mass Storage Device(Test)".to_string(),
            device_type: "Mass Storage Device".to_string(),
            protocol_version: "2.10".to_string(),
            speed: "High Speed".to_string(),
            max_current_ma: Some(200),
            vendor_id: "18A5".to_string(),
            product_id: "0243".to_string(),
            serial_number: "1234".to_string(),
            device_vendor: "Verbatim".to_string(),
            device_name: "Store'n'Go".to_string(),
            device_revision: "1100".to_string(),
            manufacturer: Some("Verbatim".to_string()),
            product_model: Some("STORE N GO".to_string()),
            product_revision: Some("1100".to_string()),
            controller_vendor: Some("SMI".to_string()),
            controller_part: Some("SM3265AB".to_string()),
            controller_part_number: Some("SM3265AB - ISP 210224-C01".to_string()),
            chip_code: None,
            firmware: Some("210224-C01".to_string()),
            flashes: vec![FlashInfo {
                flash_id: "2CA40832A104".to_string(),
                prefix: "2CA40832".to_string(),
                vendor: "Micron".to_string(),
                part_number: Some("MT29F256G08EBHAF".to_string()),
                ce_count: 1,
                ce_label: "1CE/Single Channel".to_string(),
                kind: Some("TLC".to_string()),
                page_size: Some("16K".to_string()),
                capacity: Some("32GB".to_string()),
                database_matched: true,
                line: "2CA40832A104 - Micron MT29F256G08EBHAF - 1CE/Single Channel [TLC-16K] -> Total Capacity = 32GB".to_string(),
            }],
            flash_id: None,
            flash_vendor: None,
            flash_part_number: None,
            flash_ce_label: None,
            flash_kind: None,
            flash_page_size: None,
            flash_capacity: Some("32GB".to_string()),
            flash_line: None,
            reported_capacity_bytes: Some(32_000_000_000),
            reported_capacity: Some("29.80 GiB".to_string()),
            database_matched: true,
            vendor_family: Some("smi".to_string()),
            vendor_probe_error: None,
            scsi_error: Some("none".to_string()),
        };

        let rows = build_report_rows(&report);
        assert!(rows
            .iter()
            .any(|r| r.label == "USB Device ID" && r.value == "VID = 18A5 PID = 0243"));
        assert!(rows
            .iter()
            .any(|r| r.label == "Controller Vendor" && r.value == "SMI"));
        assert!(rows
            .iter()
            .any(|r| r.label == "Flash Capacity" && r.value == "32GB"));
        assert!(rows
            .iter()
            .any(|r| r.label == "Reported Capacity (SCSI)" && r.value == "29.80 GiB"));
        assert!(rows
            .iter()
            .any(|r| r.label == "SCSI Error" && r.tone == InfoTone::Error));
    }
}
